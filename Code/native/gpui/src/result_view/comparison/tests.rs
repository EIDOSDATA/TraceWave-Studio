//! @brief 승인 비교에서 후보 식별자, 포트 대응, 공통 주파수와 페이지 초점 규칙을 검증한다.

use super::{candidate::matches_context, controls::{channel_name, page_target, port_order}, difference_text};
use super::paging::{Pages, Request, limit};
use super::summary::{condition_counts, counts, reference, same_display_differences};
use serde_json::{Value, json};

mod page_edges;

/// @brief 해시가 같은 다른 후보도 연구와 순번이 다르면 검토 대상으로 바꿀 수 없다.
#[test]
fn adoption_requires_the_original_study_candidate_and_both_digests()
{
    let slot = json!({"source":{"kind":"sweep","study_id":"aa62f046-fe98-430c-b841-9c16c089c5d4","index":2},
        "pin":{"identity_hash":"fixed","dataset_sha256":"network"}});
    let context = json!({"source":slot["source"],"study_id":slot["source"]["study_id"],"index":2,
        "source_pin":slot["pin"],"eligibility":{"can_select":true}});
    assert!(matches_context(&slot, &context));
    for path in ["/study_id", "/index", "/source/kind", "/source/study_id", "/source/index",
        "/source_pin/identity_hash", "/source_pin/dataset_sha256", "/eligibility/can_select"]
    {
        let mut other = context.clone();
        *other.pointer_mut(path).unwrap() = Value::Null;
        assert!(!matches_context(&slot, &other), "{path}");
    }
    let mut other = slot.clone();
    other["source"]["index"] = json!(0);
    assert!(!matches_context(&other, &context));
}

/// @brief 이름이나 식별자가 없는 이전 자료도 포트 순열에 중복이 생기지 않는다.
#[test]
fn port_mapping_never_assigns_one_right_port_twice()
{
    let ports = [json!("out"), json!("in")];
    let reverse = [json!("in"), json!("out")];
    let unnamed = [Value::Null, Value::Null];
    let duplicate = [json!("in"), json!("in")];
    assert_eq!(port_order(&ports, &reverse), [1, 0]);
    assert_eq!(port_order(&unnamed, &unnamed), [0, 1]);
    assert_eq!(port_order(&duplicate, &reverse), [0, 1]);
    assert_eq!(port_order(&ports, &duplicate), [0, 1]);
    assert!(port_order(&ports, &reverse[..1]).is_empty());
}

/// @brief S21의 기준면은 출력과 입력 순서에 맞춰 바뀌고 11번 포트와 1번 포트를 구별한다.
#[test]
fn channel_and_reference_planes_follow_the_port_order()
{
    let descriptor = json!({"port_names":["입구","출구"],"reference_planes":["x=5 mm","x=25 mm"]});
    assert_eq!(channel_name("S", [1, 0]), "S21");
    assert_eq!(channel_name("S", [10, 0]), "S(11, 1)");
    assert_eq!(channel_name("S", [0, 10]), "S(1, 11)");
    assert_eq!(reference(&descriptor, [1, 0]), "출력 2 · 출구 (x=25 mm)\n입력 1 · 입구 (x=5 mm)");
    assert_eq!(reference(&descriptor, [0, 1]), "출력 1 · 입구 (x=5 mm)\n입력 2 · 출구 (x=25 mm)");
}

/// @brief 주파수 공통 수와 기준면 불일치에 따른 복소 차이 수를 별도로 집계한다.
#[test]
fn common_frequency_does_not_imply_a_comparable_sample()
{
    let mut rows = vec![json!({"right_index":null,"status":"missing"}); 8];
    for index in [0, 3, 6]
    {
        rows[index] = json!({"right_index":index,"status":"comparable"});
    }
    assert_eq!(counts(&rows), [3, 3]);
    rows.fill(json!({"right_index":0,"status":"not_comparable"}));
    assert_eq!(counts(&rows), [8, 0]);
    assert_eq!(difference_text(&Value::Null), "미정");
    assert_eq!(difference_text(&json!([0.128523157,-0.0616932054])), "1.28523157e-1 -6.16932054e-2j");
}

/// @brief 31개 주파수와 60개 조건의 페이지 끝에서 사라진 버튼으로 초점을 보내지 않는다.
#[test]
fn page_boundaries_restore_a_visible_button()
{
    let first = json!({"offset":0,"next_offset":8});
    let middle = json!({"offset":8,"next_offset":16});
    let last = json!({"offset":24,"next_offset":null});
    assert_eq!(page_target(&first, 0), Some(1));
    assert_eq!(page_target(&middle, 0), Some(0));
    assert_eq!(page_target(&middle, 1), Some(1));
    assert_eq!(page_target(&last, 1), Some(0));
    assert_eq!(page_target(&json!({"offset":32,"next_offset":null}), 1), Some(0));
    assert_eq!(page_target(&json!({"offset":0,"next_offset":null}), 1), None);
    assert_eq!(page_target(&Value::Null, 0), None);
}

