//! @brief 문헌 PDF 선택 요청의 수명과 표시 범위를 검사한다.

use super::{Picker, feedback::Feedback};
use tracewave_core::Error;

/// @brief 검색어가 한 번이라도 달라지면 같은 카드로 돌아와도 이전 응답을 폐기한다.
#[test]
fn previous_dialog_cannot_complete_a_new_request()
{
    let mut picker = Picker::new();
    picker.search_changed("g001");
    let old = picker.ticket;
    assert!(picker.start(old));
    assert!(!picker.start(old));
    picker.search_changed("g009");
    picker.search_changed("g001");
    assert!(!picker.start(old));
    let next = picker.ticket;
    assert!(picker.start(next));
    assert!(!picker.finish(old));
    assert!(picker.finish(next));
    assert!(!picker.finish(next));
    assert!(!picker.start(next));
}

/// @brief 출처를 닫고 다시 열면 이전 단추와 안내는 사라지되 단순한 초점 이동은 허용한다.
#[test]
fn detail_exit_expires_pending_and_completed_actions()
{
    let mut picker = Picker::new();
    let old = picker.ticket;
    assert!(picker.start(old));
    picker.reset();
    assert!(!picker.finish(old));
    assert!(!picker.start(old));
    let current = picker.ticket;
    assert!(picker.start(current));
    picker.search_changed("");
    assert!(picker.finish(current));
    picker.feedback = Some(Feedback::cancelled("G009"));
    picker.search_changed("");
    assert!(picker.feedback.is_some());
    let retry = picker.ticket;
    assert!(picker.start(retry));
    assert!(picker.feedback.is_none());
    assert!(picker.finish(retry));
    picker.feedback = Some(Feedback::requested("G009"));
    picker.search_changed("g008");
    assert!(picker.feedback.is_none());
}

/// @brief 잘못된 문헌과 형식·크기·개정 문제를 구분하며 진단 원문을 보존한다.
#[test]
fn pdf_feedback_keeps_the_diagnostic_and_identifies_the_expected_source()
{
    for (error, hint) in [
        (Error::Integrity("해시 불일치"), "원문과 다릅니다"),
        (Error::Schema("확장자"), "PDF 형식"),
        (Error::Resource("한도"), "32 MiB"),
    ]
    {
        let detail = error.to_string();
        let result = Feedback::wrong_file("G009", "SILABS_AN1088", error);
        assert!(result.text.contains(hint));
        assert!(result.text.contains("G009") && result.text.contains("SILABS_AN1088"));
        assert!(!result.text.contains("E_") && result.text.contains("다시 선택"));
        assert_eq!(result.diagnostic, Some(detail));
    }
    assert!(Feedback::wrong_file("G001", "NORDIC_NWP008", Error::Conflict("개정")).text.contains("다시 여세요"));
    assert!(Feedback::requested("G001").text.contains("열기를 요청"));
}
