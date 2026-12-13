//! @brief 보존된 RO4350B 도체 손실 판정과 원본 참조를 그대로 표시한다.

use gpui::{Context, Div, div, prelude::*, rgb};
use serde_json::Value;
use std::sync::LazyLock;

use super::properties::report_evidence;
use super::{FocusTarget, Selection, array, ghz, status, table_with_spans, verdict};
use crate::result_view::workbench::command;
use crate::workspace::{Workspace, control, section_title};

const SOURCE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
    "/../../runtime_profiles/ro4350b-loss-refinement.json"));
static REPORT: LazyLock<Result<Value, serde_json::Error>> = LazyLock::new(|| serde_json::from_str(SOURCE));

/// @brief 보존본 원문과 최초 기준을 현재 프로젝트의 설정에서 분리해 표시한다.
pub(super) fn properties() -> Div
{
    let Ok(report) = REPORT.as_ref() else
    {
        return div().child(report_evidence().child(status("study-historical-unavailable",
            "원문을 열 수 없어 보존 판정은 표시하지 않습니다.".to_owned())));
    };
    let deep = &report["deep_local_study"];
    let saved = &deep["assessment"];
    let base = report["design_baseline"].as_str().unwrap_or("미기록");
    let threshold = threshold(saved);
    let levels = saved["profile"]["minimum_levels"].as_u64().map_or_else(|| "미기록".to_owned(), |n| n.to_string());
    let limit = format!("최초 개별 손실 기준 {threshold} · 최소 수준 {levels}개");
    let reference = recorded(&deep["study"]["id"]);
    let revision = recorded(&report["standard_local_producer"]["snapshot"]["revision_id"]);
    div().w_full().min_w_0().child(report_evidence()
        .child(status("study-historical-state", format!("보존 보고서 · {base} · 읽기 전용")))
        .child(status("study-historical-reference", format!("원본 연구 {reference}")))
        .child(status("study-historical-revision", format!("재사용 기준 입력 개정 {revision}")))
        .child(status("study-historical-criteria", limit))
        .child(status("study-historical-verdict", format!("저장 당시 개별 손실 수렴 {}", verdict(&saved["status"]))))
        .child(status("study-historical-validation", "독립 물리 검증 미확립 · 제작 미검증 · 실측 미검증".to_owned())))
}

/// @brief 최초 허용값만 읽고 후속 반복 종료를 합격으로 해석하지 않는다.
fn threshold(saved: &Value) -> String
{
    saved["profile"]["max_relative_delta"].as_f64()
        .map_or_else(|| "미기록".to_owned(), |n| format!("{}%", 100. * n))
}

/// @brief 마지막 비교의 미확립 항목에서 저장된 상대 차이가 가장 큰 성분을 찾는다.
fn critical(comparisons: &[Value]) -> Option<&Value>
{
    let comparison = comparisons.last()?;
    array(&comparison["components"]).iter().filter(|row| row["status"] == "not_established")
        .filter_map(|row| row["relative_delta"].as_f64().map(|delta| (delta, row)))
        .max_by(|(left, _), (right, _)| left.total_cmp(right)).map(|(_, row)| row)
}

/// @brief 비교값의 수준을 원래 계획과 대조하여 누락 또는 순서 오류가 있으면 연결하지 않는다.
fn same_levels(deep: &Value, ordered: &[&Value], comparisons: &[Value]) -> bool
{
    let levels = array(&deep["study"]["cases"]);
    levels.len() == ordered.len() && comparisons.len() + 1 == ordered.len()
        && levels.iter().zip(ordered).all(|(level, case)|
        {
            let expected = &level["settings"];
            let actual = &case["settings"];
            expected["feature_subdivisions"].is_number() && expected["grid_mm"].is_number()
                && expected["feature_subdivisions"] == actual["feature_subdivisions"]
                && expected["grid_mm"] == actual["grid_mm"]
        })
}

