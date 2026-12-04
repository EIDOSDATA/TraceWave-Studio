"""! @brief 새 Rust 편집과 이전 결과를 공개 RC10에서 보존 ZIP으로 다시 연다."""

from contextlib import contextmanager
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from uuid import uuid4
from zipfile import ZipFile

from rfad.application.project_archive import prepare
from rfad.application.projects import ProjectService
from rc10_archive_restore import editable


def command(*args):
    """! @brief 각 CLI의 JSON 응답을 읽는다."""
    return json.loads(subprocess.check_output(args))


@contextmanager
def connection(core, project, project_id):
    """! @brief 독립 프로젝트의 공개 JSON-RPC 호출을 열고 종료한다."""
    with subprocess.Popen([core, "serve", project], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as peer:
        def call(method, data, context=None, epoch=None):
            """! @brief 편집 및 작업 요청 한 건을 보내고 결과를 찾는다."""
            args = {"contract_version": "rfad.api/2.0", "context": context or {}, "input": data}
            if epoch:
                args.update(request_key=str(uuid4()), request_key_epoch=epoch)
            peer.stdin.write((json.dumps({"jsonrpc": "2.0", "id": method, "method": method, "params": args}) + "\n").encode())
            peer.stdin.flush()
            response = json.loads(peer.stdout.readline())
            assert "result" in response, response
            return response["result"]

        epoch = call("capabilities.get", {})["idempotency_policy"]["request_key_epoch"]
        try:
            yield lambda method, data: call(method, data, {"project_id": project_id}, epoch), call
        finally:
            peer.stdin.close()
            peer.wait(timeout=8)


def compare(core, source, root):
    """! @brief 포함 범위, 저장점, 스냅샷 및 왕복 편집과 같은 원문 파일을 대조한다."""
    root.mkdir()
    native = root / "보낸 Rust"
    receiver = root / "받은 RC10"
    receiver_native = root / "받은 Rust"
    intake = command(core, "archive-review", source, native)
    command(core, "archive-restore", source, native, intake["review_hash"])
    old_revision = intake["revision_id"]
    project_id = intake["project_id"]
    old = command(core, "archive-export-preview", native, "include")
    unchanged = root / "원래 파일.rfad.zip"
    command(core, "archive-export-build", native, "include", unchanged, old["review_hash"])
    with ZipFile(source) as original, ZipFile(unchanged) as reissued:
        assert original.namelist() == reissued.namelist()
        assert all(original.read(name) == reissued.read(name) for name in original.namelist())
        original_index = json.loads(original.read("restore-index.json"))

    geometry_id = "00000000-0000-0000-0000-000000000003"
    move_id = str(uuid4())
    with connection(core, native, project_id) as (mutate, call):
        move = mutate("canvas.apply", {"expected_revision": old_revision, "command_id": move_id,
                      "operation": "translate", "values": {"id": geometry_id, "dx_mm": 1, "dy_mm": 0}})
        saved = move["new_revision"]
        save = mutate("project.save", {"expected_revision": saved})
        assert call("job.status", {"job_id": save["job_id"]})["state"] == "completed"
        snap = mutate("snapshot.create", {"expected_revision": saved, "description": "새 저장 개정"})
        snap_event = call("job.status", {"job_id": snap["job_id"]})["events"][-1]
        assert snap_event["state"] == "completed"
        snapshot = snap_event["operation_result"]["snapshot_id"]
        current = saved
        for method in ["project.undo", "project.undo", "project.redo", "project.redo", "project.undo"]:
            response = mutate(method, {"expected_revision": current, "command_id": str(uuid4())})
            current = response["new_revision"]
        assert response["history"]["redo_count"] == 1

    edited = root / "새 편집 포함.rfad.zip"
    duplicate = root / "같은 검토 재발행.rfad.zip"
    omitted = root / "원문 공유 제외.rfad.zip"
    plan = command(core, "archive-export-preview", native, "include")
    decline = subprocess.run([core, "archive-export-build", native, "include", edited, old["review_hash"]],
                             capture_output=True)
    assert decline.returncode and not edited.exists()
    result = command(core, "archive-export-build", native, "include", edited, plan["review_hash"])
    command(core, "archive-export-build", native, "include", duplicate, plan["review_hash"])
    assert edited.read_bytes() == duplicate.read_bytes()
    decline = subprocess.run([core, "archive-export-build", native, "include", edited, plan["review_hash"]],
                             capture_output=True)
    assert decline.returncode and sha256(edited.read_bytes()).hexdigest() == result["archive_sha256"]
    limited = command(core, "archive-export-preview", native, "omit")
    command(core, "archive-export-build", native, "omit", omitted, limited["review_hash"])
    assert limited["missing_count"] == 4

    head = json.loads((native / "revisions" / current / "project.json").read_bytes())
    saved_doc = command(core, "inspect", native)
    with ZipFile(edited) as archive:
        index = json.loads(archive.read("restore-index.json"))
        for identity, row in original_index["commands"].items():
            assert index["commands"][identity] == row
        for identity, row in original_index["snapshots"].items():
            assert index["snapshots"][identity] == row
        assert index["project"]["history"]["redo"] == [move_id]
        assert index["snapshots"][snapshot]["revision_id"] == saved
        assert sum("history_action" in row for row in index["commands"].values()) == 5
        with ZipFile(source) as original:
            for name in original.namelist():
                if name.startswith("workspace/"):
                    assert original.read(name) == archive.read(name), name

    legacy = [sys.executable, "-m", "rfad", "archive"]
    inspected = command(*legacy, "review-restore", "--workspace", receiver, "--file", edited)
    assert (inspected["revision_id"], inspected["saved_revision"]) == (current, saved)
    command(*legacy, "restore", "--workspace", receiver, "--file", edited, "--review-hash", inspected["review_hash"])
    lower = command(*legacy, "review-restore", "--workspace", root / "제외본 검토 RC10", "--file", omitted)
    assert lower["missing_count"] == 4
    incoming = command(core, "archive-review", edited, receiver_native)
    command(core, "archive-restore", edited, receiver_native, incoming["review_hash"])
    assert command(core, "inspect", receiver_native) == saved_doc
    with ProjectService(receiver, auto_run=False) as service:
        project = service.journal.read()["projects"][project_id]
        assert service.repository.load(project) == head
        assert json.loads(service.journal.read_document(project["saved"])) == saved_doc
        assert prepare(service, project_id, current, True)["review_hash"] == plan["review_hash"]
        with connection(core, receiver_native, project_id) as (mutate, _):
            for method in ["project.redo", "project.undo", "project.undo", "project.redo"]:
                old = service.repository.load(service.journal.read()["projects"][project_id])
                expected = service.mutate(method, {
                    "contract_version": "rfad.api/2.0", "context": {"project_id": project_id},
                    "request_key": str(uuid4()), "request_key_epoch": service.policy()["request_key_epoch"],
                    "input": {"expected_revision": old["revision_id"], "command_id": str(uuid4())},
                })
                actual = mutate(method, {"expected_revision": current, "command_id": str(uuid4())})
                changed = json.loads((receiver_native / "revisions" / actual["new_revision"] / "project.json").read_bytes())
                old = service.repository.load(service.journal.read()["projects"][project_id])
                assert editable(changed) == editable(old)
                assert all(actual[key] == expected[key] for key in ("history", "changed_ids", "invalidation_set"))
                current = actual["new_revision"]
    print(json.dumps({"archive_sha256": result["archive_sha256"], "zip_bytes": result["estimated_bytes"],
                      "revisions": len(index["project"]["revisions"]), "commands": len(index["commands"]),
                      "snapshots": len(index["snapshots"]), "omitted": limited["missing_count"],
                      "saved_revision": saved, "received_head": inspected["revision_id"]}, ensure_ascii=False))


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:4]))
