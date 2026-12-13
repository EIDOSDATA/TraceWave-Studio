//! @brief PCB 원본과 표시 층, 재검수와 실제 수신기의 판단을 구분하는 회귀 시험이다.

use super::{Tab, cam, copy, evidence, format_for, layers, selection};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 바닥과 위쪽 도체 사이에 사용 미정인 층을 두고 원본 순서를 확인한다.
fn review(layer: Uuid) -> Value
{
    let bottom = Uuid::from_u128(1);
    let top = Uuid::from_u128(3);
    json!({
        "project_id":"project", "format":"gerber_job", "profile":"rfad.exchange.cam/0.1",
        "snapshot":{"snapshot_id":"source","revision_id":"revision","content_hash":"content"},
        "review_hash":"review", "can_build":true, "options":{"layer_ids":[bottom,top]},
        "pages":[{"primitives":[]}], "omissions":[{"reason":"sidecar_only_rf_port"}],
        "desktop_cam":{"drills":[{"tool_diameter_mm":null,"finished_diameter_mm":1.0}]},
        "pcb_preview":{"view_layer_id":layer, "coordinate_policy":"world_mm_top_view_no_mirror", "scale":1,
            "layers":[
                {"id":bottom,"selected":true,"target_label":"layer-01.gbr","state":"explicit_conductor"},
                {"id":Uuid::from_u128(2),"selected":false,"target_label":null,"state":"unknown"},
                {"id":top,"selected":true,"target_label":"layer-02.gbr","state":"explicit_conductor"}
            ]}
    })
}

/// @brief 다른 봉인본이나 다른 파일 순서·가공 값으로 기존 표시 층을 교체하지 않는다.
#[test]
fn changing_only_the_display_layer_preserves_the_reviewed_source_and_file_order()
{
    let top = Uuid::from_u128(3);
    let bottom = Uuid::from_u128(1);
    let before = review(top);
    let after = review(bottom);
    assert!(layers::same_review(&before, &after, bottom));
    assert!(!layers::same_review(&before, &after, top));
    for field in ["snapshot_id", "revision_id", "content_hash"]
    {
        let mut other = after.clone();
        other["snapshot"][field] = json!("different");
        assert!(!layers::same_review(&before, &other, bottom));
    }
    let mut other = after.clone();
    other["options"]["layer_ids"] = json!([top, bottom]);
    assert!(!layers::same_review(&before, &other, bottom));
    let mut other = after.clone();
    other["desktop_cam"]["drills"][0]["tool_diameter_mm"] = json!(0.);
    assert!(!layers::same_review(&before, &other, bottom));
    let mut other = after.clone();
    other["review_hash"] = Value::Null;
    assert!(!layers::same_review(&other, &other, bottom));
    let mut other = after.clone();
    other["pages"] = json!([]);
    assert!(!layers::same_review(&before, &other, bottom));
}

/// @brief 미정 층은 목록에 남기되 그림의 키보드 선택에서는 건너뛴다.
#[test]
fn keyboard_navigation_stays_on_the_available_original_layers()
{
    let bottom = Uuid::from_u128(1);
    let top = Uuid::from_u128(3);
    let board = review(top);
    assert_eq!(layers::destination(&board, "left"), Some((0, bottom)));
    assert_eq!(layers::destination(&board, "home"), Some((0, bottom)));
    assert_eq!(layers::destination(&board, "right"), None);
    assert_eq!(layers::destination(&review(bottom), "right"), Some((2, top)));
    assert_eq!(layers::destination(&review(bottom), "end"), Some((2, top)));
    assert_eq!(layers::destination(&board, "enter"), None);
    assert!(!layers::available(&board, Uuid::from_u128(2)));
    assert_eq!(layers::layer_status(&board["pcb_preview"]["layers"][1]), "사용 미정");
    assert_eq!(layers::layer_status(&json!({"state":"not_used"})), "사용 안 함");
    assert_eq!(layers::layer_status(&Value::Null), "대응 미확정");
}

/// @brief 단독 풋프린트와 보드는 다른 형식이며 세 제조 탭에서는 같은 전층 묶음을 쓴다.
#[test]
fn the_three_cam_tabs_share_one_package_independent_of_kicad_selection()
{
    assert_eq!(format_for(Tab::KiCad, false), "kicad_pcb");
    assert_eq!(format_for(Tab::KiCad, true), "kicad_mod");
    for tab in [Tab::Gerber, Tab::Drill, Tab::Job]
    {
        for footprint in [true, false]
        {
            assert_eq!(format_for(tab, footprint), "gerber_job");
        }
    }
    let image = json!({"FileFunction":"Soldermask,Top","FilePolarity":"Negative"});
    assert_eq!(cam::cam_file_attributes(&image), ("Soldermask,Top", "음 극성"));
    assert_eq!(cam::cam_file_attributes(&json!({})), ("역할 미정", "극성 미정"));
}

/// @brief 승인 형식 판정, 외부 수신 확인 및 원래 발행의 복사 가능 조건을 각각 검사한다.
#[test]
fn only_a_verified_original_can_be_copied_and_receiver_evidence_is_independent()
{
    let job = Uuid::from_u128(4);
    let report = json!({"profile":"rfad.exchange.kicad-board/0.1","status":"passed_profile",
        "recipient_application_verified":false,"manufacturing_verified":false,"physics_verified":false});
    let mut item = json!({"state":"completed","job_id":job,"operation_method":"export.build",
        "format":"kicad_pcb","profile":report["profile"],"verification":report,"report":report,"manifest_sha256":"saved"});
    assert_eq!(copy::copy_owner(&item), Some(job));
    assert_eq!(evidence::verdict(&item), ("파일 독립 읽기 통과", "수신 프로그램 검수 미확립"));
    item["operation_method"] = json!("export.verify");
    assert!(copy::copy_owner(&item).is_none());
    assert!(evidence::passed(&item));
    item["operation_method"] = json!("export.build");
    item["report"]["recipient_application_verified"] = json!(true);
    assert_eq!(evidence::verdict(&item).1, "수신 프로그램 검수 미확립");
    item["report"]["status"] = json!("failed");
    assert_eq!(evidence::verdict(&item).0, "파일 독립 읽기 실패");
    assert!(copy::copy_owner(&item).is_none());
    item["report"] = Value::Null;
    assert!(!evidence::passed(&item));
    assert!(copy::copy_owner(&item).is_none());
}

/// @brief 마지막 부품이나 층까지 이동하고 현재 페이지가 사라진 뒤에는 오래된 클릭을 거절한다.
#[test]
fn layer_and_footprint_pages_never_run_past_the_last_item()
{
    let page = selection::PAGE;
    assert_eq!(selection::page_start(0, page, true), None);
    assert_eq!(selection::page_start(0, page + 1, true), Some(page));
    assert_eq!(selection::page_start(page, page + 1, false), Some(0));
    assert_eq!(selection::page_start(page, page + 1, true), None);
    assert_eq!(selection::page_start(page, page - 1, false), None);
    assert_eq!(selection::page_start(0, page + 1, false), None);
}
