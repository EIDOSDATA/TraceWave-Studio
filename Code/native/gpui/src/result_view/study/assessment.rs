//! @brief 실행 완료, 비교 조건, 초기 허용값과 게시된 수렴 판정을 서로 구분해 표시한다.

use super::{StudyView, Workspace, array, ghz, metric, percentage, section_title, status, table_with_spans, verdict};
use crate::result_view::table_with_cells;
use gpui::{Context, Div, Stateful, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 미게시 보고서에는 새 판정이나 최신 프로젝트의 허용값을 채우지 않는다.
pub(super) fn publication(report: &Value) -> &'static str
{
    match (report["assessment"].is_object(), report["state"].as_str())
    {
        (true, _) => "저장 당시 판정 게시됨 · 새 평가 없음",
        (false, Some("completed")) => "실행 완료 · 저장 당시 판정 미게시",
        _ => "당시 판정 미게시",
    }
}

/// @brief 인접 쌍의 기록과 전체 격자 최소 수준 충족을 별개로 읽는다.
pub(super) fn comparability(saved: &Value) -> String
{
    if !saved.is_object()
    {
        return "저장된 비교 판정이 없습니다.".to_owned();
    }
    let pairs = array(&saved["comparisons"]);
    if saved["adaptive_mesh_decision"].is_object()
    {
        return format!("공통 주파수의 단일 여기 S11 · 인접 비교 {}쌍", pairs.len());
    }
    let minimum = match saved["minimum_levels_met"].as_bool()
    {
        Some(true) => "최소 수준 충족",
        Some(false) => "최소 수준 미충족",
        None => "최소 수준 판정 미기록",
    };
    let radiation = pairs.iter().filter(|pair| pair["radiation"].is_object()).collect::<Vec<_>>();
    let guards = if radiation.is_empty()
    {
        "방사 비교 미기록"
    }
    else if radiation.iter().any(|pair| pair["radiation"]["guards"]["passed"] == false)
    {
        "방사 비교 조건 불일치"
    }
    else if radiation.iter().all(|pair| pair["radiation"]["guards"]["passed"] == true)
    {
        "방사 비교 조건 일치"
    }
    else
    {
        "방사 비교 조건 미기록"
    };
    format!("인접 비교 {}쌍 · {guards} · {minimum}", pairs.len())
}

/// @brief 검토할 비교 위치와 당시 판정의 평가 축을 함께 표시한다.
pub(super) fn render(study: &StudyView, cx: &mut Context<Workspace>) -> Div
{
    let report = &study.report;
    let saved = &report["assessment"];
    let panel = div().min_w_0().w_full().flex().flex_col().gap_2()
        .child(section_title("저장 당시 판정").text_sm())
        .child(status("study-publication", publication(report).to_owned()))
        .child(status("study-comparability", comparability(saved))
            .when(saved["minimum_levels_met"] == false, |note| note.bg(rgb(0xfff6e8)).text_color(rgb(0x865000)).p_2()));
    if !saved.is_object()
    {
        return panel.child(status("study-no-assessment", "게시된 당시 판정이 없습니다.".to_owned()));
    }
    let profile = &report["specification"];
    let completed = array(&report["cases"]).iter().filter(|case| case["phase"] == "done").count();
    let adaptive = &saved["adaptive_mesh_decision"];
    let levels = if adaptive.is_object()
    {
        let rounds = adaptive["max_rounds"].as_u64().map_or_else(|| "미기록".to_owned(), |n| n.to_string());
        format!("완료 수준 {completed}개 · 최대 세분화 {rounds}회")
    }
    else
    {
        let required = ["port_profile", "radiation_profile"].into_iter()
            .filter_map(|key| profile[key]["minimum_levels"].as_u64()).max();
        let minimum = required.map_or_else(|| "미기록".to_owned(), |value| format!("{value}개"));
        format!("완료 수준 {completed}개 · 최소 요구 수준 {minimum}")
    };
    let convergence = format!("포트 {} · 방사 {} · 전체 축 {}", verdict(&saved["port_stability"]),
        verdict(&saved["radiation_mesh_stability"]), verdict(&saved["all_axes_convergence"]));
    let loss = format!("총 에너지 수지 {} · 개별 손실 수렴 {}", verdict(&saved["reference_energy_closure"]),
        verdict(&saved["individual_loss_stability"]));
    panel.child(status("study-levels", levels))
        .child(status("study-convergence", convergence))
        .when(adaptive.is_object(), |panel| panel.when_some(report["message"].as_str(), |panel, reason|
            panel.child(status("study-adaptive-stop", format!("종료 사유 · {reason}")))))
        .when(!array(&saved["comparisons"]).is_empty(), |panel|
        {
            panel.child(comparison_table(study, cx)).child(study.peak_panel(cx))
        })
        .child(status("study-loss", loss))
        .when(saved["reference_radiation_budget"].is_object(), |panel|
        {
            panel.child(budget_table(&saved["reference_radiation_budget"]))
        })
}

/// @brief 저장된 인접 후보의 순번만 쓰고 누락된 순번을 표 위치로 추정하지 않는다.
fn level(value: &Value) -> String
{
    value.as_u64().and_then(|index| index.checked_add(1)).map_or_else(|| "미기록".to_owned(), |n| n.to_string())
}

/// @brief 전계 세분화 기록과 고정 격자 기록의 서로 다른 열 구조를 구분한다.
pub(super) fn pair_cells(pair: &Value, profile: &Value, adaptive: bool) -> Vec<String>
{
    let title = format!("{}–{}", level(&pair["left"]), level(&pair["right"]));
    if adaptive
    {
        let decision = match pair["passed"].as_bool()
        {
            Some(true) => "통과",
            Some(false) => "실패",
            None => "미평가",
        };
        let count = pair["sample_count"].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}개"));
        return vec![title, metric(&pair["max_s11_complex_delta"], ""),
            metric(&profile["field_adaptive"]["limits"]["max_s11_complex_delta"], ""),
            ghz(&pair["worst_frequency_hz"]), format!("포트 {decision} · 공통 표본 {count}")];
    }
    let port = &pair["port"];
    let maximum = metric(&port["metrics"]["max_s11_complex_delta"], "");
    let limit = metric(&port["acceptance_profile"]["max_s11_complex_delta"], "");
    let frequency = ghz(&port["metrics"]["worst_s11_frequency_hz"]);
    let status = format!("포트 {} · 방사 {}", verdict(&port["status"]), verdict(&pair["radiation"]["status"]));
    vec![title, maximum, limit, frequency, status]
}

