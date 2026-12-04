"""! @brief 공개 RC10의 후처리로 Rust 네이티브 두 포트 파형을 대조한다."""

import hashlib
import json
from pathlib import Path
import sys

import numpy as np

from rfad.adapters.network_touchstone import parse_touchstone
from rfad.adapters.solvers.openems.pcb_multiport import port_waves, scattering


def verify(root):
    """! @brief 완료된 같은 여기의 봉인, 기준면, 복소 값과 Touchstone을 비교한다."""
    case = json.loads((root / "case.json").read_bytes())
    dataset = json.loads((root / "network.json").read_bytes())
    manifest = json.loads((root / "manifest.json").read_bytes())
    for item in manifest["artifacts"]:
        payload = (root / item["uri"]).read_bytes()
        assert len(payload) == item["bytes"]
        assert hashlib.sha256(payload).hexdigest() == item["sha256"]

    ports = {"ports": [{**port, "number": index + 1} for index, port in enumerate(case["ports"])]}
    frequency = np.asarray(case["frequency_hz"])
    columns = [port_waves(root / f"excitation-{drive}", ports, frequency) for drive in (1, 2)]
    waves = [np.asarray(column).transpose(2, 1, 0) for column in zip(*columns)]
    matrix, condition = scattering(*waves)
    values = np.asarray(dataset["values_ri"])
    values = values[..., 0] + 1j * values[..., 1]
    assert dataset["reference_planes"] == [port["reference_plane"] for port in case["ports"]]
    np.testing.assert_allclose(matrix, values, rtol=0, atol=1e-12)
    condition_delta = abs(condition - dataset["conditions"]["max_incident_matrix_condition"])
    assert condition_delta < 1e-12

    touchstone = parse_touchstone((root / "network.s2p").read_bytes(), "network.s2p")
    assert touchstone["port_count"] == 2
    for key in ("frequency_hz", "values_ri", "z0_ohm"):
        assert touchstone["network"][key] == dataset[key]
    return {
        "max_complex_delta": float(np.max(np.abs(matrix - values))),
        "max_condition_delta": condition_delta,
        "reference_planes": dataset["reference_planes"],
        "touchstone_numeric_fields_identical": True,
    }


if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1])), ensure_ascii=False))