/// @brief 60행 중 마지막 28행에서 이전을 누르면 25번이 아니라 1번부터 다시 읽는다.
#[test]
fn page_steps_follow_the_query_and_not_the_remaining_count()
{
    let mut pages = Pages::new();
    assert_eq!(limit(true), 32);
    assert_eq!(limit(false), 8);
    for (conditions, start, next, expected) in [
        (true, 0, None, [None, None]),
        (true, 0, Some(32), [None, Some(32)]),
        (true, 32, None, [Some(0), None]),
        (true, 64, None, [Some(32), None]),
        (false, 8, Some(16), [Some(0), Some(16)]),
        (false, 24, None, [Some(16), None]),
    ]
    {
        let page = json!({"offset":start, "next_offset":next});
        pages.finish(conditions, Request { offset: start, direction: None }, Ok((page, Vec::new())));
        assert_eq!(pages.destinations(), expected);
    }
}

/// @brief 반복 실패에도 첫 쪽과 실패한 이동을 구별하고 성공한 재시도에서는 이전 명령을 만료시킨다.
#[test]
fn retry_keeps_the_failed_destination_until_a_successful_read()
{
    let mut pages = Pages::new();
    let first = json!({"offset":0, "next_offset":32, "total":60, "items":[{"label":"입력 개정"}]});
    pages.finish(true, Request::FIRST, Ok((first.clone(), Vec::new())));
    let next = Request { offset: 32, direction: Some(1) };
    for message in ["E_HASH", "E_IO"]
    {
        let previous = pages.generation;
        pages.finish(true, next, Err(message.to_owned()));
        assert_ne!(pages.generation, previous);
        assert_eq!(pages.page, first);
        assert_eq!(pages.failure, Some((next, message.to_owned())));
    }
    let last = json!({"offset":32, "next_offset":null, "total":60});
    let failed = pages.generation;
    pages.finish(true, next, Ok((last.clone(), Vec::new())));
    assert_ne!(pages.generation, failed);
    assert_eq!(pages.page, last);
    assert!(pages.failure.is_none());
    pages.finish(true, Request::FIRST, Err("E_HASH".to_owned()));
    assert_eq!(pages.page, last);
    assert_eq!(pages.failure.unwrap().0, Request::FIRST);
}

/// @brief 같은 채널의 조회 실패만 곡선을 유지하며 조건표로 바꾸면 이전 표본을 섞지 않는다.
#[test]
fn failure_never_relabels_another_mode_or_reuses_a_reset_selection()
{
    let mut pages = Pages::new();
    let point = tracewave_core::ComparisonPoint { frequency_hz: 1e9, magnitude: [Some(-17.0), None] };
    let first = json!({"offset":0, "next_offset":8, "points":[{"left_index":0}]});
    pages.finish(false, Request::FIRST, Ok((first.clone(), vec![point])));
    pages.finish(false, Request { offset: 8, direction: Some(1) }, Err("E_HASH".to_owned()));
    assert_eq!(pages.page, first);
    assert_eq!(pages.trace[0].magnitude, [Some(-17.0), None]);
    pages.finish(true, Request::FIRST, Err("E_HASH".to_owned()));
    assert!(pages.page.is_null() && pages.trace.is_empty());
    assert!(pages.failure.is_some());
    let failed = pages.generation;
    pages = Pages::new();
    assert_ne!(pages.generation, failed);
    assert!(pages.failure.is_none() && pages.page.is_null() && pages.trace.is_empty());
}

/// @brief 비교가 가능한 두 상태와 일부 조건 미기록, 알 수 없는 과거 상태를 나눈다.
#[test]
fn condition_summary_only_counts_explicit_differences()
{
    let rows = ["different", "equal", "one_unknown", "both_unknown", "unknown"]
        .map(|value| json!({"difference":value}));
    assert_eq!(condition_counts(&rows), [1, 1, 3]);
    assert_eq!(condition_counts(&[]), [0, 0, 0]);
}

/// @brief 임피던스 요약이 같아도 비교한 주파수별 원문이 다른 경우만 별도 안내한다.
#[test]
fn identical_impedance_summaries_can_have_different_sources()
{
    let mut row = json!({"difference":"different", "left_display":"50 ohm",
        "right_display":"50 ohm", "label":"기준 임피던스"});
    assert_eq!(same_display_differences(std::slice::from_ref(&row)), ["기준 임피던스"]);
    row["difference"] = json!("equal");
    assert!(same_display_differences(std::slice::from_ref(&row)).is_empty());
    row["difference"] = json!("different");
    row["right_display"] = json!("75 ohm");
    assert!(same_display_differences(&[row]).is_empty());
}
