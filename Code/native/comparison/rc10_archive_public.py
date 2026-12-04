"""! @brief 공개 RC10 JSON-RPC에 Rust JSON-RPC 및 MCP의 보존 ZIP 발행을 대조한다."""

from base64 import b64decode
from contextlib import contextmanager
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from uuid import uuid4

from rc10_archive_export import command


@contextmanager
def connect(args, *, mcp=False, receive=False):
    """! @brief 실제 stdio 서버를 열어 공개 도구 및 오류 응답을 읽는다."""
    with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as peer:
        def send(method, params, *, notify=False):
            """! @brief 한 프레임을 보낸 뒤 요청의 응답을 반환한다."""
            message = {"jsonrpc": "2.0", "method": method, "params": params}
            if not notify:
                message["id"] = method
            peer.stdin.write((json.dumps(message, ensure_ascii=False) + "\n").encode())
            peer.stdin.flush()
            return None if notify else json.loads(peer.stdout.readline())

        def call(method, context, data, *, receipt=None, failure=None):
            """! @brief 두 전송의 공개 입력과 결과 형식을 같은 호출로 시험한다."""
            args = {"context": context, "input": data}
            if receipt:
                args.update(receipt)
            if mcp:
                response = send("tools/call", {"name": method, "arguments": args})["result"]
                assert response["isError"] == bool(failure), response
                value = response["structuredContent"]
            else:
                args["contract_version"] = "rfad.api/2.0"
                response = send(method, args)
                value = response["error" if failure else "result"]
            if failure:
                assert value["data"]["domain_code"] == failure, value
                return None
            return value

        try:
            if mcp:
                send("initialize", {"protocolVersion": "2025-11-25"})
                send("notifications/initialized", {}, notify=True)
                tools = send("tools/list", {})["result"]["tools"]
                prefix = "archive.receive." if receive else "archive.export."
                reads = ("begin", "chunk", "review", "drop", "status") if receive else ("preview", "list", "read", "receipt")
                writes = ("reserve", "apply") if receive else ("build",)
                archive = {tool["name"]: tool["annotations"]["readOnlyHint"] for tool in tools
                           if tool["name"].startswith(prefix)}
                assert archive == {prefix + suffix: suffix in reads for suffix in (*reads, *writes)}
            yield call
        finally:
            peer.stdin.close()
            peer.wait(timeout=8)


def compare(core, original, root):
    """! @brief 같은 입력에서 발행 응답, 배포 파일 바이트, 재시도와 범위 오류를 확인한다."""
    root.mkdir()
    native = root / "발행 Rust"
    legacy = root / "발행 RC10"
    receiver = [sys.executable, "-m", "rfad", "archive"]
    review = command(*receiver, "review-restore", "--workspace", legacy, "--file", original)
    command(*receiver, "restore", "--workspace", legacy, "--file", original, "--review-hash", review["review_hash"])
    review = command(core, "archive-review", original, native)
    command(core, "archive-restore", original, native, review["review_hash"])
    rp = [core, "serve", native]
    lp = [sys.executable, "-m", "rfad", "serve", "--workspace", legacy]
    context = {"project_id": review["project_id"]}
    data = {"expected_revision": review["revision_id"], "include_sources": True}
    with connect(lp) as rc10, connect(rp) as rpc:
        epochs = [peer("capabilities.get", {}, {})["idempotency_policy"]["request_key_epoch"] for peer in (rc10, rpc)]
        key = "보존 발행 " + str(uuid4())
        legacy_receipt, native_receipt = ({"request_key_epoch": epoch, "request_key": key} for epoch in epochs)
        preview = rpc("archive.export.preview", context, data)
        assert preview == rc10("archive.export.preview", context, data)
        assert rpc("archive.export.list", context, {})["items"] == []
        assert rpc("archive.export.receipt", context, native_receipt)["status"] == "unresolved"
        state_before = (native / "state.json").read_bytes()
        build = {**data, "review_hash": preview["review_hash"]}
        bad = {**data, "review_hash": "0" * 64}
        rpc("archive.export.build", context, bad, receipt=native_receipt, failure="E_CONFLICT")
        expected = rc10("archive.export.build", context, build, receipt=legacy_receipt)
        actual = rpc("archive.export.build", context, build, receipt=native_receipt)
        assert actual == expected, (actual, expected)
        assert rpc("archive.export.build", context, build, receipt=native_receipt) == actual
        rpc("snapshot.create", context, {"expected_revision": data["expected_revision"]},
            receipt=native_receipt, failure="E_CONFLICT")
        rpc("archive.export.build", context, {**build, "include_sources": False},
            receipt=native_receipt, failure="E_CONFLICT")
        assert rpc("archive.export.receipt", context, native_receipt) == rc10("archive.export.receipt", context, legacy_receipt)
        assert rpc("archive.export.list", context, {}) == rc10("archive.export.list", context, {})
        id_hash = {"package_id": actual["package_id"], "sha256": actual["artifact"]["sha256"]}
        rpc("archive.export.read", context, {**id_hash, "offset": 1}, failure="E_RESOURCE")
        rpc("archive.export.read", context, {**id_hash, "offset": 0, "sha256": "0" * 64}, failure="E_HASH")
        rc10_first = rc10("archive.export.read", context, {**id_hash, "offset": 0})
        assert rpc("archive.export.read", context, {**id_hash, "offset": 0}) == rc10_first

    raw = bytearray()
    offset = 0
    chunks = 0
    with connect(lp) as rc10, connect([core, "mcp", native], mcp=True) as mcp:
        assert mcp("archive.export.build", context, build, receipt=native_receipt) == actual
        assert mcp("archive.export.receipt", context, native_receipt)["response"] == actual
        while offset is not None:
            request = {**id_hash, "offset": offset}
            chunk = mcp("archive.export.read", context, request)
            assert chunk == rc10("archive.export.read", context, request)
            raw.extend(b64decode(chunk["content_base64"], validate=True))
            chunks += 1
            offset = chunk["next_offset"]
        assert mcp("archive.export.list", context, {})["items"] == [actual]
    assert bytes(raw) == original.read_bytes()
    assert sha256(raw).hexdigest() == id_hash["sha256"]

    # @brief 파일 게시 직후 상태 기록이 중단된 위치를 독립 시험 사본에서 재현한다.
    (native / "state.json").write_bytes(state_before)
    with connect(rp) as rpc:
        assert rpc("archive.export.list", context, {})["items"] == []
        assert rpc("archive.export.build", context, build, receipt=native_receipt) == actual
        assert rpc("archive.export.list", context, {})["items"] == [actual]
    sealed = native / "publications" / (actual["package_id"] + ".rfad.zip")
    damaged = bytearray(sealed.read_bytes())
    damaged[len(damaged) // 2] ^= 1
    sealed.write_bytes(damaged)
    with connect(rp) as rpc:
        rpc("archive.export.read", context, {**id_hash, "offset": 0}, failure="E_HASH")
        rpc("archive.export.build", context, build, receipt={**native_receipt, "request_key": str(uuid4())}, failure="E_HASH")
    sealed.write_bytes(raw)
    print(json.dumps({**id_hash, "bytes": len(raw), "chunks": chunks, "same_as_rc10": True}, ensure_ascii=False))


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:4]))
