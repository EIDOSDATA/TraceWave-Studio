"""! @brief 공개 RC10에서 독립 CAD 시험 개정과 게시 패키지를 획득한다.

@details 비교 환경의 PYTHONPATH에는 공개 RC10 배포 묶음의 Code/src와
Code/tests가 필요하다. 첫 인수는 아직 비어 있는 새 시험 경로다.
"""

from pathlib import Path
import sys

from rfad.application.cad_jobs import CadRuntime
from rfad.application.canonical import canonical_bytes
from rfad.application.projects import ProjectService
from test_cad_worker_process import cad_request, register_fixture, status


def capture(output):
    """! @brief 워커의 완료와 봉인 참조를 확인한 뒤 비교에 쓸 매니페스트를 기록한다."""
    output.mkdir()
    runtime = CadRuntime(Path(sys.executable))
    with ProjectService(output / "RC10 CAD", cad_runtime=runtime, auto_run=False) as service:
        document, snapshot = register_fixture(service)
        method = "geometry.build"
        task = service.mutate(method, cad_request(service, document, snapshot, method))
        assert service.cad.run_next()
        completed = status(service, task["job_id"])
        assert completed["state"] == "completed", completed
        manifest = next(row for row in completed["artifacts"] if row["role"] == "manifest")
        (output / "initial.json").write_bytes(canonical_bytes(document))
        (output / "manifest.json").write_bytes(service.journal.read_artifact(manifest))


if __name__ == "__main__":
    capture(Path(sys.argv[1]).resolve())
