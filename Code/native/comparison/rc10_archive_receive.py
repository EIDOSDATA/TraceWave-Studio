"""! @brief 공개 RC10과 Rust에서 같은 보존 ZIP을 수신하고 실제 활성 원본을 복원한다."""

from base64 import b64encode
from hashlib import sha256
import json
from pathlib import Path
import sys
from uuid import uuid4
from zipfile import ZipFile

from rfad.application.canonical import canonical_hash
from rc10_archive_export import command
from rc10_archive_public import connect


def independent(row):
    """! @brief 독립 작업 영역마다 발급하는 전송 ID와 경로 해시를 제외한다."""
    return {key: value for key, value in row.items() if key not in ("upload_id", "target_workspace", "review_hash")}


def compare(core, source, root):
    """! @brief 업로드 재개, 검토·예약·적용, 최종 보존 파일의 바이트를 확인한다."""
    root.mkdir()
    native = root / "받을 Rust"
    legacy = root / "받을 RC10"
    rp = [core, "serve-workspace", native]
    mp = [core, "mcp-workspace", native]
    lp = [sys.executable, "-m", "rfad", "serve", "--workspace", legacy]
    raw = source.read_bytes()
    digest = sha256(raw).hexdigest()
    request = {"bytes": len(raw), "archive_sha256": digest}
    status = {"archive_sha256": digest}
    reserve_key = str(uuid4())
    apply_key = str(uuid4())

    def send(peer, suffix, data, **kwargs):
        """! @brief 보존 ZIP 수신 프로파일을 호출한다."""
        return peer("archive.receive." + suffix, {}, data, **kwargs)

    with connect(lp) as rc10:
        legacy_caps = rc10("capabilities.get", {}, {})
        legacy_state = send(rc10, "begin", request)
        with connect(rp) as rpc:
            rust_caps = rpc("capabilities.get", {}, {})
            assert rust_caps["archive_receive_profile"] == legacy_caps["archive_receive_profile"]
            start = send(rpc, "begin", request)
            assert independent(start) == independent(legacy_state)
            assert send(rpc, "status", status) == send(rc10, "status", status)
            chunk = start["chunk_bytes"]
            for offset in range(0, min(2 * chunk, len(raw)), chunk):
                payload = {"offset": offset, "content_base64": b64encode(raw[offset:offset+chunk]).decode()}
                former = send(rc10, "chunk", {**payload, "upload_id": legacy_state["upload_id"]})
                current = send(rpc, "chunk", {**payload, "upload_id": start["upload_id"]})
                assert independent(current) == independent(former)
                assert send(rpc, "chunk", {**payload, "upload_id": start["upload_id"]}) == current
            changed = bytearray(raw[:chunk])
            changed[0] ^= 1
            send(rpc, "chunk", {"offset": 0, "upload_id": start["upload_id"],
                 "content_base64": b64encode(changed).decode()}, failure="E_HASH")
            if current["received"] < len(raw):
                send(rpc, "review", {"upload_id": start["upload_id"]}, failure="E_CONFLICT")

        with connect(mp, mcp=True, receive=True) as mcp:
            resumed = send(mcp, "begin", request)
            assert resumed == current
            for offset in range(resumed["received"], len(raw), chunk):
                payload = {"offset": offset, "content_base64": b64encode(raw[offset:offset+chunk]).decode()}
                former = send(rc10, "chunk", {**payload, "upload_id": legacy_state["upload_id"]})
                current = send(mcp, "chunk", {**payload, "upload_id": start["upload_id"]})
                assert independent(current) == independent(former)
            checked = send(mcp, "review", {"upload_id": start["upload_id"]})
            old = send(rc10, "review", {"upload_id": legacy_state["upload_id"]})
            assert independent(checked) == independent(old)
            assert checked["review_hash"] == canonical_hash([digest, str(native), checked["path"]])
            review_input = {key: checked[key] for key in ("upload_id", "archive_sha256", "review_hash")}
            old_input = {key: old[key] for key in ("upload_id", "archive_sha256", "review_hash")}
            epoch = rust_caps["idempotency_policy"]["request_key_epoch"]
            old_epoch = legacy_caps["idempotency_policy"]["request_key_epoch"]
            reserve_receipt = {"request_key": reserve_key, "request_key_epoch": epoch}
            apply_receipt = {"request_key": apply_key, "request_key_epoch": epoch}
            send(mcp, "apply", review_input, receipt=apply_receipt, failure="E_CONFLICT")
            reserved = send(mcp, "reserve", review_input, receipt=reserve_receipt)
            old_reserved = send(rc10, "reserve", old_input, receipt={"request_key": reserve_key, "request_key_epoch": old_epoch})
            assert independent(reserved) == independent(old_reserved)
            assert reserved["status"] == "reserved"
            assert not (native / checked["path"]).exists()

        with connect(rp) as rpc:
            assert send(rpc, "status", status)["status"] == "reserved"
            state_path = native / ".tracewave-receiver" / "receive.json"
            before_apply = state_path.read_bytes()
            restored = send(rpc, "apply", review_input, receipt=apply_receipt)
            old_restored = send(rc10, "apply", old_input, receipt={"request_key": apply_key, "request_key_epoch": old_epoch})
            assert independent(restored) == independent(old_restored)
            assert restored["status"] == "restored"
            assert send(rpc, "apply", review_input, receipt=apply_receipt) == restored

    project = native / checked["path"]
    with ZipFile(source) as archive:
        manifest = json.loads(archive.read("manifest.json"))
        index = json.loads(archive.read("restore-index.json"))
        assert command(core, "inspect", project) == json.loads(archive.read("workspace/" + index["project"]["saved"]["uri"]))
        for row in manifest["files"]:
            if row["uri"].startswith("workspace/"):
                relative = row["uri"].removeprefix("workspace/")
                raw_original = archive.read(row["uri"])
                assert (project / relative).read_bytes() == (legacy / relative).read_bytes() == raw_original
        for missing in index["omitted"]:
            assert not (project / missing["reference"]["uri"]).exists()

    # @brief 폴더 게시와 최종 상태 기록 사이에서 종료된 시험 사본을 다시 접수한다.
    state_path.write_bytes(before_apply)
    with connect(mp, mcp=True, receive=True) as mcp:
        assert send(mcp, "status", status)["status"] == "reserved"
        assert send(mcp, "apply", review_input, receipt=apply_receipt) == restored
        assert send(mcp, "drop", {"upload_id": start["upload_id"]})["dropped"]
        assert send(mcp, "apply", review_input, receipt=apply_receipt) == restored
        assert send(mcp, "status", status)["status"] == "restored"
    print(json.dumps({"sha256": digest, "received": len(raw), "chunk_bytes": chunk,
                      "resume_offset": resumed["received"], "project": checked["path"],
                      "saved_revision": checked["saved_revision"], "missing_count": checked["missing_count"]}, ensure_ascii=False))


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:4]))
