"""! @brief 공개 RC10 서비스에서 도체 이동과 과거 자료를 다시 읽는다.

@details 배포본의 Code 폴더를 첫 인수로 받고 두 번째 인수 아래에 독립
비교 작업 영역과 Rust 수신용 증거를 생성한다.
"""

import base64
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
import sys
from threading import Thread
import time
from uuid import UUID, uuid4

from rfad.application.canonical import canonical_bytes


PROJECT_PATH = "projects/도체 이동"
LINE_ID = str(UUID(int=3))
SOURCE = "! 비교 시험 원문\n# Hz S RI R 50\n1000000000 0.125 -0.25\n2000000000 -0.375 0.5\n".encode()


class Client:
    """! @brief 공개 RC10의 실제 stdio 서비스에 접속한다."""

    def __init__(self, code, workspace):
        self.process = subprocess.Popen(
            [sys.executable, "-X", "utf8", "-m", "rfad", "serve", "--workspace", str(workspace)],
            cwd=code,
            env=dict(os.environ, PYTHONPATH=str(code / "src")),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
        )
        self.responses = Queue()
        self.reader = Thread(target=self.read, daemon=True)
        self.reader.start()
        self.epoch = self.call("capabilities.get", self.params({}))["idempotency_policy"]["request_key_epoch"]

    def read(self):
        for line in self.process.stdout:
            self.responses.put(line)
        self.responses.put(b"")

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=10)
        self.reader.join(timeout=2)
        self.process.stdout.close()

    def params(self, data, project=None, mutate=False):
        result = {"contract_version": "rfad.api/2.0", "context": {}, "input": data}
        if project is not None:
            result["context"]["project_id"] = project
        if mutate:
            result.update(request_key=str(uuid4()), request_key_epoch=self.epoch)
        return result

    def call(self, method, params):
        identity = str(uuid4())
        request = {"jsonrpc": "2.0", "method": method, "params": params, "id": identity}
        self.process.stdin.write(json.dumps(request, ensure_ascii=False).encode() + b"\n")
        self.process.stdin.flush()
        response = json.loads(self.responses.get(timeout=30))
        assert response["id"] == identity and "error" not in response, response
        return response["result"]

    def job(self, method, data, project=None):
        task = self.call(method, self.params(data, project, mutate=True))
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            status = self.call("job.status", self.params({"job_id": task["job_id"]}))
            if status["state"] not in {"queued", "running"}:
                assert status["state"] == "completed", status
                return status["events"][-1]["operation_result"]
            time.sleep(0.02)
        raise TimeoutError(method)


def canvas_values(revision, operation, values):
    """! @brief RC10 2D 편집 요청의 입력 계약을 적용한다."""
    return {"expected_revision": revision, "command_id": str(uuid4()), "operation": operation, "values": values}


def setup(client):
    """! @brief 동일한 보드, 동박과 과거 복소 자료의 저장 개정을 만든다."""
    opened = client.job("project.open", {"open_mode": "create", "name": "도체 이동", "path": PROJECT_PATH})
    project = opened["project_id"]
    revision = opened["revision_id"]
    board_id, layer_id = (str(UUID(int=i)) for i in range(1, 3))
    for operation, values in (
        ("create_board", {"id": board_id, "width_mm": 60, "height_mm": 40}),
        ("create_layer", {"id": layer_id, "name": "상부 도체"}),
        ("create_line", {"id": LINE_ID, "layer_id": layer_id, "width_mm": 0.5, "start": [1, 2], "end": [10, 2]}),
    ):
        revision = client.call("canvas.apply", client.params(canvas_values(revision, operation, values), project, True))["new_revision"]
    opened = client.job("project.open", {"open_mode": "open", "path": PROJECT_PATH})
    geometry = deepcopy(opened["document"]["geometry"][0])
    geometry["source_ref"] = "비교 시험 설계 입력"
    geometry["start"][0]["source_refs"] = ["도체 이동 시험의 최초 좌표"]
    command = {"expected_revision": revision, "command_id": str(uuid4()), "type": "geometry.set", "payload": {"geometry": geometry}}
    revision = client.call("project.apply_command", client.params(command, project, True))["new_revision"]
    parameters = {
        "name": "과거 S11 자료",
        "file_name": "과거 S11.s1p",
        "format": "touchstone",
        "source_base64": base64.b64encode(SOURCE).decode(),
        "mapping": None,
        "declarations": {
            "conditions": {"measurement": None},
            "source_refs": ["비교 시험의 합성 복소 표본"],
            "wave_definition": "traveling",
            "phasor_convention": "exp(+j*omega*t)",
            "reference_planes": ["시험 기준면"],
            "current_orientation": ["into_dut"],
            "port_modes": ["single_ended"],
        },
    }
    data = {"expected_revision": revision, "operation": "import", "parameters": parameters}
    preview = client.call("network.preview", client.params(data, project))
    assert preview["can_apply"], preview
    data.update(command_id=str(uuid4()), review_hash=preview["review_hash"])
    imported = client.call("network.apply", client.params(data, project, True))
    revision = imported["new_revision"]
    saved = client.job("project.save", {"expected_revision": revision}, project)
    assert saved["saved_revision"] == revision
    return project, revision, imported["record_id"]


