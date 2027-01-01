//! @brief 연구 계획 확인 뒤 현재 입력에 따라 오류가 이동하거나 해제되는 조건을 검증한다.

use super::{Error, Feedback, StudyValues, Target, levels};
use serde_json::json;

mod recording;

/// @brief 중복된 둘째 값과 숫자가 아닌 셋째 값에 서로 다른 교정 방법을 표시한다.
#[test]
fn level_feedback_follows_current_failure()
{
    let feedback = Feedback::Input;
    let duplicate = levels::level("1.2", 1, Some(&json!(1.2))).unwrap_err();
    let second = feedback.current(Some(&Err(duplicate)), false, [""; 3]).unwrap();
    assert_eq!(second.target, Target::Level(1));
    assert!(second.text.contains("수준 2") && second.text.contains("수준 1보다 작게"));
    let invalid = levels::level("잘못된 수치", 2, Some(&json!(1.0))).unwrap_err();
    let third = feedback.current(Some(&Err(invalid)), false, [""; 3]).unwrap();
    assert_eq!(third.target, Target::Level(2));
    assert!(third.text.contains("수준 3") && third.text.contains("숫자"));
    assert!(feedback.current(None, false, [""; 3]).is_none());
}

/// @brief 첫 수준에는 앞 단계와 비교하는 안내를 붙이지 않고 다른 필드 오류도 지우지 않는다.
#[test]
fn range_and_other_fields_keep_their_own_guidance()
{
    let feedback = Feedback::Input;
    let range = levels::level("0.049", 0, None).unwrap_err();
    let first = feedback.current(Some(&Err(range)), false, [""; 3]).unwrap();
    assert_eq!(first.target, Target::Level(0));
    assert!(first.text.contains("0.05~5 mm") && !first.text.contains("수준 0"));
    let other = Error::FieldContext
    {
        path: "case_timeout_seconds",
        cause: Box::new(Error::Unit("후보별 시간 한도")),
    };
    let issue = feedback.current(Some(&Err(other)), false, [""; 3]).unwrap();
    assert_eq!(issue.target, Target::Timeout);
    assert!(issue.text.contains("0초보다 크고") && issue.text.contains("초 이하"));
    assert!(!issue.text.contains("case_timeout_seconds") && !issue.text.contains("E_UNIT"));
    assert!(issue.text.contains("후보별 시간 한도"));
}

/// @brief 거절된 격자와 원래 계획을 구별하고 같은 입력으로 돌아오면 해당 사유를 다시 표시한다.
#[test]
fn rejection_belongs_to_the_checked_input()
{
    let draft = |coarse: f64| StudyValues
    {
        specification: json!({"grid_levels_mm":[coarse, 1.0, 0.8]}),
        timeout: 95.0,
    };
    let issue = Feedback::rejection(&Error::Geometry("공기 여백"), draft(3.7));
    assert!(issue.current(Some(&Ok(draft(3.7))), false, [""; 3]).is_some());
    assert!(issue.current(Some(&Ok(draft(1.2))), false, [""; 3]).is_none());
    assert!(issue.current(Some(&Ok(draft(3.7))), false, [""; 3]).is_some());
}

/// @brief 조합 중에는 숫자 진단을 보류하고 작업이나 저장 오류는 유지한다.
#[test]
fn composition_does_not_hide_an_operation_failure()
{
    let invalid = levels::level("입력", 0, None).unwrap_err();
    assert!(Feedback::Input.current(Some(&Err(invalid)), true, [""; 3]).is_none());
    let issue = Feedback::operation(&Error::Conflict("연구 등록 실패"));
    for composing in [true, false]
    {
        assert!(issue.current(None, composing, [""; 3]).unwrap().text.contains("연구 등록 실패"));
    }
}
