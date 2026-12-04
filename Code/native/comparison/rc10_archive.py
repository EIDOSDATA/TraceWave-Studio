"""! @brief 공개 RC10에서 발행한 새 보존 ZIP의 검토 정보와 봉인 실패를 대조한다."""

import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZIP_STORED, ZipFile


def compare(core, bundle, restored):
    """! @brief 두 검토기에서 같은 개정, 원문 수, 범위와 누락 자료를 읽는다."""
    expected = json.loads(subprocess.check_output([
        sys.executable, "-m", "rfad", "archive", "review-restore",
        "--workspace", restored, "--file", bundle,
    ]))
    actual = json.loads(subprocess.check_output([core, "archive-review", bundle]))
    for name in ("profile", "project_id", "path", "revision_id", "saved_revision", "content_hash",
                 "archive_sha256", "scope", "omitted"):
        assert actual[name] == expected[name]
    for key, legacy in (("file_count", "files"), ("command_count", "commands"), ("snapshot_count", "snapshots")):
        assert actual[key] == expected[legacy]
    assert len(actual["unavailable_parents"]) == expected["unavailable_parent_count"]
    with TemporaryDirectory() as scratch, ZipFile(bundle) as source:
        invalid = Path(scratch) / "봉인값 변경.rfad.zip"
        selected = next(name for name in source.namelist() if name.endswith("/project.json"))
        with ZipFile(invalid, "w", compression=ZIP_STORED) as target:
            for entry in source.infolist():
                payload = source.read(entry)
                if entry.filename == selected:
                    payload = bytes([payload[0] ^ 1]) + payload[1:]
                target.writestr(entry, payload)
        native = subprocess.run([core, "archive-review", invalid], capture_output=True)
        legacy = subprocess.run([
            sys.executable, "-m", "rfad", "archive", "review-restore",
            "--workspace", restored, "--file", invalid,
        ], capture_output=True)
        assert native.returncode and legacy.returncode
    return actual


if __name__ == "__main__":
    print(json.dumps(compare(*(Path(arg).resolve() for arg in sys.argv[1:4])), ensure_ascii=False))
