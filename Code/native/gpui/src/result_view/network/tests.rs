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
