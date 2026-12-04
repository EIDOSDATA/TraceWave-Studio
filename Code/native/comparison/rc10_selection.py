"""! @brief 공개 RC10에서 채택·저장한 PCB 원문과 이후 사용자 수정을 대조한다."""

from copy import deepcopy
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from uuid import uuid4

from rfad.application.canonical import canonical_bytes
from rfad.application.projects import ProjectService
from rfad.catalog.service import CatalogService


def quantity(value, dimension, unit):
    """! @brief 명시한 시험 수량의 SI와 출처를 반환한다."""
    return {"value_si": value, "dimension": dimension, "display_unit": unit,
            "status": "user_entered", "source_refs": []}


def capture(root, database):
    """! @brief RC10의 공개 명령으로 카탈로그 채택과 직접 수정의 저장 개정을 만든다."""
    with sqlite3.connect(database.as_uri() + "?mode=ro", uri=True) as reader:
        record, = reader.execute("SELECT record_id FROM observations WHERE dk BETWEEN 2 AND 8 ORDER BY record_id LIMIT 1").fetchone()
    status = CatalogService(database).status()
    with ProjectService(root / "RC10 작업", auto_run=False, catalog_database=database) as service:
        project_id = None

        def params(input_, mutation):
            """! @brief 공개 컨텍스트와 변경 요청의 접수 정보를 만든다."""
            request = {"contract_version": "rfad.api/2.0", "context": {"project_id": project_id} if project_id else {},
                       "input": input_}
            if mutation:
                request.update(request_key=str(uuid4()), request_key_epoch=service.policy()["request_key_epoch"])
            return request

        def wait(method, input_):
            """! @brief 공개 파일 작업의 완료 이벤트를 가져온다."""
            ack = service.mutate(method, params(input_, True))
            assert service.run_next()
            status = service.status({"contract_version": "rfad.api/2.0", "context": {}, "input": {"job_id": ack["job_id"]}})
            assert status["state"] == "completed", status
            return status["events"][-1]["operation_result"]

        opened = wait("project.open", {"path": "projects/기판 원본", "open_mode": "create", "name": "PCB 채택 대조"})
        project_id = opened["project_id"]

        def document():
            """! @brief RC10이 검사한 현재 개정의 원본을 읽는다."""
            return service.repository.load(service.journal.read()["projects"][project_id])

        def edit(kind, payload):
            """! @brief 변경을 표준 공개 명령으로 적용한다."""
            return service.mutate("project.apply_command", params({
                "expected_revision": document()["revision_id"], "command_id": str(uuid4()), "type": kind, "payload": payload,
            }, True))

        edit("board.set", {"board": {
            "id": str(uuid4()), "frame_id": opened["document"]["frames"]["board"]["id"], "thickness_convention": "finished",
            "outline": {"kind": "rectangle", "width": quantity(0.06, "length", "mm"),
                        "height": quantity(0.04, "length", "mm")},
        }})
        candidate = {"expected_revision": document()["revision_id"], "selection_id": str(uuid4()), "specification": {
            "catalog_id": status["catalog_id"], "source": None, "materials": [{
                "key": "core", "name": "명시한 시험 유전체", "properties": {
                    "epsilon_r": {"mode": "catalog", "record_id": record, "reason": "RC10 원문의 Dk를 대조한다."},
                    "tan_delta": {"mode": "missing", "reason": "감쇠 물성 미정"},
                    "conductivity": {"mode": "user", "value": 0, "reason": "별도 전도도 입력"},
                }, "validity_hz": {"min": None, "max": None, "reason": "검증용 입력의 적용 대역 미정"},
            }], "layers": [
                {"key": "bottom", "name": "하부 동박", "role": "conductor", "thickness_mm": 0.035},
                {"key": "core", "name": "기판", "role": "dielectric", "thickness_mm": 1.0},
                {"key": "top", "name": "상부 동박", "role": "conductor", "thickness_mm": 0.035},
            ], "layout_reason": "제공한 치수의 대조용 적층", "material_assignments": {"core": "core"},
        }}
        initial = root / "후보 기준.json"
        initial.write_bytes(canonical_bytes(document()))
        preview = service.pcb_selection.preview(params(candidate, False))
        assert preview["can_apply"], preview["issues"]
        service.mutate("pcb.selection.apply", params({
            **candidate, "preview_hash": preview["preview_hash"], "command_id": str(uuid4()),
        }, True))

        def snapshot(label):
            """! @brief 공개 저장 후 자료 조회 DTO와 원본 파일을 같은 시점에 기록한다."""
            current = document()
            wait("project.save", {"expected_revision": current["revision_id"]})
            original = root / f"{label}.json"
            original.write_bytes(canonical_bytes(current))
            return original, {
                "pcb.selection.get": ({}, service.pcb_selection.get(params({}, False))),
                "pcb.selection.context": ({}, service.pcb_selection.context(params({}, False))),
            }

        before = snapshot("채택 당시")
        later = {"expected_revision": document()["revision_id"], "selection_id": str(uuid4()),
                 "specification": {"source": None, "materials": [], "notes": ["이전 선택의 원문을 계속 사용한다."]}}
        before[1]["pcb.selection.preview"] = (later, service.pcb_selection.preview(params(later, False)))
        material = deepcopy(document()["materials"][0])
        material["epsilon_r"] = quantity(3.8, "dimensionless", "1")
        edit("material.set", {"material": material})
        after = snapshot("직접 수정")
    return project_id, ((initial, {"pcb.selection.preview": (candidate, preview)}), before, after)