/// @brief 당시 판정의 주파수와 기준을 한 줄에 표시하고 원본 기록을 별도로 펼친다.
pub(super) fn render(show_sources: bool, focus: &FocusTarget, cx: &mut Context<Workspace>) -> Div
{
    let panel = div().min_w_0().w_full().flex().flex_col().gap_2();
    let Ok(report) = REPORT.as_ref() else
    {
        return panel.child(super::problem("study-historical-error", "보존 보고서 원문을 읽을 수 없습니다."));
    };
    let deep = &report["deep_local_study"];
    let saved = &deep["assessment"];
    let cases = array(&deep["new_native_cases"]);
    let references = array(&deep["verified_reused_reference"]);
    let mut ordered = references.iter().chain(cases).collect::<Vec<_>>();
    ordered.sort_by_key(|case| case["settings"]["feature_subdivisions"].as_u64());
    let comparisons = array(&saved["comparisons"]);
    let valid = same_levels(deep, &ordered, comparisons);
    let label = if show_sources
    {
        "원본 근거 접기"
    }
    else
    {
        "원본 근거 보기"
    };
    let toggle = control("study-historical-sources", label, 49).aria_expanded(show_sources);
    let mut panel = panel.child(case_table(&ordered));
    if !valid
    {
        panel = panel.child(super::problem("study-historical-error", "보존한 사례와 비교 단계의 대응을 확인할 수 없습니다."));
    }
    else if let Some(row) = critical(comparisons)
    {
        let local = format!("{}의 마지막 국부 도체 손실 변화 {} · 최초 기준 {} · 판정 {}",
            ghz(&row["frequency_hz"]), percent(&row["relative_delta"]), threshold(saved), verdict(&row["status"]));
        panel = panel.child(status("study-historical-local", local).bg(rgb(0xfff6e8)).text_color(rgb(0x865000)).p_2())
            .child(comparison_table(comparisons, &ordered, row));
    }
    panel.child(status("study-historical-followup",
            "후속 기록 · 2026-11-22 고정 사례의 차이를 사용자가 허용해 해당 반복 계산을 종료했습니다.".to_owned()))
        .child(focus.track(command(toggle, cx, |view, _|
        {
            if view.study.selected != Some(Selection::Historical)
            {
                return None;
            }
            view.study.show_historical_sources = !view.study.show_historical_sources;
            Some(view.study.historical_focus.handle())
        })))
        .when(show_sources, |panel| panel.child(sources(report, deep, &ordered)))
}

/// @brief 확인한 재사용 원본과 새 실행의 종료 근거를 구분한다.
fn case_table(cases: &[&Value]) -> gpui::Stateful<Div>
{
    let rows = cases.iter().enumerate().map(|(index, case)|
    {
        let grid = case["settings"]["grid_mm"].as_f64().map_or_else(|| "미기록".to_owned(), |n| format!("{n:.2} mm"));
        let state = if case["source_kind"] == "verified_existing_raw" && case["status"] == "completed"
        {
            "완료 원본 재사용"
        }
        else if case["native_execution"]["termination"]["status"] == "end_criterion_reached"
        {
            "완료"
        }
        else
        {
            "완료 근거 미기록"
        };
        (format!("study-historical-case-{index}"), vec![subdivisions(case), grid, state.to_owned(),
            verdict(&case["power_balance"]["full_energy_closure"]).to_owned()])
    }).collect();
    table_with_spans("study-historical-cases", "RO4350B 보존 후보와 총 수지",
        &["국부 분할", "고정 격자", "실행 기록", "전체 에너지 수지"], &[2,2,3,4], rows)
}

/// @brief 같은 손실 성분과 같은 주파수의 인접 분할만 대응시킨다.
fn comparison_table(comparisons: &[Value], cases: &[&Value], recorded: &Value) -> gpui::Stateful<Div>
{
    let rows = comparisons.iter().zip(cases.windows(2)).enumerate().filter_map(|(index, (pair, cases))|
    {
        let row = array(&pair["components"]).iter().find(|row|
        {
            row["component"] == recorded["component"] && row["frequency_hz"] == recorded["frequency_hz"]
        })?;
        let pair_title = format!("{} → {}", subdivisions(cases[0]), subdivisions(cases[1]));
        Some((format!("study-historical-pair-{index}"), vec![pair_title, percent(&row["left_fraction"]),
            percent(&row["right_fraction"]), percent(&row["relative_delta"]), verdict(&row["status"]).to_owned()]))
    }).collect();
    table_with_spans("study-historical-pairs", "기록된 방사 도체의 수용 전력 대비 손실 및 비교",
        &["국부 분할 쌍", "이전 손실 비율", "다음 손실 비율", "상대 차이", "당시 판정"], &[3,3,3,2,2], rows)
}

