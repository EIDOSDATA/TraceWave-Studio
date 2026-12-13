//! @brief 기술 도면의 화면 조작과 공개 출력 조건의 분리 및 보존 기록의 의미를 검사한다.

use super::drawing::{page_destination, reorder};
use super::records::drawing_status;
use super::same_snapshot;
use super::viewport::{Move, Viewport};
use super::workbench::widths;
use gpui::px;
use serde_json::json;

/// @brief 같은 이름과 개정이어도 다른 원본이거나 해시가 빠지면 검토를 유지하지 않는다.
#[test]
fn review_survives_only_the_same_snapshot_revision_and_digest()
{
    let original = json!({"snapshot_id":"a","revision_id":"b","content_hash":"hash","name":"보드"});
    let mut next = original.clone();
    next["name"] = json!("보드 이름 변경");
    assert!(same_snapshot(&original, &next));
    for key in ["snapshot_id", "revision_id", "content_hash"]
    {
        let mut next = original.clone();
        next[key] = json!("다름");
        assert!(!same_snapshot(&original, &next));
    }
    assert!(!same_snapshot(&json!({}), &json!({})));
}

/// @brief 같은 도면을 확대하고 이동해도 가로와 세로의 배율 및 원래 종이 크기를 지킨다.
#[test]
fn zoom_and_pan_stay_inside_the_actual_paper()
{
    let mut view = Viewport::default();
    let screen = [297., 420.];
    assert_eq!(view.transform(screen, screen), Some((1., [0., 0.])));
    view.apply(Move::In);
    assert!(view.label().contains("125%"));
    for _ in 0..24
    {
        view.apply(Move::In);
        view.apply(Move::Right);
        view.apply(Move::Up);
    }
    let (scale, origin) = view.transform(screen, screen).unwrap();
    assert_eq!(scale, 8.);
    assert_eq!(origin, [-2079., 0.]);
    view.apply(Move::Fit);
    assert_eq!(view, Viewport::default());
    assert_eq!(view.transform(screen, [0., 420.]), None);
    assert_eq!(view.transform([f64::NAN, 300.], screen), None);
}

/// @brief 확대하지 않은 시야 이동과 축소 하한에서는 빈 영역을 만들지 않는다.
#[test]
fn fit_preserves_the_center_in_a_wider_window()
{
    let mut view = Viewport::default();
    view.apply(Move::Out);
    view.apply(Move::Left);
    view.apply(Move::Down);
    assert_eq!(view.transform([600., 300.], [200., 300.]), Some((1., [200., 0.])));
    assert!(Move::key("enter").is_none());
    assert!(Move::key("home").is_some());
}

/// @brief 뷰 순서 변경은 상세 경계와 층 식별자, 치수 설정을 수정하지 않는다.
#[test]
fn moving_a_view_preserves_its_source_and_rejects_old_actions()
{
    let layer = json!({"kind":"layer","layer_id":"원본"});
    let detail = json!({"kind":"detail","layer_id":"원본","label":"구리 상세","bounds_mm":[1,2,3,4]});
    let mut views = vec![layer.clone(), detail.clone()];
    assert_eq!(reorder(&mut views, 0, true, &layer).unwrap(), 1);
    assert_eq!(views, [detail.clone(), layer.clone()]);
    assert!(reorder(&mut views, 0, true, &layer).is_err());
    assert!(reorder(&mut views, 1, true, &layer).is_err());
    assert_eq!(reorder(&mut views, 1, false, &layer).unwrap(), 0);
    assert_eq!(views, [layer, detail]);
}

/// @brief 첫 쪽과 끝 쪽에 도달하면 사라지지 않는 이동 단추를 선택한다.
#[test]
fn keyboard_focus_reverses_at_page_boundaries()
{
    assert_eq!(page_destination(0, 3, true), Some((1, true)));
    assert_eq!(page_destination(1, 3, true), Some((2, false)));
    assert_eq!(page_destination(2, 3, false), Some((1, false)));
    assert_eq!(page_destination(1, 3, false), Some((0, true)));
    assert_eq!(page_destination(1, 2, true), None);
    assert_eq!(page_destination(0, 0, false), None);
}

/// @brief 저장한 형식 검사를 외부 응용 프로그램의 수신 확인으로 확대하지 않는다.
#[test]
fn native_checks_are_separate_from_recipient_verification()
{
    let report = json!({"status":"passed_profile","recipient_application_verified":false});
    let expected = ("저장된 형식 검수 통과", "외부 수신 응용 프로그램 미검증");
    assert_eq!(drawing_status(&json!({"report":report})), expected);
    assert_eq!(drawing_status(&json!({"verification":report})), expected);
    assert_ne!(drawing_status(&json!({})), expected);
}

/// @brief 좁은 화면에서 양쪽 패널로 인해 중앙 도면이 사라지지 않도록 한다.
#[test]
fn drawing_panels_stack_before_the_preview_runs_out_of_space()
{
    assert!(widths(px(919.)).is_none());
    assert_eq!(widths(px(920.)), Some((px(196.), px(216.))));
    assert_eq!(widths(px(1180.)), Some((px(248.), px(260.))));
}
