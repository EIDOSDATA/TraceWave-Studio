//! @brief 시안 57의 도구 식별, 개별 오류와 다시 검사한 실제 응답을 확인한다.

use super::{cad_version, openems_identity};
use crate::DesktopRuntimePaths;
use std::path::PathBuf;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// @brief 중복 필드의 마지막 값이 지원 버전이더라도 정상 CAD 작업자로 인정하지 않는다.
#[test]
fn ambiguous_cad_identity_is_not_a_successful_shape_check()
{
    for invalid in [
        r#"{"probe":"tracewave.cad.probe/1","occt":"   "}"#,
        r#"{"probe":"tracewave.cad.probe/1","occt":"7.9.2","occt":"7.9.3"}"#,
        r#"{"probe":"tracewave.cad.probe/0","probe":"tracewave.cad.probe/1","occt":"7.9.3"}"#,
    ]
    {
        assert!(cad_version(invalid.as_bytes().to_vec()).is_err());
    }
    let mismatch = cad_version(br#"{"probe":"tracewave.cad.probe/1","occt":"7.9.2"}"#.to_vec()).unwrap_err();
    assert!(mismatch.contains("7.9.2"));
    assert!(mismatch.contains("7.9.3"));
}

/// @brief 첫 일치 이후의 충돌, 다른 프로그램 이름과 더 긴 버전 문자열을 구분한다.
#[test]
fn solver_and_probe_require_the_same_unambiguous_versions()
{
    let good = " | openEMS 64bit -- version v0.37.0\r\n\tCSXCAD -- Version: v0.7.0\r\n";
    assert_eq!(openems_identity(&good.repeat(2)).unwrap(), "openEMS 0.37.0 · CSXCAD 0.7.0");
    for invalid in [
        good.replace("openEMS", "other"),
        good.replace("v0.37.0", "v0.37.01"),
        good.replace("v0.7.0", "v0.7.0-dev"),
        format!("{good}| openEMS 64bit -- version v0.38.0"),
        format!("{good}CSXCAD -- Version: v0.6.0"),
    ]
    {
        assert!(openems_identity(&invalid).is_err(), "{invalid}");
    }
}

/// @brief 지정하지 않은 실행 파일과 파일이 아닌 경로를 서로 다른 오류로 돌려준다.
#[test]
fn independent_diagnostics_keep_missing_path_and_directory_distinct()
{
    let folder = tempfile::tempdir().unwrap();
    let paths = DesktopRuntimePaths { cad: None, openems: Some(folder.path().to_path_buf()) };
    let result = paths.check();
    assert_eq!(result.cad.unwrap_err(), "실행 경로를 구성하십시오.");
    assert_eq!(result.openems.unwrap_err(), "구성 경로에서 실행 파일을 찾을 수 없습니다.");
    OffsetDateTime::parse(&result.checked_at, &Rfc3339).unwrap();
}

/// @brief 한글 경로의 CAD 오류와 정상 openEMS를 함께 기록한 뒤 재검사 결과를 별도로 보존한다.
#[test]
#[ignore = "실제 OCCT 작업자와 네이티브 openEMS·CSXCAD가 필요합니다."]
fn actual_workers_recover_without_overwriting_the_first_check()
{
    let root = tempfile::tempdir().unwrap();
    let mut paths = DesktopRuntimePaths
    {
        cad: Some(root.path().join("연결 시험").join("없는 CAD.exe")),
        openems: Some(PathBuf::from(std::env::var_os("TRACEWAVE_OPENEMS").unwrap())),
    };
    let first = paths.check();
    assert!(first.cad.as_ref().unwrap_err().contains("실행 파일을 찾을 수 없습니다."));
    assert_eq!(first.openems.as_ref().unwrap(), "openEMS 0.37.0 · CSXCAD 0.7.0");
    paths.cad = Some(PathBuf::from(std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap()));
    let next = paths.check();
    assert_eq!(next.cad.unwrap(), "OCCT 7.9.3 · 임시 형상 유효");
    assert_eq!(next.openems, first.openems);
    assert!(first.cad.is_err());
    OffsetDateTime::parse(&first.checked_at, &Rfc3339).unwrap();
    OffsetDateTime::parse(&next.checked_at, &Rfc3339).unwrap();
}
