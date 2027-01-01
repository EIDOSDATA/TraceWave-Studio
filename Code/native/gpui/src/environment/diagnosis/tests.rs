//! @brief 진단의 시각·범위 선택, 후보 권한과 무관한 이전 기록 탐색 및 최대 보관 수를 검증한다.

use super::{DesktopRuntimeCheck, DesktopRuntimePaths, Outcome, View, navigation::movement};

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
    view.add(paths.clone(), check("이전", true), Outcome::Active);
    view.add(paths, check("후보", false), Outcome::Candidate);
    assert!(view.select(1));
    assert_eq!(view.worker, 1);
    let original = view.current().unwrap().clone();
    assert_eq!(original.outcome.scope().code(), "active");
    assert_eq!(original.check.checked_at, "이전");
    assert_eq!(original.check.openems.as_deref().unwrap_err(), "원래 실행 파일 오류");
    assert_eq!(view.latest().unwrap().check.checked_at, "후보");
    assert_eq!(view.latest().unwrap().outcome.scope().code(), "candidate");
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
        let outcome = if i == 8
        {
            Outcome::Saved
        }
        else
        {
            Outcome::Rejected(format!("저장 거절 {i}"))
        };
        view.add(DesktopRuntimePaths::default(), check(&i.to_string(), false), outcome);
    }
    assert_eq!(view.records.len(), 8);
    assert_eq!(view.current().unwrap().effect(), "재검사 후 경로 설정 미저장");
    assert_eq!(view.current().unwrap().outcome.scope().code(), "candidate_save_check");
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
    for outcome in [Outcome::Active, Outcome::Candidate, Outcome::Saved]
    {
        view.add(DesktopRuntimePaths::default(), check("같은 시각", false), outcome);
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

/// @brief 같은 응답과 검사 시각을 가진 기록을 왕복해도 거절된 저장에만 사유가 남는다.
#[test]
fn rejected_save_owns_its_reason_across_selection_and_retry()
{
    let mut view = View::default();
    for outcome in [Outcome::Candidate, Outcome::Rejected("다른 창에서 변경".to_owned()),
        Outcome::Candidate, Outcome::Saved]
    {
        view.add(DesktopRuntimePaths::default(), check("같은 시각", false), outcome);
    }
    for index in [0, 1, 2, 3, 2, 0]
    {
        assert!(view.select(index));
        let selected = view.current().unwrap();
        assert_eq!(selected.outcome.reason(), (index == 2).then_some("다른 창에서 변경"));
        assert_eq!(selected.title(true).contains("미저장"), index == 2);
        assert_eq!(selected.title(true).contains("저장 완료"), index == 0);
        assert!(selected.title(true).contains("응답 확인"));
        assert!(!selected.save_label().contains("다른 창"));
        assert_eq!(selected.outcome.scope().code() == "candidate_save_check", index == 0 || index == 2);
    }
}

/// @brief 창의 보관 한도를 넘은 거절 사유는 다음 검사나 다른 응답으로 넘어가지 않는다.
#[test]
fn rejection_expires_with_its_record()
{
    let mut view = View::default();
    view.add(DesktopRuntimePaths::default(), check("처음", false), Outcome::Rejected("잠금".to_owned()));
    for index in 0..super::RECENT
    {
        view.add(DesktopRuntimePaths::default(), check(&index.to_string(), false), Outcome::Active);
    }
    assert_eq!(view.records.len(), super::RECENT);
    assert!(view.records.iter().all(|record| record.outcome.reason().is_none()));
}

/// @brief 일시 잠금 안내는 문장 사이에서만 나누고 파일명이나 다른 오류는 보존한다.
#[test]
fn retry_guidance_wraps_at_the_sentence_boundary()
{
    use super::panel::rejection_lines;
    let message = "다른 창에서 사용자 설정을 저장 중입니다. 잠시 후 다시 시도하십시오.";
    assert_eq!(rejection_lines(message, true), "다른 창에서 사용자 설정을 저장 중입니다.\n잠시 후 다시 시도하십시오.");
    assert_eq!(rejection_lines(message, false), message);
    assert_eq!(rejection_lines("경로 오류 · test.01.exe", true), "경로 오류 · test.01.exe");
}

/// @brief 한 실행 파일이 실패해도 상대 작업자의 정상 응답과 기존 결과 조회에는 영향을 주지 않는다.
#[test]
fn executable_guidance_follows_the_selected_response()
{
    use super::panel::{PROGRAM_PROMPT, failure_impact};
    assert!(PROGRAM_PROMPT.contains("CAD와 openEMS 실행 파일의 연결 검사"));
    let result = check("첫 검사", true);
    assert!(failure_impact(&result.cad).is_none());
    let impact = failure_impact(&result.openems).unwrap();
    assert!(impact.contains("해당 프로그램의 실행 경로와 응답"));
    assert!(impact.contains("편집과 저장 결과 조회는 가능합니다."));
}

/// @brief 저장 재시도 후 거절 시점으로 돌아가면 그 기록의 시각과 사유가 두 정상 응답에 함께 붙는다.
#[test]
fn rejected_summary_keeps_the_attempt_time_across_retry()
{
    use super::panel::{failure_impact, save_rejection};
    let mut view = View::default();
    view.add(DesktopRuntimePaths::default(), check("잠금 시각", false), Outcome::Rejected("잠시 후 다시 시도".to_owned()));
    view.add(DesktopRuntimePaths::default(), check("성공 시각", false), Outcome::Saved);
    assert!(save_rejection(view.current().unwrap()).is_none());
    assert!(view.select(1));
    let rejected = view.current().unwrap();
    let (heading, reason) = save_rejection(rejected).unwrap();
    assert_eq!(heading, "재검사 후 경로 설정 미저장 · 잠금 시각");
    assert_eq!(reason, "잠시 후 다시 시도");
    assert!(failure_impact(&rejected.check.cad).is_none());
    assert!(failure_impact(&rejected.check.openems).is_none());
    assert!(view.select(0));
    assert!(save_rejection(view.current().unwrap()).is_none());
}
