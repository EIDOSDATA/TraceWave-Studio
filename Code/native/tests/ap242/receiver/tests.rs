//! @brief 판본을 섞거나 원본을 잘못 연결한 기록이 통과하지 않는지 합성 자료로 확인한다.

use super::{Source, checks, logs};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::ErrorKind;

/// @brief UTF-8 손상과 잘못된 인코딩은 해시가 같아도 거절하고, 줄바꿈을 정규화하지 않는다.
#[test]
fn original_bytes_distinguish_missing_corrupt_and_reencoded_logs()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("수신 검증.stderr.log");
    let digest = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let text = "고정 기록\r\n";
    let hash = digest(text.as_bytes());
    assert_eq!(logs::checked(&path, &hash).unwrap_err().kind(), ErrorKind::NotFound);
    fs::write(&path, text).unwrap();
    assert_eq!(logs::checked(&path, &hash).unwrap(), text);
    for bytes in [b"\xff".as_slice(), b"A\0B\0", b"\xef\xbb\xbftext", b""]
    {
        fs::write(&path, bytes).unwrap();
        assert_eq!(logs::checked(&path, &digest(bytes)).unwrap_err().kind(), ErrorKind::InvalidData);
    }
    for changed in ["고정 기록\n", "고정 기", "고정 변조\r\n"]
    {
        fs::write(&path, changed).unwrap();
        assert_eq!(logs::checked(&path, &hash).unwrap_err().kind(), ErrorKind::InvalidData);
    }
}

/// @brief 실제 사본 없이도 동일 이름과 다른 ID 또는 판본별 누락을 구분한다.
#[test]
fn all_four_attempts_must_belong_to_the_same_input_and_skip_every_solid()
{
    let source = Source {instances:30, solids:[3, 5].into(), bounds:12, cylinders:Default::default()};
    let mut log = String::new();
    for edition in ["ap242e4", "ap242e3", "ap242e2", ""]
    {
        log.push_str("Writing output file [/var/tmp/tracewave-brlcad-binary-7460/strict-cases/example.g] ...no usable geometry was produced\n");
        log.push_str("OpenNURBS structural validation failed\nm_type is not outer.\n");
        log.push_str("Skipped STEP roots (2): #3(MANIFOLD_SOLID_BREP) #5(MANIFOLD_SOLID_BREP)\n");
        if !edition.is_empty()
        {
            log.push_str(&format!("WARNING: AP242 {edition} binding could not produce usable geometry\n"));
        }
    }
    log.push_str("ERROR: STEP import failed\n");
    assert!(checks::strict(&log, "example", &source));
    for (original, replacement) in [
        ("example.g", "other.g"),
        ("#5(", "#3("),
        ("#5(", "#7("),
        ("#5(MANIFOLD_SOLID_BREP)", ""),
        ("ap242e3", "ap242e2"),
        ("Writing output file [", ""),
        ("ERROR: STEP import failed", ""),
    ]
    {
        assert!(!checks::strict(&log.replacen(original, replacement, 1), "example", &source));
    }
}

/// @brief 보정 출력의 성공 문구만으로 다른 실행이나 사라진 공차 경고를 인정하지 않는다.
#[test]
fn repaired_output_requires_the_source_loop_and_tolerance_warning()
{
    let source = Source {instances:30, solids:[3, 5].into(), bounds:12, cylinders:[7, 9, 11, 13].into()};
    let output = concat!(
        "Loaded 30 instances from STEP file \"/var/tmp/tracewave-brlcad-binary-7460/strict-cases/example.step\"\n",
        "Manifold_Solid_Brep...2\nFace_Bound...12\n"
    );
    let log = concat!(
        "Writing output file [/var/tmp/tracewave-brlcad-binary-7460/strict-cases/example.safe.g] ...done!\n",
        "information: MANIFOLD_SOLID_BREP: classified the only FACE_BOUND loop as the outer boundary (count=12)\n",
        "warning: EDGE_LOOP: source edge/surface geometry exceeded the declared tolerance; ",
        "adjusted affected OpenNURBS edge tolerances after dense validation [representative=#7] (count=4)\n"
    );
    assert!(checks::loaded(output, "example", &source, 1));
    assert!(!checks::loaded(output, "other", &source, 1));
    assert!(!checks::loaded(&output.repeat(2), "example", &source, 1));
    assert_eq!(checks::safe(log, "example", &source), Some(4));
    for (from, to) in [(".safe.g", ".g"), ("#7", "#5"), ("count=4", "count=0"), ("warning:", "information:")]
    {
        assert!(checks::safe(&log.replace(from, to), "example", &source).is_none());
    }
    assert!(!checks::strict(log, "example", &source));
}
