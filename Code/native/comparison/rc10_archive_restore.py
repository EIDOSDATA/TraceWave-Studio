"""! @brief 같은 공개 RC10 보존 ZIP을 독립 작업 영역 두 곳에 복원해 편집을 비교한다."""

from copy import deepcopy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
from uuid import uuid4
from zipfile import ZipFile

from rfad.application.projects import ProjectService


def editable(document):
    """! @brief 각 구현이 새로 발급하는 개정과 수정 시각을 제외한 설계를 읽는다."""
    value = deepcopy(document)
    value.pop("revision_id")
    value.pop("parent_revision_ids")
    value["metadata"].pop("modified_at")
    return value


def compare(core, bundle, root):
    """! @brief 봉인 원문 전체와 취소·재실행 결과를 두 구현에서 대조한다."""
    root.mkdir()
    receiver = root / "독립 RC10"
    native = root / "독립 Rust"
    legacy = [sys.executable, "-m", "rfad", "archive"]
    inspected = json.loads(subprocess.check_output([*legacy, "review-restore", "--workspace", receiver, "--file", bundle]))
    subprocess.run([*legacy, "restore", "--workspace", receiver, "--file", bundle,
                    "--review-hash", inspected["review_hash"]], check=True, capture_output=True)

    plan = json.loads(subprocess.check_output([core, "archive-review", bundle, native]))
    denied = subprocess.run([core, "archive-restore", bundle, native, "0" * 64], capture_output=True)
    assert denied.returncode and not native.exists()
    other = root / "검토하지 않은 대상"
    mismatch = subprocess.run([core, "archive-restore", bundle, other, plan["review_hash"]], capture_output=True)
    assert mismatch.returncode and not other.exists()
    accepted = json.loads(subprocess.check_output([core, "archive-restore", bundle, native, plan["review_hash"]]))
    assert accepted == plan
    blocked = subprocess.run([core, "archive-restore", bundle, native, plan["review_hash"]], capture_output=True)
    assert blocked.returncode

    with ZipFile(bundle) as archive:
        for row in json.loads(archive.read("manifest.json"))["files"]:
            name = row["uri"]
            destination = native / name.removeprefix("workspace/") if name.startswith("workspace/") else native / "archive" / name
            original = destination.read_bytes()
            assert len(original) == row["bytes"]
            assert hashlib.sha256(original).hexdigest() == row["sha256"]
        project = json.loads(archive.read("restore-index.json"))["project"]
        saved = archive.read("workspace/" + project["saved"]["uri"])
        head = archive.read("workspace/" + project["current"]["uri"])
    assert json.loads(subprocess.check_output([core, "inspect", native])) == json.loads(saved)
    assert not (native / "runs").exists()
    for source in plan["omitted"]:
        assert not (native / source["reference"]["uri"]).exists()

    peer = subprocess.Popen([core, "serve", native], stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def call(method, context, data, epoch=None):
        """! @brief 네이티브 공개 호출을 같은 stdio 세션에 전달한다."""
        params = {"contract_version": "rfad.api/2.0", "context": context, "input": data}
        if epoch is not None:
            params.update(request_key=str(uuid4()), request_key_epoch=epoch)
        peer.stdin.write((json.dumps({"jsonrpc": "2.0", "id": method, "method": method, "params": params}) + "\n").encode())
        peer.stdin.flush()
        response = json.loads(peer.stdout.readline())
        assert "result" in response, response
        return response["result"]

    try:
        epoch = call("capabilities.get", {}, {})["idempotency_policy"]["request_key_epoch"]
        project_id = plan["project_id"]
        context = {"project_id": project_id}
        current = plan["revision_id"]
        with ProjectService(receiver, auto_run=False) as service:
            for method in ["project.undo"] * plan["undo_count"] + ["project.redo"] * plan["undo_count"]:
                original = service.repository.load(service.journal.read()["projects"][project_id])
                expected = service.mutate(method, {
                    "contract_version": "rfad.api/2.0", "context": context, "request_key": str(uuid4()),
                    "request_key_epoch": service.policy()["request_key_epoch"],
                    "input": {"expected_revision": original["revision_id"], "command_id": str(uuid4())},
                })
                actual = call(method, context, {"expected_revision": current, "command_id": str(uuid4())}, epoch)
                current = actual["new_revision"]
                native_doc = json.loads((native / "revisions" / current / "project.json").read_bytes())
                old_doc = service.repository.load(service.journal.read()["projects"][project_id])
                assert editable(native_doc) == editable(old_doc), method
                assert actual["changed_ids"] == expected["changed_ids"]
                assert actual["invalidation_set"] == expected["invalidation_set"]
                for key in ("undo_count", "redo_count"):
                    assert actual["history"][key] == expected["history"][key]
        task = call("project.save", context, {"expected_revision": current}, epoch)
        status = call("job.status", {}, {"job_id": task["job_id"]})
        assert status["state"] == "completed"
    finally:
        peer.stdin.close()
        peer.wait(timeout=8)
        peer.stdout.close()
    assert editable(json.loads(subprocess.check_output([core, "inspect", native]))) == editable(json.loads(head))
    print(json.dumps({"archive_sha256": plan["archive_sha256"], "restored_revisions": plan["revision_count"],
                      "omitted_count": len(plan["omitted"]),
                      "undo_redo_each": plan["undo_count"], "saved_revision": current}, ensure_ascii=False))


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:4]))
