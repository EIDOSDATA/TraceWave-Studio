"""! @brief 두 프로젝트의 공개 작업 전환, 편집 및 영수증을 공개 RC10과 대조한다."""

from pathlib import Path
import sys
from time import monotonic, sleep
from uuid import uuid4

from rc10_archive_export import command
from rc10_archive_public import connect
from rc10_archive_restore import editable


def complete(peer, task):
    """! @brief 접수한 파일 작업을 공개 상태 요청으로 종료까지 확인한다."""
    deadline = monotonic() + 8
    while monotonic() < deadline:
        status = peer("job.status", {}, {"job_id": task["job_id"]})
        if status["state"] not in ("queued", "running"):
            assert status["state"] == "completed", status
            return status["events"][-1]["operation_result"]
        sleep(0.015)
    raise TimeoutError(task)


def request(epoch, key=None):
    """! @brief 처음 보낼 요청과 같은 키를 다시 보낼 요청을 만든다."""
    return {"request_key_epoch": epoch, "request_key": key or str(uuid4())}


def compare(core, source, root):
    """! @brief 같은 작업 영역에서 프로젝트 두 개를 열고 다른 프로세스에서 조회한다."""
    root.mkdir()
    legacy = root / "복수 프로젝트 RC10"
    native = root / "복수 프로젝트 Rust"
    (native / "projects").mkdir(parents=True)
    archive_cli = [sys.executable, "-m", "rfad", "archive"]
    first = command(*archive_cli, "review-restore", "--workspace", legacy, "--file", source)
    command(*archive_cli, "restore", "--workspace", legacy, "--file", source, "--review-hash", first["review_hash"])
    second_path = "projects/독립 저장 설계"
    lp = [sys.executable, "-m", "rfad", "serve", "--workspace", legacy]
    rp = [core, "serve-workspace", native]
    mp = [core, "mcp-workspace", native]
    with connect(lp) as old:
        old_epoch = old("capabilities.get", {}, {})["idempotency_policy"]["request_key_epoch"]
        new = old("project.open", {}, {"open_mode": "create", "path": second_path, "name": "독립 저장 설계"},
                  receipt=request(old_epoch))
        second = complete(old, new)
        scope = {"project_id": second["project_id"]}
        inputs = {"include_sources": True, "expected_revision": second["revision_id"]}
        preview = old("archive.export.preview", scope, inputs)
        package = old("archive.export.build", scope, {**inputs, "review_hash": preview["review_hash"]}, receipt=request(old_epoch))
        for bundle, label in ((source, first["path"]), (legacy / package["artifact"]["uri"], second_path)):
            destination = native / label
            plan = command(core, "archive-review", bundle, destination)
            command(core, "archive-restore", bundle, destination, plan["review_hash"])

        with connect(rp) as rpc:
            epoch = rpc("capabilities.get", {}, {})["idempotency_policy"]["request_key_epoch"]
            open_a = {"open_mode": "open", "path": first["path"]}
            open_b = {"open_mode": "recover", "path": second_path, "result_mode": "summary"}
            key_a = request(epoch)
            key_b = request(epoch)
            ack_a = rpc("project.open", {}, open_a, receipt=key_a)
            ack_b = rpc("project.open", {}, open_b, receipt=key_b)
            assert ack_a["job_id"] != ack_b["job_id"]
            result_a = complete(rpc, ack_a)
            result_b = complete(rpc, ack_b)
            other_a = complete(old, old("project.open", {}, open_a, receipt=request(old_epoch)))
            other_b = complete(old, old("project.open", {}, open_b, receipt=request(old_epoch)))
            assert result_a == other_a
            assert result_b == other_b
            rpc("project.open", {}, open_b, receipt=key_a, failure="E_CONFLICT")

            first_scope = {"project_id": result_a["project_id"]}
            before = result_a["revision_id"]
            move = {"operation": "translate", "command_id": str(uuid4()), "expected_revision": before,
                    "values": {"id": "00000000-0000-0000-0000-000000000003", "dx_mm": 1, "dy_mm": 0}}
            move_key = request(epoch)
            moved = rpc("canvas.apply", first_scope, move, receipt=move_key)
            legacy_move = old("canvas.apply", first_scope, move, receipt=request(old_epoch))
            assert all(moved[key] == legacy_move[key] for key in ("changed_ids", "invalidation_set", "history"))
            save_first = {"expected_revision": moved["new_revision"], "target": first["path"]}
            save_old = {"expected_revision": legacy_move["new_revision"], "target": first["path"]}
            save_a = rpc("project.save", first_scope, save_first, receipt=request(epoch))
            expected_saved = complete(old, old("project.save", first_scope, save_old, receipt=request(old_epoch)))
            actual_saved = complete(rpc, save_a)
            assert actual_saved["artifact"]["uri"] == f'{first["path"]}/revisions/{moved["new_revision"]}/project.json'
            assert actual_saved["artifact"]["bytes"] > 0 and expected_saved["artifact"]["bytes"] > 0
            save_input = {"expected_revision": second["revision_id"], "target": second_path}
            save_b = rpc("project.save", scope, save_input, receipt=request(epoch))
            assert complete(rpc, save_b) == complete(old, old("project.save", scope, save_input, receipt=request(old_epoch)))

        with connect(mp, mcp=True, receive=True) as mcp:
            assert mcp("project.open", {}, open_b, receipt=key_b) == ack_b
            assert mcp("project.open", {}, open_a, receipt=key_a) == ack_a
            assert mcp("canvas.apply", first_scope, move, receipt=move_key) == moved
            assert complete(mcp, save_b)["saved_revision"] == second["revision_id"]
            assert complete(mcp, save_a) == actual_saved
            fresh = complete(mcp, mcp("project.open", {}, open_a, receipt=request(epoch)))
            old_fresh = complete(old, old("project.open", {}, open_a, receipt=request(old_epoch)))
            assert editable(fresh["document"]) == editable(old_fresh["document"])
            assert fresh["revision_id"] == moved["new_revision"] == fresh["saved_revision"]
            assert complete(mcp, mcp("project.open", {}, open_b, receipt=request(epoch))) == result_b
    print(f'{first["path"]} {fresh["saved_revision"]} | {second_path} {second["revision_id"]} | 양쪽 저장 작업과 요청 재사용 일치')


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:4]))
