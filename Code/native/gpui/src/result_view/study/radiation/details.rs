//! @brief 방사 지표의 개별 차이와 이득의 공동 기준, 기준 수지의 직접 포트 유무를 구별한다.

use super::super::{array, ghz, metric, status, table_with_spans, verdict};
use gpui::{Div, div, prelude::*};
use serde_json::Value;

/// @brief 당시의 논리 판정이 없을 때는 수치로 판정을 새로 만들지 않는다.
fn recorded(value: &Value) -> &'static str
{
    match value.as_bool()
    {
        Some(true) => "통과",
        Some(false) => "실패",
        None => "미기록",
    }
}

/// @brief 비교표에는 원래 분율을 두고 요약의 백분율만 소수 네 자리로 줄인다.
fn brief_percent(value: &Value) -> String
{
    let Some(fraction) = value.as_f64() else
    {
        return "미기록".to_owned();
    };
    if fraction > 0. && fraction < 0.000001
    {
        return "0.0001 % 미만".to_owned();
    }
    let shown = format!("{:.4}", fraction * 100.);
    format!("{} %", shown.trim_end_matches('0').trim_end_matches('.'))
}

/// @brief 같은 주파수 행이 정확히 하나일 때만 마지막 완료 격자의 수지를 연결한다.
fn exact_budget<'a>(budget: &'a Value, row: &Value) -> Option<&'a Value>
{
    let frequency = row["frequency_hz"].as_f64()?;
    let mut rows = array(&budget["frequencies"]).iter().filter(|entry|
    {
        entry["frequency_hz"].as_f64() == Some(frequency)
    });
    let result = rows.next()?;
    rows.next().is_none().then_some(result)
}

/// @brief 수동성·구면 적분·직접 포트의 상대 오차를 무차원 원래 한계와 함께 보여 준다.
fn balance(report: &Value, profile: &Value, row: &Value) -> Div
{
    let level = array(&report["cases"]).len();
    let budget = &report["assessment"]["reference_radiation_budget"];
    let Some(entry) = exact_budget(budget, row) else
    {
        return div().child(status("study-radiation-budget-missing", "같은 주파수의 단일 기준 수지 없음".to_owned()));
    };
    let state = if entry["reason"] == "missing_exact_port_sample"
    {
        "미확립 · 같은 주파수의 직접 포트 표본 없음"
    }
    else
    {
        verdict(&entry["status"])
    };
    let value = |key: &str, bound: &str|
    {
        format!("{} · 한도 {}", metric(&entry[key], ""), metric(&profile[bound], ""))
    };
    div().min_w_0().flex().flex_col().gap_1()
        .child(status("study-radiation-budget", format!("수지 기준 수준 {level} · {state}")))
        .child(status("study-radiation-sphere", format!("구면 적분 상대 오차 {}",
            value("sphere_relative_error", "max_sphere_relative_error"))))
        .child(status("study-radiation-passivity", format!("수동성 초과 분율 {}",
            value("passivity_excess_fraction", "max_passivity_excess"))))
        .child(status("study-radiation-residual", format!("직접 포트 수지 상대 잔차 {}",
            value("port_wave_relative_residual", "max_port_balance_relative_error"))))
}

/// @brief 이득과 실현 이득을 같은 한도로 공동 판정한 원문을 하나의 행으로 보존한다.
fn values(row: &Value, profile: &Value) -> Vec<(String, Vec<String>)>
{
    let metrics = &row["metrics"];
    let checks = &row["checks"];
    let gain = format!("{} · {}", metric(&metrics["gain_delta_db"], " dB"), metric(&metrics["realized_gain_delta_db"], " dB"));
    [
        ("pattern", "정규 패턴", metric(&metrics["pattern_max_delta"], ""), "max_pattern_delta", ""),
        ("radiated", "방사 전력 상대차", metric(&metrics["radiated_relative_delta"], ""), "max_radiated_relative_delta", ""),
        ("directivity", "지향성", metric(&metrics["directivity_delta_db"], " dB"), "max_directivity_delta_db", " dB"),
        ("gain", "이득·실현 이득", gain, "max_gain_delta_db", " dB"),
        ("efficiency", "효율", metric(&metrics["efficiency_delta"], ""), "max_efficiency_delta", ""),
    ].into_iter().map(|(key, title, actual, field, unit)|
    {
        (format!("study-radiation-{key}"), vec![title.to_owned(), actual, metric(&profile[field], unit),
            recorded(&checks[key]).to_owned()])
    }).collect()
}

