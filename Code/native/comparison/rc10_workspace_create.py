"""! @brief 공개 작업 영역에서 빈 프로젝트를 생성하고 같은 접수로 복구한다."""

from copy import deepcopy
from hashlib import sha256
import json
from pathlib import Path
import sys
from time import monotonic, sleep

from rc10_archive_export import command
from rc10_archive_public import connect
from rc10_workspace_projects import complete, request


def fields(document):
    """! @brief 두 구현이 발급하는 초기 UUID 및 생성 시각만 비교에서 제외한다."""
    value = deepcopy(document)
    assert value["metadata"]["created_at"] == value["metadata"]["modified_at"]
    frame = value["frames"]
    assert frame["board"]["parent_frame_id"] == frame["world"]["id"]
    value.pop("project_id")
    value.pop("revision_id")
    value["metadata"].pop("created_at")
    value["metadata"].pop("modified_at")
    frame["board"]["parent_frame_id"] = "world"
    for item in frame.values():
        item.pop("id")
    return value


def compare(core, root):
    """! @brief 최초 원본, 새 작업 상태, 중단 재개 및 기존 경로 보호를 대조한다."""
    root.mkdir()
    native = root / "생성 Rust"
    rc10 = root / "생성 RC10"
    recovered = root / "게시 전 종료 Rust"
    lp = [sys.executable, "-m", "rfad", "serve", "--workspace", rc10]
    rp = [core, "serve-workspace", native]
    mp = [core, "mcp-workspace", native]
    path = "projects/한글 최초 설계"
    data = {"path": path, "open_mode": "create", "name": " 한글 최초 설계 "}
    with connect(lp) as old, connect(rp) as rpc:
        surfaces = [peer("capabilities.get", {}, {}) for peer in (old, rpc)]
        assert all("create" in surface["project_profile"]["open_modes"] for surface in surfaces)
        old_epoch, epoch = (surface["idempotency_policy"]["request_key_epoch"] for surface in surfaces)
        key = request(epoch)
        old_job = old("project.open", {}, data, receipt=request(old_epoch))
        task = rpc("project.open", {}, data, receipt=key)
        legacy_result = complete(old, old_job)
        actual = complete(rpc, task)
        assert fields(actual["document"]) == fields(legacy_result["document"])
        assert actual["saved_revision"] == actual["revision_id"]
        assert rpc("project.open", {}, data, receipt=key) == task
        rpc("project.open", {}, {**data, "name": "다른 이름"}, receipt=key, failure="E_CONFLICT")
        for peer, peer_epoch in ((old, old_epoch), (rpc, epoch)):
            refused = peer("project.open", {}, data, receipt=request(peer_epoch))
            deadline = monotonic() + 8
            while monotonic() < deadline:
                terminal = peer("job.status", {}, {"job_id": refused["job_id"]})
                if terminal["state"] not in ("queued", "running"):
                    break
                sleep(0.015)
            assert terminal["state"] == "failed", terminal
            assert terminal["events"][-1]["error"]["code"] == "E_CONFLICT", terminal
        cancelled = rpc("job.cancel", {}, {"job_id": task["job_id"], "reason": "완료 상태 조회"}, receipt=request(epoch))
        assert cancelled["state"] == "completed"

    source = native / path / "revisions" / actual["revision_id"] / "project.json"
    contents = source.read_bytes()
    assert sha256(contents).hexdigest() == actual["revision_hash"]
    assert command(core, "inspect", native / path) == actual["document"]
    state_path = native / ".tracewave-receiver" / "workspace-jobs.json"
    state = json.loads(state_path.read_bytes())
    remembered = next(row for row in state["jobs"].values() if row["id"] == task["job_id"])
    remembered["events"].pop()
    assert remembered["events"][-1]["state"] == "running"

    # @brief 기존 폴더 유무가 다른 두 사본에서 같은 실행 중 상태를 복구한다.
    state_path.write_text(json.dumps(state, ensure_ascii=False), encoding="utf-8")
    copy_state = recovered / ".tracewave-receiver"
    copy_state.mkdir(parents=True)
    (copy_state / "receive.json").write_bytes((state_path.parent / "receive.json").read_bytes())
    (copy_state / "workspace-jobs.json").write_bytes(state_path.read_bytes())
    with connect(mp, mcp=True, receive=True) as mcp, connect([core, "serve-workspace", recovered]) as clean:
        for peer in (mcp, clean):
            assert peer("project.open", {}, data, receipt=key) == task
            assert complete(peer, task) == actual
        assert source.read_bytes() == contents
        assert (recovered / source.relative_to(native)).read_bytes() == contents
        opened = {"path": path, "open_mode": "open", "result_mode": "summary"}
        result = complete(mcp, mcp("project.open", {}, opened, receipt=request(epoch)))
        assert result["saved_revision"] == actual["saved_revision"] and "document" not in result

    archive = root / "최초 원본.rfad.zip"
    ready = command(core, "archive-export-preview", native / path, "include")
    command(core, "archive-export-build", native / path, "include", archive, ready["review_hash"])
    receiver = root / "생성본 수신 RC10"
    intake = [sys.executable, "-m", "rfad", "archive"]
    checked = command(*intake, "review-restore", "--workspace", receiver, "--file", archive)
    command(*intake, "restore", "--workspace", receiver, "--file", archive, "--review-hash", checked["review_hash"])
    assert (receiver / path / "revisions" / actual["revision_id"] / "project.json").read_bytes() == contents
    print(json.dumps({"project": path, "revision": actual["revision_id"], "sha256": actual["revision_hash"],
                      "restored_to_rc10": True}, ensure_ascii=False))


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:3]))
