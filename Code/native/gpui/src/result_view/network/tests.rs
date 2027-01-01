//! @brief 실제 네트워크 화면의 채널 구별과 마커 이동, 조회 후 입력 변경을 검사한다.

use super::{markers::current_query, navigation::{channel_name, marker_index, next_mode}};

/// @brief 마지막 페이지의 표본 수를 경계로 쓰고 표본이 없으면 이동하지 않는다.
#[test]
fn comparison_marker_stays_on_the_active_page()
{
    assert_eq!(marker_index(0, 64, "end"), Some(63));
    assert_eq!(marker_index(0, 37, "end"), Some(36));
    assert_eq!(marker_index(36, 37, "right"), Some(36));
    assert_eq!(marker_index(36, 37, "left"), Some(35));
    assert_eq!(marker_index(35, 37, "home"), Some(0));
    assert_eq!(marker_index(0, 37, "left"), Some(0));
    assert_eq!(marker_index(0, 37, "right"), Some(1));
    assert_eq!(marker_index(0, 1, "right"), Some(0));
    assert_eq!(marker_index(0, 0, "right"), None);
    assert_eq!(marker_index(0, 64, "tab"), None);
}

/// @brief S12와 S21, 1←11과 11←1을 구분하고 S에서만 dB를 순환한다.
#[test]
fn displayed_channel_and_mode_keep_port_order_and_units()
{
    assert_eq!(channel_name("S", [0, 1]), "S12");
    assert_eq!(channel_name("S", [1, 0]), "S21");
    assert_eq!(channel_name("S", [0, 10]), "S(1, 11)");
    assert_eq!(channel_name("S", [10, 0]), "S(11, 1)");
    assert_eq!(next_mode(3, true), 0);
    assert_eq!(next_mode(3, false), 1);
    assert_eq!(next_mode(0, false), 2);
}

/// @brief 조회 직후 수정하거나 조합 중인 입력은 과거 표본을 고정할 수 없다.
#[test]
fn exact_marker_requires_the_last_committed_query()
{
    let query = Some("2800000000");
    assert!(current_query(query, Some(" 2800000000 ")));
    assert!(!current_query(query, Some("3500000000")));
    assert!(!current_query(query, Some("")));
    assert!(!current_query(query, None));
    assert!(!current_query(None, None));
    assert!(!current_query(None, Some("2800000000")));
}

/// @brief 같은 주파수라도 다른 실행이나 채널의 표본을 선택하지 않는다.
#[test]
fn pinned_page_must_match_requested_sample()
{
    use super::selection::corresponds;
    use serde_json::json;

    let detail = json!({"source":{"artifact_id":"A"},"pin":{"dataset_sha256":"123"}});
    let mut response = detail.clone();
    response["page"] = json!({
        "channel":{"row":0,"column":1}, "offset":64, "total":65,
        "samples":[{"index":64,"frequency_hz":3280000000.0}]
    });
    assert!(corresponds(&response, &detail, [0, 1], 64));
    assert!(!corresponds(&response, &detail, [1, 0], 64));
    assert!(!corresponds(&response, &detail, [0, 1], 0));
    assert!(!corresponds(&response, &detail, [0, 1], 65));
    for key in ["source", "pin"]
    {
        let mut changed = detail.clone();
        changed[key] = json!({"other":true});
        assert!(!corresponds(&response, &changed, [0, 1], 64));
    }
    response["page"]["samples"][0]["index"] = json!(63);
    assert!(!corresponds(&response, &detail, [0, 1], 64));
}

/// @brief 조회가 바뀌거나 입력을 다시 편집하면 이전 추가 요청을 폐기한다.
#[test]
fn pin_command_belongs_to_one_lookup()
{
    use super::markers::can_pin;
    let first = uuid::Uuid::new_v4();
    let second = uuid::Uuid::new_v4();
    assert!(!can_pin(first, second, Some("3280000000"), "3280000000"));
    assert!(!can_pin(second, second, Some("3280000000"), "3260000000"));
    assert!(can_pin(second, second, Some("3280000000"), "3280000000"));
}

/// @brief 도크를 제외한 작업 영역이 작아지면 눈금과 키보드 안내를 위한 높이를 남긴다.
#[test]
fn chart_reserves_space_for_labels()
{
    use super::{chart_height, px, vertical_ticks};
    assert_eq!(chart_height(px(800.)), px(248.));
    assert_eq!(chart_height(px(320.)), px(156.));
    assert_eq!(chart_height(px(259.)), px(96.));
    assert_eq!(chart_height(px(20.)), px(96.));
    let range = [-20., 0.];
    assert_eq!(vertical_ticks(range, px(96.)), [-20., -10., 0.]);
    assert_eq!(vertical_ticks(range, px(248.)).len(), 5);
    assert_eq!(vertical_ticks([0., 0.], px(96.)), [0.]);
}

/// @brief 두 곡선의 공통 표본과 미기록 안내를 읽을 때 축 눈금과 원래 높이 한도를 유지한다.
#[test]
fn comparison_charts_leave_room_for_both_readings()
{
    use super::{comparison_height, px, vertical_ticks};
    let small = comparison_height(px(259.));
    assert_eq!(small, px(96.));
    assert_eq!(vertical_ticks([-18., -8.], small), [-18., -13., -8.]);
    assert_eq!(comparison_height(px(320.)), px(156.));
    assert_eq!(comparison_height(px(800.)), px(205.));
}

/// @brief 측정 비교의 첫 쪽과 단일 주파수에서도 표본 출처와 복소 차이를 위한 높이를 남긴다.
#[test]
fn measured_comparison_leaves_room_for_both_source_indices_and_delta()
{
    use super::{comparison_height, measured_height, px, vertical_ticks};

    assert_eq!(measured_height(px(282.)), px(96.));
    assert!(measured_height(px(330.)) < comparison_height(px(330.)));
    assert_eq!(measured_height(px(800.)), px(205.));
    assert_eq!(vertical_ticks([-17.6838, -3.0749], measured_height(px(282.))).len(), 3);
}

/// @brief 음수의 마지막 소수 자릿수까지 눈금 열 안에 남기며 앱의 본문 배율을 함께 적용한다.
#[test]
fn comparison_axis_fits_negative_and_long_ticks()
{
    use super::axis_rems;

    let width = axis_rems(&[-17.6838, -10.3793, -3.0749]);
    assert_eq!(width * 16., 68.);
    assert_eq!(width * 20., 85.);
    assert!(axis_rems(&[-1234.5678]) > width);
}