/// @brief 당시 보고서의 경로, 해시와 실행별 원래 계획을 원문대로 표시한다.
fn sources(report: &Value, deep: &Value, cases: &[&Value]) -> Div
{
    let original = &deep["report"];
    let producer = &report["standard_local_producer"]["snapshot"];
    let snapshot = format!("재사용 기준 원본 · 입력 개정 {} · 스냅샷 {}", recorded(&producer["revision_id"]),
        recorded(&producer["snapshot_id"]));
    div().flex().flex_col().gap_2().child(section_title("원본 근거"))
        .child(status("study-historical-source-file", "보존 원문 Code/runtime_profiles/ro4350b-loss-refinement.json".to_owned()))
        .child(status("study-historical-source-commit", format!("당시 소스 개정 {}", recorded(&report["baseline_commit"]))))
        .child(status("study-historical-source-path", format!("보고서 기록 {}", recorded(&original["path"]))))
        .child(status("study-historical-source-sha", format!("보고서 기록 SHA-256 {}", recorded(&original["sha256"]))))
        .child(status("study-historical-source-snapshot", snapshot))
        .children(cases.iter().enumerate().map(|(index, case)|
        {
            let normalization = array(&case["registered_files"]).iter().find(|file| file["role"] == "normalized_result");
            let plan = recorded(&case["analysis_plan"]["plan_id"]);
            let label = format!("{} · 원래 계획 {plan}", subdivisions(case));
            div().flex().flex_col().gap_1()
                .child(status(format!("study-historical-source-case-{index}"), label))
                .when_some(case["original_artifact_id"].as_str(), |entry, id|
                {
                    entry.child(status("study-historical-reused-id", format!("재사용한 원본 결과 {id}")))
                })
                .when_some(normalization, |entry, file|
                {
                    entry.child(status(format!("study-historical-source-uri-{index}"), recorded(&file["artifact"]["uri"]).to_owned()))
                        .child(status(format!("study-historical-source-digest-{index}"), format!("SHA-256 {}", recorded(&file["sha256"]))))
                })
        }))
}

/// @brief 보존한 국부 분할 횟수를 표시한다.
fn subdivisions(case: &Value) -> String
{
    case["settings"]["feature_subdivisions"].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}분할"))
}

/// @brief 최초 보고서의 백분율 정밀도를 유지한다.
fn percent(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |n| format!("{:.6}%", 100. * n))
}

/// @brief 누락한 원문 항목은 다른 개정에서 대신 읽지 않는다.
fn recorded(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

#[cfg(test)]
mod tests
{
    use super::{REPORT, array, critical, percent, same_levels, threshold, verdict};

    /// @brief 보존 원본의 최초 2%와 마지막 2.788446% 미확립 판정을 한 쌍으로 확인한다.
    #[test]
    fn original_threshold_and_last_unresolved_component_stay_together()
    {
        let deep = &REPORT.as_ref().unwrap()["deep_local_study"];
        let saved = &deep["assessment"];
        let pairs = array(&saved["comparisons"]);
        let mut levels = array(&deep["verified_reused_reference"]).iter()
            .chain(array(&deep["new_native_cases"])).collect::<Vec<_>>();
        levels.sort_by_key(|case| case["settings"]["feature_subdivisions"].as_u64());
        assert!(same_levels(deep, &levels, pairs));
        let row = critical(pairs).unwrap();
        assert_eq!(threshold(saved), "2%");
        assert_eq!(row["frequency_hz"].as_f64(), Some(2.4835e9));
        assert_eq!(percent(&row["relative_delta"]), "2.788446%");
        assert_eq!(verdict(&row["status"]), "미확립");
        levels.swap(1, 2);
        assert!(!same_levels(deep, &levels, pairs));
        assert!(!same_levels(deep, &levels, &pairs[..1]));
    }
}
