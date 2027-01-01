//! @brief 보존한 판정, 표본 상태, 검토 입력과 실제 페이지 이동 규칙을 대조한다.

use super::{layout::revision_notice, review::current_review, samples::{Destination, destination},
    values::{criterion_cells, sample_cells}};
use serde_json::{Value, json};
use tracewave_core::Error;

/// @brief 한쪽 페이지를 왕복해도 다른 쪽의 명령은 유지되고, 평가 전환은 양쪽 모두 만료시킨다.
#[test]
fn assessment_and_page_changes_expire_their_own_requests()
{
    let mut controls = super::PageControls::new();
    let original = controls.original;
    let samples = controls.samples;
    controls.replace_original();
    controls.replace_original();
    assert_ne!(controls.original, original);
    assert_eq!(controls.samples, samples);
    let current = controls.original;
    controls.replace_samples();
    assert_ne!(controls.samples, samples);
    assert_eq!(controls.original, current);
    let reopened = super::PageControls::new();
    assert_ne!(reopened.original, controls.original);
    assert_ne!(reopened.samples, controls.samples);
}

/// @brief 한 목표의 버전과 자료를 만든 프로젝트 버전은 서로 비교하지 않는다.
#[test]
fn historical_target_and_input_revisions_are_independent()
{
    let source = json!({"source_revision":{"id":"data"}});
    let mut summary = json!({"assessment":{"target_revision_id":"goal","evidence":{"project_revision":"data"}},
        "current_target_revision":"goal"});
    assert!(!revision_notice(&summary, &source).1);
    summary["current_target_revision"] = json!("later");
    let (message, warning) = revision_notice(&summary, &source);
    assert!(warning && message.contains("현재 목표가 달라져") && message.contains("입력 개정이 같습니다"));
    summary["assessment"]["evidence"]["project_revision"] = json!("prior");
    assert!(revision_notice(&summary, &source).0.contains("입력 개정이 다릅니다"));
    summary["current_target_revision"] = Value::Null;
    assert!(revision_notice(&summary, &source).0.contains("대조할 수 없습니다"));
}

/// @brief 합격 표본과 미기록 주파수를 구별하며 미기록 값을 수치 0으로 채우지 않는다.
#[test]
fn negative_infinity_and_unrecorded_frequency_have_distinct_cells()
{
    let unit = json!("dB");
    let point = json!({"frequency_hz":1e9,"value_state":"negative_infinity","status":"pass"});
    let zero = sample_cells(&point, 1e9, "GHz", &unit);
    assert_eq!(zero[1], "−∞ dB");
    assert_eq!(zero[2], "통과");
    let point = json!({"frequency_hz":1.125e9,"status":"not_evaluated","reason":"미기록"});
    let absent = sample_cells(&point, 1e9, "GHz", &unit);
    assert_eq!(absent, ["1.12500000 GHz", "미정", "미평가", "미기록"]);
}

/// @brief 실제 9점 사례의 반사 한계와 미지정 효율 한계를 구분한다.
#[test]
fn missing_limit_does_not_imply_an_operator()
{
    let reflection = json!({"metric":"s11_db","operator":"le","limit":{"value":-10.0,"unit":"dB"},
        "status":"fail","coverage":{"available":5,"required":9}});
    let cells = criterion_cells(&reflection);
    assert_eq!(&cells[..4], ["반사 S11", "≤ -10 dB", "가용 5 · 필요 9", "실패"]);
    let missing = json!({"metric":"total_efficiency","operator":"ge","limit":{"status":"missing","unit":"1"},
        "status":"not_evaluated","coverage":{"available":0,"required":1001}});
    let cells = criterion_cells(&missing);
    assert_eq!(&cells[..4], ["총 효율", "미정", "가용 0 · 필요 1001", "미평가"]);
    assert!(cells[4].starts_with("판정 기준 없음"));
}

