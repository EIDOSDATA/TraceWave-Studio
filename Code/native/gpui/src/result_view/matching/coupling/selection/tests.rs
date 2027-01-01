//! @brief 원문 페이지의 양끝, 일치하지 않는 기준면과 미정 상태를 판정한다.

use super::{Source, checks::plane_status, navigation::move_to};
use serde_json::{Value, json};

/// @brief 같은 초안으로 돌아와도 이전 계산·적용·취소 요청은 다시 실행되지 않는다.
#[test]
fn coupling_actions_require_the_current_command_page_and_input()
{
    use super::super::{DraftRequest, Page, View};
    use uuid::Uuid;

    let mut view = View::default();
    view.renew_input();
    let command = Uuid::new_v4();
    let before = DraftRequest { generation: view.input_request(), command };
    assert!(before.active(Page::Result, view.input_request(), Some(command)));
    assert!(!before.active(Page::Load, view.input_request(), Some(command)));
    assert!(!before.active(Page::Result, view.input_request(), None));
    assert!(!before.active(Page::Result, view.input_request(), Some(Uuid::new_v4())));
    view.renew_input();
    assert!(!before.active(Page::Result, view.input_request(), Some(command)));
    let calculated = DraftRequest { generation: view.input_request(), command };
    view.clear_load();
    assert!(!calculated.active(Page::Result, view.input_request(), Some(command)));
    let retry = DraftRequest { generation: view.input_request(), command };
    assert!(retry.active(Page::Result, view.input_request(), Some(command)));
}

/// @brief 마지막 한 점을 빠뜨리거나 없는 다음 페이지를 만들지 않는다.
#[test]
fn input_page_boundaries_use_the_pinned_count()
{
    let first = json!({"offset":0, "total":1001, "next_offset":8});
    assert_eq!(move_to(&first, "left"), None);
    assert_eq!(move_to(&first, "right"), Some(8));
    assert_eq!(move_to(&first, "end"), Some(1000));
    let last = json!({"offset":1000, "total":1001, "next_offset":null});
    assert_eq!(move_to(&last, "right"), None);
    assert_eq!(move_to(&last, "left"), Some(992));
    assert_eq!(move_to(&last, "home"), Some(0));
    assert_eq!(move_to(&json!({"offset":0,"total":8,"next_offset":8}), "right"), None);
    assert_eq!(move_to(&json!({"offset":0,"total":17,"next_offset":16}), "right"), None);
}

/// @brief 미지의 면·다포트·문자열이 다른 면을 일치로 오인하지 않는다.
#[test]
fn input_requires_one_declared_reference_plane()
{
    let mut source = Source
    {
        details: json!({"descriptor":{"port_ids":["p1"],"reference_planes":["면 A"]}}),
        entry: Value::Null,
        page: Value::Null,
    };
    let circuit = json!({"definition":{"load_reference_plane":"면 A"}});
    assert_eq!(plane_status(None, &source), "미정");
    assert_eq!(plane_status(Some(&circuit), &source), "일치");
    source.details["descriptor"]["reference_planes"][0] = json!("면 B");
    assert_eq!(plane_status(Some(&circuit), &source), "불일치");
    source.details["descriptor"]["reference_planes"][0] = Value::Null;
    assert_eq!(plane_status(Some(&circuit), &source), "미정");
    source.details["descriptor"]["port_ids"] = json!(["p1","p2"]);
    assert_eq!(plane_status(Some(&circuit), &source), "1포트 필요");
}

/// @brief 입력 검증이 풀리면 같은 부하의 결과만 내리고 다른 자료에서 읽은 결과는 유지한다.
#[test]
fn input_rejection_only_invalidates_dependent_results()
{
    use super::super::{Stored, View};

    let source = |id: &str| Source
    {
        details: json!({"source":{"dataset_id":id,"revision_id":"saved"}}),
        page: Value::Null,
        entry: Value::Null,
    };
    for (id, keep) in [("load", false), ("other", true)]
    {
        let mut view = View
        {
            load: Some(source(id)),
            input_report: json!({"raw_verified":true}),
            stored: Some(Stored
            {
                result: source("result"),
                load: source("load"),
                diagnostics: json!({"count":1001}),
                basis: json!({"load_reference_plane":"기준면"}),
            }),
            ..View::default()
        };
        let generation = view.input_generation;
        view.reject_current_input();
        assert_ne!(generation, view.input_generation);
        assert!(view.load.is_none());
        assert!(view.input_report.is_null());
        assert_eq!(view.stored.is_some(), keep);
    }
}
