//! @brief 페이지 경계와 마커 선택, 봉인 정보 및 구동점 단위별 표시를 검증한다.

use super::{SampleCursor, chart::chart_point, corresponds, marker::{complex, frequency, gamma, signed}, page_position};
use serde_json::{Value, json};

/// @brief 실제 페이지에서 표본을 검증한 뒤 단추 순환을 검사한다.
fn adjacent(sample: &Value, page: &Value, forward: bool) -> Option<usize>
{
    let (offset, marker) = page_position(usize::try_from(sample["index"].as_u64()?).ok()?);
    let page = json!({"offset":offset,"total":page["total"]});
    Some(SampleCursor::new(&page, sample, marker)?.adjacent(forward))
}

/// @brief 두 번째 페이지에서 좌우와 Home·End를 구별하고 Tab을 가로채지 않는다.
#[test]
fn smith_chart_moves_from_second_page()
{
    let page = json!({"offset":64,"total":101,"points":[{"index":64}]});
    let cursor = SampleCursor::new(&page, &page["points"][0], 0).unwrap();
    assert_eq!(cursor.key("left"), Some(63));
    assert_eq!(cursor.key("right"), Some(65));
    assert_eq!(cursor.key("home"), Some(64));
    assert_eq!(cursor.key("end"), Some(100));
    assert_eq!(cursor.key("tab"), None);
}

/// @brief 101개 표본에서 64번째와 65번째 및 마지막 기록을 양방향으로 이동한다.
#[test]
fn traverses_records_across_page_boundaries()
{
    let page = json!({"total":101});
    for (from, to) in [(0, 1), (62, 63), (63, 64), (64, 65), (99, 100), (100, 0)]
    {
        assert_eq!(adjacent(&json!({"index":from}), &page, true), Some(to));
        assert_eq!(adjacent(&json!({"index":to}), &page, false), Some(from));
    }
    assert_eq!(page_position(63), (0, 63));
    assert_eq!(page_position(64), (64, 0));
    assert_eq!(page_position(100), (64, 36));
}

/// @brief 끝 페이지에 한 점만 남은 경우와 비어 있거나 순번이 잘못된 자료를 구별한다.
#[test]
fn handles_single_last_record_and_empty_sources()
{
    let last = json!({"index":64});
    assert_eq!(adjacent(&last, &json!({"total":65}), false), Some(63));
    assert_eq!(adjacent(&last, &json!({"total":65}), true), Some(0));
    assert_eq!(adjacent(&last, &json!({"total":64}), false), None);
    assert_eq!(adjacent(&json!({"index":0}), &json!({"total":0}), true), None);
    assert_eq!(adjacent(&Value::Null, &json!({"total":101}), true), None);
}

/// @brief 같은 순번이라도 원본과 대각 채널 및 격자가 다르면 응답을 재사용하지 않는다.
#[test]
fn validates_the_original_port_grid_and_marker()
{
    let detail = json!({"pin":{"identity_hash":"first"},"source":{"kind":"solver","artifact_id":"run"}});
    let mut page = json!({"source":detail["source"],"pin":detail["pin"],"offset":64,"total":101,
        "chart":"impedance","channel":{"row":1,"column":1},"points":[{"index":64},{"index":65}]});
    assert!(corresponds(&page, &detail, 1, "impedance", 65));
    assert!(!corresponds(&page, &detail, 0, "impedance", 65));
    assert!(!corresponds(&page, &detail, 1, "admittance", 65));
    page["chart"] = json!("admittance");
    assert!(corresponds(&page, &detail, 1, "admittance", 65));
    page["channel"]["column"] = json!(0);
    assert!(!corresponds(&page, &detail, 1, "admittance", 65));
    page["channel"]["row"] = json!(0);
    assert!(corresponds(&page, &detail, 0, "admittance", 65));
    page["points"][1]["index"] = json!(64);
    assert!(!corresponds(&page, &detail, 0, "admittance", 65));
    page["pin"]["identity_hash"] = json!("second");
    assert!(!corresponds(&page, &detail, 0, "admittance", 64));
}

/// @brief 극점과 범위 초과를 구별하고 정규값의 범위 초과가 실제 단위 값을 가리지 않는지 확인한다.
#[test]
fn separates_poles_and_range_errors()
{
    assert_eq!(complex(&Value::Null, "Ω", &json!("infinite")), "∞ · 극점");
    assert_eq!(complex(&Value::Null, "무차원", &json!("nonfinite")), "표현 범위 초과");
    assert_eq!(complex(&Value::Null, "S", &json!("unavailable")), "미정");
    let projected = complex(&json!([-0.01333333333, -2.666666666666667e306]), "S", &json!("finite"));
    assert!(projected.contains("− 2.66666667e306j S"));
    assert_eq!(signed(-17.7424585, "Ω"), "−17.74245850 Ω");
    assert_eq!(signed(0.00013111, "S"), "+0.00013111 S");
}

/// @brief 가려진 표본은 표와 차트 모두 제외하고 범위 밖의 유효한 표본은 수치만 보존한다.
#[test]
fn distinguishes_masked_and_off_chart_samples()
{
    let masked = json!({"smith_valid":false,"gamma_ri":[0.125,-0.25],"reasons":["masked_sample"]});
    assert_eq!(chart_point(&masked), None);
    assert_eq!(gamma(&masked), "미기록");
    let off_chart = json!({"smith_valid":true,"gamma_ri":[2.1,0.]});
    assert_eq!(chart_point(&off_chart), None);
    assert_eq!(gamma(&off_chart), "2.10000000 + 0.00000000j 무차원");
    let active = json!({"smith_valid":true,"gamma_ri":[1.2,0.]});
    assert_eq!(chart_point(&active), Some([1.2, 0.]));
}

/// @brief 자료에 기록한 영 주파수는 미기록과 다른 값으로 표시한다.
#[test]
fn distinguishes_dc_from_missing_frequency()
{
    assert_eq!(frequency(&json!({"frequency_hz":0})), "0.000000000 GHz");
    assert_eq!(frequency(&json!({"frequency_hz":3280000000_u64})), "3.280000000 GHz");
    assert_eq!(frequency(&Value::Null), "미정");
}

/// @brief 오류를 다시 읽으면 같은 순번이 실패해도 앞선 재시도 단추는 더는 유효하지 않다.
#[test]
fn smith_retry_is_limited_to_one_failure()
{
    let first = uuid::Uuid::new_v4();
    let second = uuid::Uuid::new_v4();
    let error = (65, "원문".to_owned());
    assert!(!super::current_retry(first, second, 65, Some(&error)));
    assert!(!super::current_retry(second, second, 66, Some(&error)));
    assert!(!super::current_retry(second, second, 65, None));
    assert!(super::current_retry(second, second, 65, Some(&error)));
}

/// @brief 넓은 창은 기본 높이를 유지하고 작은 창에선 M1과 범위 표시를 위한 공간을 남긴다.
#[test]
fn smith_chart_size_keeps_the_selected_frequency()
{
    use super::chart::chart_height;
    use gpui::px;
    assert_eq!(chart_height(px(800.)), px(346.));
    assert_eq!(chart_height(px(300.)), px(216.));
    assert_eq!(chart_height(px(259.)), px(175.));
    assert_eq!(chart_height(px(125.)), px(140.));
}