/// @brief 수치 항목의 통과와 인접 쌍, 전체 격자 축의 판정을 서로 다른 행에 표시한다.
pub(super) fn render(report: &Value, proof: &Value, pair: &Value, row: &Value) -> Div
{
    let profile = &report["specification"]["radiation_profile"];
    let radiation = &pair["radiation"];
    let left = pair["left"].as_u64().and_then(|value| usize::try_from(value).ok());
    let right = pair["right"].as_u64().and_then(|value| usize::try_from(value).ok());
    let files = array(&proof["files"]);
    let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2();
    let (Some(first), Some(second)) = (left, right) else
    {
        return panel.child(status("study-radiation-unpaired", "인접 사례의 순번 미기록".to_owned()));
    };
    let count = radiation["common_angle_count"].as_u64().map_or_else(|| "미기록".to_owned(), |n| n.to_string());
    let direct = if radiation["guards"]["passed"] == true && radiation["interpolation_used"] == false
    {
        "조건 일치 · 보간 없음"
    }
    else
    {
        "직접 비교 근거 미확립"
    };
    let criteria = match profile["id"].as_str()
    {
        Some("project-radiation-mesh-initial/0.1") => "기본 방사 기준 · 버전 0.1".to_owned(),
        Some(id) => format!("저장한 방사 기준 {}", id.replace('/', " · ")),
        None => "방사 기준 식별자 미기록".to_owned(),
    };
    panel = panel.child(status("study-radiation-frequency",
            format!("수준 {}–{} · {} · 공통 각도 {count}개 · {direct}", first + 1, second + 1, ghz(&row["frequency_hz"]))))
        .child(status("study-radiation-thresholds", format!("{criteria} · 최소 수준 {}개",
            metric(&profile["minimum_levels"], ""))))
        .child(status("study-radiation-result", format!("주파수별 방사 지표 {} · 인접 격자 {} · 전체 방사 수렴 {}",
            recorded(&row["passed"]), verdict(&radiation["status"]), verdict(&report["assessment"]["radiation_mesh_stability"]))))
        .when(row["checks"]["radiated"] == false, |body|
        {
            let actual = brief_percent(&row["metrics"]["radiated_relative_delta"]);
            let limit = brief_percent(&profile["max_radiated_relative_delta"]);
            let warning = if actual == limit
            {
                "방사 전력 상대차가 한도를 초과했습니다. 표에서 반올림 전 분율을 확인하세요.".to_owned()
            }
            else
            {
                format!("방사 전력 상대차 {actual} · 한도 {limit} 초과")
            };
            body.child(status("study-radiation-limit", warning)
                .p_2().bg(gpui::rgb(0xfff5e7)).text_color(gpui::rgb(0x793e08)))
        })
        .child(table_with_spans("study-radiation-table", "저장한 방사 차이와 허용차",
            &["지표", "직접 차이", "당시 한도", "당시 판정"], &[3, 5, 2, 2], values(row, profile)))
        .child(status("study-radiation-s11", format!("공통 주파수 최대 복소 S11 차이 {} · 방사 비교 한도 {}",
            metric(&radiation["max_s11_complex_delta"], ""), metric(&profile["max_s11_complex_delta"], ""))))
        .child(balance(report, profile, row));
    for (key, index) in [("left", first), ("right", second)]
    {
        if let Some(reference) = files.get(index)
        {
            panel = panel.child(status(format!("study-radiation-{key}-run"),
                    format!("수준 {} 실행 {}", index + 1, reference["run"].as_str().unwrap_or("미기록"))))
                .child(status(format!("study-radiation-{key}-hash"),
                    format!("NF2FF SHA-256 {}", reference["sha256"].as_str().unwrap_or("미기록"))));
        }
    }
    panel
}

#[cfg(test)]
mod tests
{
    use super::{brief_percent, exact_budget, values};
    use serde_json::{Value, json};

    /// @brief 누락, 0과 작은 양수를 구별하고 경고 문구의 불필요한 끝자리만 생략한다.
    #[test]
    fn rounded_summary_distinguishes_absent_and_small_values()
    {
        assert_eq!(brief_percent(&Value::Null), "미기록");
        assert_eq!(brief_percent(&json!(0.0)), "0 %");
        assert_eq!(brief_percent(&json!(0.02)), "2 %");
        assert_eq!(brief_percent(&json!(0.04062442354)), "4.0624 %");
        assert_eq!(brief_percent(&json!(1e-9)), "0.0001 % 미만");
    }

    /// @brief 한 점 차이나 중복 행에서 직접 포트 잔차를 가져오지 않는다.
    #[test]
    fn exact_unique_frequency_is_required()
    {
        let frame = json!({"frequency_hz":2.5e9});
        let mut budget = json!({"frequencies":[{"frequency_hz":2.5e9,"port_wave_relative_residual":null}]});
        assert!(exact_budget(&budget, &frame).unwrap()["port_wave_relative_residual"].is_null());
        assert!(exact_budget(&budget, &json!({"frequency_hz":2.5e9 + 1.})).is_none());
        budget["frequencies"][0]["port_wave_relative_residual"] = json!(0.0);
        assert_eq!(exact_budget(&budget, &frame).unwrap()["port_wave_relative_residual"], 0.0);
        budget["frequencies"].as_array_mut().unwrap().push(frame.clone());
        assert!(exact_budget(&budget, &frame).is_none());
    }

    /// @brief 실현 이득을 함께 본 실패를 이득만의 통과로 바꾸지 않고 미기록은 그대로 둔다.
    #[test]
    fn gain_uses_the_recorded_joint_check()
    {
        let row = json!({"metrics":{"gain_delta_db":0.02,"realized_gain_delta_db":0.11},"checks":{"gain":false}});
        let cells = values(&row, &json!({"max_gain_delta_db":0.1}));
        assert_eq!(cells[3].1[1], "0.02 dB · 0.11 dB");
        assert_eq!(cells[3].1[3], "실패");
        assert_eq!(values(&Value::Null, &Value::Null)[1].1[3], "미기록");
    }
}
