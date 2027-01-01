//! @brief 표시 경로가 같아도 미확인 선택을 저장하지 않고, 자동 복원과 명시 선택을 구별한다.

use super::{Checked, DesktopRuntimeCheck, DesktopRuntimePaths, Notice};

/// @brief 다른 창과 충돌하면 미적용 후보 중 실제로 변경한 프로그램부터 확인한다.
#[test]
fn blocked_paths_show_the_changed_candidate_before_the_unchanged_program()
{
    use super::{Worker, pending_worker};
    let saved = DesktopRuntimePaths::default();
    let mut draft = saved.clone();
    assert!(pending_worker(&saved, &draft, Worker::Cad).is_none());
    draft.openems = Some("해석.exe".into());
    assert!(matches!(pending_worker(&saved, &draft, Worker::Cad), Some(Worker::OpenEms)));
    draft.cad = Some("형상.exe".into());
    assert!(matches!(pending_worker(&saved, &draft, Worker::OpenEms), Some(Worker::OpenEms)));
    assert!(matches!(pending_worker(&saved, &draft, Worker::Cad), Some(Worker::Cad)));
    draft.openems = None;
    assert!(matches!(pending_worker(&saved, &draft, Worker::OpenEms), Some(Worker::Cad)));
}

/// @brief 후보 재검사 시각은 저장 성공이나 적용 경로의 응답으로 표시하지 않는다.
#[test]
fn candidate_probe_explains_local_programs_and_keeps_save_rejection_separate()
{
    use super::panel::{VERIFICATION, candidate_state};
    use crate::environment::Scope;
    assert!(VERIFICATION.contains("이 PC의 CAD 임시 형상 생성과 openEMS·CSXCAD 버전 응답"));
    assert_eq!(candidate_state(None, None, false), "후보 실행 파일의 응답을 확인하세요.");
    assert_eq!(candidate_state(None, None, true), "후보 유지 · 적용 경로 변경 없음");
    assert_eq!(candidate_state(None, Some("12:34:56"), true), "후보 검사 시각 12:34:56");
    assert_eq!(candidate_state(Some(Scope::Candidate), Some("이전"), true), "후보 경로 검사 중");
    assert_eq!(candidate_state(Some(Scope::Save), Some("이전"), false), "저장 전 재검사 중");
}

/// @brief 실제 작업자를 실행하지 않고 확인 시각과 응답만 구별하는 입력이다.
fn inspected(cad: Option<&str>, openems: Option<&str>) -> DesktopRuntimeCheck
{
    DesktopRuntimeCheck
    {
        cad: cad.map(str::to_owned).ok_or_else(|| "CAD 응답 없음".to_owned()),
        openems: openems.map(str::to_owned).ok_or_else(|| "해석 응답 없음".to_owned()),
        checked_at: "검수 시각".to_owned(),
    }
}

/// @brief 명시 선택과 자동 선택이 같은 파일로 해석되어도 검사는 공유하지 않는다.
#[test]
fn same_location_is_not_the_same_selection()
{
    let automatic = DesktopRuntimePaths::default();
    let explicit = DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: None };
    let review = Checked
    {
        selection: explicit.clone(),
        effective: explicit.clone(),
        response: inspected(Some("OCCT"), None),
    };
    assert!(review.matches(&explicit, &explicit));
    assert!(!review.matches(&automatic, &explicit));
    assert!(!review.matches(&explicit, &automatic));
    assert!(review.acceptable(&automatic, &review.response));
    assert!(!review.acceptable(&explicit, &review.response));
}

/// @brief 두 파일을 바꿀 때 한쪽 실패 또는 검사 사이 버전 변경으로 설정이 저장되지 않는다.
#[test]
fn changed_workers_need_the_same_successful_response_before_save()
{
    let previous = DesktopRuntimePaths::default();
    let draft = DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: Some("openEMS.exe".into()) };
    let review = Checked
    {
        selection: draft.clone(),
        effective: draft,
        response: inspected(Some("OCCT 7.9.3"), Some("openEMS 0.37.0")),
    };
    assert!(review.acceptable(&previous, &review.response));
    assert!(!review.acceptable(&previous, &inspected(None, Some("openEMS 0.37.0"))));
    assert!(!review.acceptable(&previous, &inspected(Some("OCCT 7.9.3"), None)));
    assert!(!review.acceptable(&previous, &inspected(Some("OCCT 7.9.4"), Some("openEMS 0.37.0"))));
}

/// @brief 사용할 수 없어진 경로의 자동 검색 복원은 명시 파일의 연결 성공을 꾸며내지 않는다.
#[test]
fn restoring_automatic_lookup_never_marks_a_worker_ready()
{
    let saved = DesktopRuntimePaths { cad: Some("이전.exe".into()), openems: None };
    let automatic = Checked
    {
        selection: DesktopRuntimePaths::default(),
        effective: DesktopRuntimePaths::default(),
        response: inspected(None, None),
    };
    assert!(automatic.acceptable(&saved, &automatic.response));
    assert!(automatic.response.cad.is_err());
}