/// @brief 저장한 비교값을 한 번에 읽을 수 있도록 차이와 허용값을 나란히 둔다.
fn comparison_table(study: &StudyView, cx: &Context<Workspace>) -> Stateful<Div>
{
    let report = &study.report;
    let saved = &report["assessment"];
    let adaptive = saved["adaptive_mesh_decision"].is_object();
    let rows = array(&saved["comparisons"]).iter().enumerate().map(|(index, pair)|
    {
        (format!("study-pair-{index}"), pair_cells(pair, &report["specification"], adaptive))
    }).collect();
    table_with_cells("study-pairs", "인접 격자 쌍의 저장 당시 판정", &["수준", "최대 복소 S11 차이", "허용값", "해당 주파수", "저장 판정"],
        &[2, 8, 3, 4, 6], rows, |_, row| row, |index, _, cell| study.peak_cell(cell, index, cx))
}

/// @brief 기준 사례의 실제 직접 포트 표본 유무와 수치 판정을 구분한다.
fn budget_table(budget: &Value) -> gpui::Stateful<Div>
{
    let rows = array(&budget["frequencies"]).iter().enumerate().map(|(index, row)|
    {
        let direct = percentage(&row["port_wave_relative_residual"]);
        let reason = if row["reason"] == "missing_exact_port_sample"
        {
            "미확립 · 같은 주파수의 포트 표본 없음"
        }
        else
        {
            verdict(&row["status"])
        };
        let power = row["sphere_power_w_s2"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value:.9e} W·s²"));
        (format!("study-budget-{index}"), vec![ghz(&row["frequency_hz"]), power, percentage(&row["sphere_relative_error"]),
            direct, reason.to_owned()])
    }).collect();
    table_with_spans("study-budget", "기준 후보의 구면 적분과 직접 포트 수지",
        &["주파수", "구면 전력", "구면 상대 오차", "직접 포트 잔차", "당시 수치 판정"], &[2,3,2,2,4], rows)
}
