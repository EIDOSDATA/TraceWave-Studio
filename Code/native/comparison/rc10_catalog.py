"""! @brief 공개 RC10과 Rust CLI가 같은 봉인 카탈로그를 읽는지 비교한다."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from rfad.catalog.service import CatalogService


def verify(executable, database):
    """! @brief 일곱 개체의 검색, 페이지, 원문 구간과 해시를 대조한다."""
    legacy = CatalogService(database)
    reference = legacy.status()
    args = [executable, "catalog", database]
    native = json.loads(subprocess.check_output([*args, "status"]))
    for key in ("schema", "catalog_id", "import_version", "source_canonical_sha256", "source_index_sha256"):
        assert native[key] == reference[key]

    with TemporaryDirectory() as temporary:
        input_file = Path(temporary) / "조회 입력.json"

        def query(method, payload):
            """! @brief 두 프로세스에 같은 요청 객체를 전달한다."""
            input_file.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
            actual = json.loads(subprocess.check_output([*args, method, input_file]))
            expected = getattr(legacy, method)(payload)
            assert actual == expected, (method, payload)
            return actual

        for entity in reference["entities"]:
            initial = query("search", {"entity": entity, "limit": 100, "include_total": True})
            first = initial["items"][0]
            assert initial["total_count"] == reference["counts"][entity] == native["counts"][entity]
            offset = initial["next_offset"]
            listed = initial["returned_count"]
            while offset is not None:
                page = query("search", {"entity": entity, "limit": 100, "offset": offset, "catalog_id": native["catalog_id"]})
                listed += page["returned_count"]
                offset = page["next_offset"]
            assert listed == initial["total_count"]
            fragments = []
            offset = 0
            while offset is not None:
                raw = query("get", {"entity": entity, "id": first["id"], "catalog_id": native["catalog_id"],
                                    "raw_offset": offset, "raw_limit": 13 if entity in ("sources", "products") else 8192})["raw"]
                fragments.append(raw["text"])
                offset = raw["next_offset"]
            assert hashlib.sha256("".join(fragments).encode()).hexdigest() == first["raw_sha256"]
        query("search", {"entity": "sources", "query": "Rogers", "filters": {"local_available": True}})
        query("search", {"entity": "products", "query": "%_", "include_total": True})
        query("search", {"entity": "observations", "filters": {
            "frequency_ghz": 10.0, "frequency_property": "dk", "frequency_mode": "contains",
        }})
        query("search", {"entity": "observations", "filters": {
            "frequency_ghz": 10.0, "frequency_property": "df", "frequency_mode": "exact",
        }})
        query("search", {"entity": "stackups", "filters": {"layer_count": 4, "native_available": True}})
    return {"catalog_id": native["catalog_id"], "matching_counts": native["counts"]}


if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1]), Path(sys.argv[2])), ensure_ascii=False))