/// @brief 자동 검색 위치 변경과 새 파일의 응답 변경을 작업자별로 정확히 안내한다.
#[test]
fn save_review_names_the_workers_that_changed()
{
    let previous = DesktopRuntimePaths::default();
    let review = Checked
    {
        selection: DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: None },
        effective: DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: Some("기본.exe".into()) },
        response: inspected(Some("OCCT"), Some("openEMS")),
    };
    let changed = DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: Some("다른.exe".into()) };
    let failed = inspected(None, Some("openEMS"));
    assert_eq!(review.changed_workers(&previous, &review.effective, &failed), Some("CAD"));
    assert_eq!(review.changed_workers(&previous, &changed, &review.response), Some("openEMS"));
    assert_eq!(review.changed_workers(&previous, &changed, &failed), Some("CAD와 openEMS"));
    assert_eq!(review.changed_workers(&previous, &review.effective, &review.response), None);
}

/// @brief 다른 창이 해석 작업자만 바꿔도 그 파일을 기준으로 CAD를 저장할 수 없다.
#[test]
fn external_configuration_is_not_a_baseline_for_partial_edits()
{
    let active = DesktopRuntimePaths::default();
    let edited = DesktopRuntimePaths { cad: None, openems: Some("계산.exe".into()) };
    let blocked = super::editable_selection(&active, Ok(edited.clone()));
    assert!(blocked.err().unwrap().contains("다시 시작"));
    assert!(super::editable_selection(&edited, Ok(active)).is_err());
    assert!(super::editable_selection(&edited, Ok(edited.clone())).is_ok());
}

/// @brief 읽기에 실패한 설정의 원인을 유지하고 자동 검색 기본값으로 덮어쓰지 않는다.
#[test]
fn unreadable_settings_remain_read_only()
{
    let selection = DesktopRuntimePaths::default();
    let blocked = super::editable_selection(&selection, Err("읽기 거절".to_owned()));
    assert_eq!(blocked.err().as_deref(), Some("읽기 거절"));
}

/// @brief 후보 재검사와 취소 뒤에도 다른 창의 선택을 덮지 않으며 초안 유무에 따라 복구 안내를 바꾼다.
#[test]
fn conflicting_selection_remains_blocked_across_recheck_and_cancel()
{
    let mut notice = Notice::saved(Ok(false)).unwrap_err();
    for pending in [true, true, false]
    {
        notice.clear_transient();
        assert!(!notice.allows_edit());
        let (message, failed) = notice.message(pending).unwrap();
        assert!(failed);
        assert!(message.contains("다른 창"));
        assert!(message.contains("다시 시작"));
        assert_eq!(message.contains("적어 둔 뒤"), pending);
        assert_eq!(message.contains("취소했습니다"), !pending);
    }
}

/// @brief 일시적인 잠금과 응답 실패는 다음 후보 검사 때 해제한다.
#[test]
fn retryable_failures_do_not_require_a_restart()
{
    let busy = tracewave_core::Error::Conflict("다른 창에서 저장 중입니다. 다시 시도하십시오.");
    for mut notice in [Notice::saved(Err(busy)).unwrap_err(), Notice::Failed("응답 실패".to_owned())]
    {
        assert!(notice.message(true).unwrap().1);
        assert!(notice.allows_edit());
        notice.clear_transient();
        assert_eq!(notice, Notice::Idle);
        assert!(notice.message(true).is_none());
    }
    assert!(Notice::saved(Ok(true)).is_ok());
}

/// @brief 경로 편집기의 현재 안내가 달라져도 이미 거절된 시점의 진단에는 초안 조작을 요구하지 않는다.
#[test]
fn historical_rejection_does_not_depend_on_the_current_draft()
{
    let conflict = Notice::saved(Ok(false)).unwrap_err();
    let reason = conflict.rejection_reason();
    assert!(reason.contains("다른 창"));
    assert!(reason.contains("다시 시작"));
    assert!(!reason.contains("적어 둔 뒤"));
    assert!(!reason.contains("취소했습니다"));
    let busy = tracewave_core::Error::Conflict("사용자 설정을 저장 중입니다. 잠시 후 다시 시도하십시오.");
    let mut temporary = Notice::saved(Err(busy)).unwrap_err();
    let stored = temporary.rejection_reason();
    temporary.clear_transient();
    assert_eq!(stored, "사용자 설정을 저장 중입니다. 잠시 후 다시 시도하십시오.");
    assert_eq!(temporary, Notice::Idle);
}

/// @brief 파일 오류는 내부 분류 코드 대신 실제 실패 원인을 진단에 남긴다.
#[test]
fn failure_keeps_detail_separate_from_the_error_code()
{
    let notice = Notice::Failed("E_IO 설정 파일을 열 수 없습니다.".to_owned());
    assert_eq!(notice.rejection_reason(), "설정 파일을 열 수 없습니다.");
    assert_eq!(notice.message(true).unwrap().0, "E_IO 설정 파일을 열 수 없습니다.");
}