def compare(executable, database, root):
    """! @brief 후보 미리보기와 독립 저장 개정의 두 공개 전송을 대조한다."""
    root.mkdir()
    project, cases = capture(root, database)
    for index, (original, expected) in enumerate(cases):
        environment = dict(os.environ)
        environment.pop("TRACEWAVE_CATALOG", None)
        if any("catalog_id" in args.get("specification", {}) for args, _ in expected.values()):
            environment["TRACEWAVE_CATALOG"] = str(database)
        native = root / f"독립 Rust 사본 {index}"
        subprocess.run([executable, "init", native, original], check=True, capture_output=True)
        state_before = (native / "state.json").read_bytes()
        context = {"project_id": project}
        requests = b"".join(canonical_bytes({
            "jsonrpc": "2.0", "id": method, "method": method,
            "params": {"contract_version": "rfad.api/2.0", "context": context, "input": args},
        }) + b"\n" for method, (args, _) in expected.items())
        output = subprocess.run([executable, "serve", native], input=requests, env=environment, check=True, capture_output=True).stdout
        replies = {row["id"]: row for row in map(json.loads, output.splitlines())}
        for method, (_, value) in expected.items():
            assert replies[method].get("result") == value, replies[method]
        requests = [
            {"jsonrpc": "2.0", "id": "init", "method": "initialize", "params": {"protocolVersion": "2025-11-25"}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            *({"jsonrpc": "2.0", "id": method, "method": "tools/call", "params": {
                "name": method, "arguments": {"context": context, "input": args},
            }} for method, (args, _) in expected.items()),
        ]
        wire = b"".join(canonical_bytes(request) + b"\n" for request in requests)
        output = subprocess.run([executable, "mcp", native], input=wire, env=environment, check=True, capture_output=True).stdout
        replies = {row["id"]: row for row in map(json.loads, output.splitlines())}
        for method, (_, value) in expected.items():
            assert replies[method]["result"]["structuredContent"] == value
        assert (native / "state.json").read_bytes() == state_before
        assert json.loads(subprocess.check_output([executable, "inspect", native])) == json.loads(original.read_bytes())
        for method, (_, value) in expected.items():
            if method == "pcb.selection.get":
                print(json.dumps({"revision": value["revision_id"], "modified": value["modified_since_selection"],
                                  "changed": len(value["changed_selected_fields"])}, ensure_ascii=False))
            if method == "pcb.selection.preview":
                print(json.dumps({"preview_hash": value["preview_hash"], "evidence_ids": value["evidence_ids"],
                                  "retained_selections": len(value["retained_selections"])}, ensure_ascii=False))


if __name__ == "__main__":
    compare(*(Path(arg).resolve() for arg in sys.argv[1:4]))
