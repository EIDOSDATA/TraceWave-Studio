//! @brief 진단의 시각·범위 선택, 후보 권한과 무관한 이전 기록 탐색 및 최대 보관 수를 검증한다.

use super::{DesktopRuntimeCheck, DesktopRuntimePaths, Scope, View, navigation::movement};

/// @brief 한 작업자만 실패하는 검사로 두 응답과 우선 상세 대상을 구별한다.
fn check(time: &str, active_failure: bool) -> DesktopRuntimeCheck
{
    DesktopRuntimeCheck
    {
        cad: Ok("OCCT 응답".to_owned()),
        openems: if active_failure
        {
            Err("원래 실행 파일 오류".to_owned())
        }
        else
        {
            Ok("openEMS 응답".to_owned())
        },
        checked_at: time.to_owned(),
    }
}

/// @brief 과거 실패를 골라도 후보 기록과 현재 적용 검사 시각을 바꾸지 않는다.
#[test]
fn history_and_selected_json_do_not_replace_the_latest_check()
{
    let mut view = View::default();
    let paths = DesktopRuntimePaths::default();
    view.add(paths.clone(), check("이전", true), Scope::Active, false);
    view.add(paths, check("후보", false), Scope::Candidate, false);
    assert!(view.select(1));
    assert_eq!(view.worker, 1);
    let original = view.current().unwrap().clone();
    assert_eq!(original.scope.code(), "active");
    assert_eq!(original.check.checked_at, "이전");
    assert_eq!(original.check.openems.as_deref().unwrap_err(), "원래 실행 파일 오류");
    assert_eq!(view.latest().unwrap().check.checked_at, "후보");
    assert_eq!(view.latest().unwrap().scope.code(), "candidate");
    view.saving = true;
    assert!(!view.select(0));
    assert_eq!(view.current().unwrap().check.checked_at, "이전");
}

/// @brief 아홉 번째 검사에서 가장 오래된 기록만 제외하고 선택 범위와 저장 실패를 구별한다.
#[test]
fn newest_eight_survive_without_reporting_an_unsaved_change()
{
    let mut view = View::default();
    for i in 1..=9
    {
        view.add(DesktopRuntimePaths::default(), check(&i.to_string(), false), Scope::Save, i == 8);
    }
    assert_eq!(view.records.len(), 8);
    assert_eq!(view.current().unwrap().effect(), "재검사 후 경로 설정 미저장");
    assert_eq!(view.current().unwrap().scope.code(), "candidate_save_check");
    assert!(view.select(1));
    assert_eq!(view.current().unwrap().effect(), "재검사 후 경로 설정 저장 완료");
    assert!(view.select(7));
    assert_eq!(view.current().unwrap().check.checked_at, "2");
    assert!(!view.select(8));
    assert_eq!(movement(7, 8, "down"), None);
    assert_eq!(movement(7, 8, "home"), Some(0));
    assert_eq!(movement(0, 8, "end"), Some(7));
    assert_eq!(movement(0, 0, "end"), None);
    assert_eq!(movement(1, 2, "left"), Some(0));
}

/// @brief 검사 시각이 같아도 선택한 범위와 실제로 저장할 두 응답을 밝힌다.
#[test]
fn selected_row_and_export_identify_the_same_attempt()
{
    let mut view = View::default();
    for scope in [Scope::Active, Scope::Candidate, Scope::Save]
    {
        view.add(DesktopRuntimePaths::default(), check("같은 시각", false), scope, false);
    }
    for (index, caption) in ["저장 전 재검사", "후보 경로 검사", "적용 경로 검사"].into_iter().enumerate()
    {
        assert!(view.select(index));
        let record = view.current().unwrap();
        assert!(record.title(true).starts_with("선택 · "));
        assert!(!record.title(false).starts_with("선택 · "));
        for target in [caption, "같은 시각"]
        {
            assert!(record.title(true).contains(target));
            assert!(record.save_label().contains(target));
        }
        assert!(record.save_label().contains("CAD와 openEMS"));
    }
}

/// @brief 기존 파일 보호 안내는 이름 충돌에만 표시한다.
#[test]
fn collision_and_write_failure_have_distinct_recovery_messages()
{
    let message = |kind| super::export::export_error(tracewave_core::Error::Io(std::io::Error::from(kind)));
    let collision = message(std::io::ErrorKind::AlreadyExists);
    assert!(collision.contains("기존 파일을 유지"));
    assert!(collision.contains("다른 이름"));
    assert!(!message(std::io::ErrorKind::PermissionDenied).contains("기존 파일을 유지"));
}