/// @brief 9점 전체 보기와 1,001점 목록에서 사라진 컨트롤로 이동하지 않는다.
#[test]
fn page_focus_tracks_visible_commands()
{
    assert_eq!(destination(&json!({"offset":0,"total":9,"next_offset":null}), true), Destination::Range);
    let first = json!({"offset":0,"next_offset":201});
    let middle = json!({"offset":201,"next_offset":402});
    let last = json!({"offset":804,"total":1001,"next_offset":null});
    assert_eq!(destination(&first, false), Destination::Next);
    assert_eq!(destination(&middle, true), Destination::Next);
    assert_eq!(destination(&middle, false), Destination::Previous);
    assert_eq!(destination(&last, true), Destination::Previous);
}

/// @brief 검토 후 이름이나 기준면을 수정하거나 한글 조합 중이면 과거 적용 버튼을 숨긴다.
#[test]
fn review_requires_the_same_committed_inputs()
{
    let prior = json!({"parameters":{"name":"첫 평가","context":{"reference_plane":"급전 단자"}}});
    assert!(current_review(&prior, Ok(prior.clone())));
    let mut changed = prior.clone();
    changed["parameters"]["name"] = json!("다른 이름");
    assert!(!current_review(&prior, Ok(changed)));
    let mut changed = prior.clone();
    changed["parameters"]["context"]["reference_plane"] = json!("기준면 변경");
    assert!(!current_review(&prior, Ok(changed)));
    assert!(!current_review(&prior, Err(Error::Conflict("한글 입력 조합 중"))));
}

/// @brief 표본과 원문을 함께 열었을 때에는 요청한 페이지를 마지막에 읽어 초점을 복구한다.
#[test]
fn recovery_preserves_both_pages_and_direction()
{
    use super::recovery::{Pending, Request};
    use uuid::Uuid;

    let page = json!({"offset":804});
    let original = json!({"offset":2048});
    let back = Request::Samples { offset: 603, forward: false };
    let request = Pending::new(Uuid::nil(), 1, back, &page, Some(&original));
    assert_eq!(request.pages().collect::<Vec<_>>(), [Request::Original { offset: 2048 }, back]);
    assert_eq!(request.description(), "2번 지표의 604번 표본부터");
    let next = Request::Original { offset: 4096 };
    let request = Pending::new(Uuid::nil(), 0, next, &page, Some(&original));
    assert_eq!(request.pages().collect::<Vec<_>>(), [Request::Samples { offset: 804, forward: true }, next]);
    assert_eq!(request.description(), "목표 원문의 4097번째 글자부터");
}

/// @brief 접어 둔 표나 원문을 열지 않고 0번 오프셋의 첫 페이지와 미리보기를 구분한다.
#[test]
fn recovery_distinguishes_preview_and_first_page()
{
    use super::recovery::{Pending, Request};
    use uuid::Uuid;

    let first = Request::Samples { offset: 0, forward: true };
    let original = Request::Original { offset: 0 };
    let pending = |request, page: &Value| Pending::new(Uuid::nil(), 0, request, page, None);
    assert_eq!(pending(first, &Value::Null).pages().collect::<Vec<_>>(), [first]);
    assert_eq!(pending(original, &Value::Null).pages().collect::<Vec<_>>(), [original]);
    let page = json!({"offset":0});
    assert_eq!(pending(original, &page).pages().collect::<Vec<_>>(), [first, original]);
    assert_eq!(pending(Request::Summary, &page).pages().count(), 0);
}

/// @brief 조회가 다시 실패해도 두 위치와 방향은 유지하고 이전 복구 요청만 만료시킨다.
#[test]
fn repeated_assessment_failure_renews_retry_without_losing_either_page()
{
    use super::recovery::{Pending, Request};
    use uuid::Uuid;

    let sample = Request::Samples { offset: 201, forward: false };
    let original = json!({"offset": 2048});
    let first = Pending::new(Uuid::new_v4(), 1, sample, &Value::Null, Some(&original));
    let second = first.repeated();
    assert_ne!(first.retry_id, second.retry_id);
    assert_eq!(second.description(), "2번 지표의 202번 표본부터");
    assert_eq!(second.pages().collect::<Vec<_>>(), [Request::Original { offset: 2048 }, sample]);
}