def coordinates(document):
    """! @brief 고정 도체의 시작점과 끝점의 SI 좌표를 읽는다."""
    geometry, = document["geometry"]
    assert geometry["id"] == LINE_ID
    return [[axis["value_si"] for axis in geometry[point]] for point in ("start", "end")]


def run(code, output):
    """! @brief 저장, 재시작, 동일 요청 재전송과 과거 결과의 불변성을 확인한다."""
    output.mkdir()
    workspace = output / "RC10 작업 영역"
    client = Client(code, workspace)
    try:
        project, initial, dataset = setup(client)
        opened = client.job("project.open", {"open_mode": "open", "path": PROJECT_PATH})
        first = opened["document"]
        assert coordinates(first) == [[0.001, 0.002], [0.01, 0.002]]
        archive = client.job("snapshot.create", {"expected_revision": initial}, project)
        sealed_path = workspace / archive["artifact"]["uri"]
        sealed = sealed_path.read_bytes()
        assert sealed == canonical_bytes(first)

        def get_result(revision):
            data = {"expected_revision": revision, "dataset_id": dataset, "offset": 0, "limit": 2, "row": 0, "column": 0}
            return client.call("network.get", client.params(data, project))

        before_result = get_result(initial)
        request = client.params(canvas_values(initial, "translate", {"id": LINE_ID, "dx_mm": 1, "dy_mm": 0}), project, True)
        receipt = client.call("canvas.apply", request)
        saved_revision = receipt["new_revision"]
        saved = client.job("project.save", {"expected_revision": saved_revision}, project)
        assert saved["saved_revision"] == saved_revision
        client.close()
        client = Client(code, workspace)
        opened = client.job("project.open", {"open_mode": "open", "path": PROJECT_PATH})
        assert opened["saved_revision"] == opened["revision_id"] == saved_revision
        assert opened["document"]["parent_revision_ids"] == [initial]
        assert client.call("canvas.apply", request) == receipt
        after = client.job("project.open", {"open_mode": "open", "path": PROJECT_PATH})
        assert after == opened
        assert sealed_path.read_bytes() == sealed
        for (x, y), (expected_x, expected_y) in zip(coordinates(after["document"]), [[0.002, 0.002], [0.011, 0.002]], strict=True):
            assert abs(x - expected_x) < 1e-15 and y == expected_y
        after_result = get_result(saved_revision)
        assert before_result["page"] == after_result["page"], after_result
        references = {key: before_result["entry"][key] for key in ("raw", "dataset", "normalized_hdf5")}
        for reference in references.values():
            raw = (workspace / reference["uri"]).read_bytes()
            assert hashlib.sha256(raw).hexdigest() == reference["sha256"]
            destination = output / "artifacts" / reference["uri"]
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_bytes(raw)
        for name, value in (
            ("initial.json", first),
            ("moved.json", after["document"]),
            ("request.json", request),
            ("receipt.json", receipt),
            ("result.json", {"artifacts": references, "page": after_result["page"]}),
        ):
            (output / name).write_bytes(canonical_bytes(value))
        print(json.dumps({"initial": initial, "saved": saved_revision, "coordinates_m": coordinates(after["document"]),
                          "snapshot_sha256": archive["artifact"]["sha256"], "saved_sha256": saved["checksum"],
                          "artifacts": references}, ensure_ascii=False, indent=2))
    finally:
        client.close()


if __name__ == "__main__":
    run(*(Path(arg).resolve() for arg in sys.argv[1:]))
