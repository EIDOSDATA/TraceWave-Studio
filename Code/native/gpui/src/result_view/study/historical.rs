//! @brief 보존된 RO4350B 도체 손실 판정과 원본 참조를 그대로 표시한다.

use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, div, prelude::*, px};
use serde_json::Value;
use std::sync::LazyLock;

use super::{action, array, ghz, report_evidence, status, table_with_spans, verdict};
use crate::workspace::{Workspace, control, section_title};

const SOURCE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
    "/../../runtime_profiles/ro4350b-loss-refinement.json"));
static REPORT: LazyLock<Result<Value, serde_json::Error>> = LazyLock::new(|| serde_json::from_str(SOURCE));

pub(super) fn render(
    show_sources: bool, focus: &FocusHandle, anchor: &ScrollAnchor, cx: &mut Context<Workspace>,
) -> Div
{
    let panel = div().flex().flex_col().gap_2().child(section_title("RO4350B 도체 손실 정밀 연구"));
    let Ok(report) = REPORT.as_ref() else
    {
        return panel.child(div().id("study-historical-error").accessibility_id("study-historical-error").role(Role::Alert)
            .aria_label("보존 보고서 원문을 읽을 수 없습니다.").child("보존 보고서 원문을 읽을 수 없습니다."));
    };
    let deep = &report["deep_local_study"];
    let saved = &deep["assessment"];
    let cases = array(&deep["new_native_cases"]);
    let references = array(&deep["verified_reused_reference"]);
    let mut ordered = references.iter().chain(cases).collect::<Vec<_>>();
    ordered.sort_by_key(|case| case["settings"]["feature_subdivisions"].as_u64());
    let comparisons = array(&saved["comparisons"]);
    let original = &saved["profile"];
    let threshold = original["max_relative_delta"].as_f64()
        .map_or_else(|| "미기록".to_owned(), |n| format!("{}%", 100. * n));
    let base = report["design_baseline"].as_str().unwrap_or("미기록");
    let levels = original["minimum_levels"].as_u64().map_or_else(|| "미기록".to_owned(), |n| n.to_string());
    let limit = format!("최초 개별 손실 기준 {threshold} · 최소 수준 {levels}개");
    let criteria = comparisons.last().and_then(|comparison| {
        array(&comparison["components"]).iter().filter(|row| row["status"] == "not_established")
            .filter_map(|row| row["relative_delta"].as_f64().map(|delta| (delta, row)))
            .max_by(|(left, _), (right, _)| left.total_cmp(right)).map(|(_, row)| row)
    });
    let sources_label = if show_sources { "원본 근거 접기" } else { "원본 근거 보기" };
    let evidence = report_evidence()
        .child(status("study-historical-state", format!("보존 보고서 · {base} · 읽기 전용")))
        .child(status("study-historical-criteria", limit))
        .child(status("study-historical-verdict", format!("저장 당시 개별 손실 수렴 {}", verdict(&saved["status"]))))
        .child(status("study-historical-validation", "독립 물리 검증 미확립 · 제작 미검증 · 실측 미검증".to_owned()));
    panel.child(div().flex().flex_wrap().items_start().gap_3()
        .child(div().min_w(px(340.)).flex_1().child(case_table(&ordered))).child(evidence))
        .when_some(criteria, |panel, row| {
            let local = format!("{}의 마지막 국부 도체 손실 변화 {} · 최초 기준 판정 {}",
                ghz(&row["frequency_hz"]), percent(&row["relative_delta"]), verdict(&row["status"]));
            panel.child(status("study-historical-local", local)).child(comparison_table(comparisons, &ordered, row))
        })
        .child(status("study-historical-followup", "후속 기록 · 2026-11-22 고정 사례의 차이를 사용자가 허용해 해당 반복 계산을 종료했습니다.".to_owned()))
        .child(control("study-historical-sources", sources_label, 49).aria_expanded(show_sources)
            .track_focus(focus).anchor_scroll(Some(anchor.clone()))
            .on_click(action(cx, |view, _| {
                view.study.show_historical_sources = !view.study.show_historical_sources;
            })))
        .when(show_sources, |panel| panel.child(sources(report, deep, &ordered)))
}

fn case_table(cases: &[&Value]) -> gpui::Stateful<Div>
{
    let rows = cases.iter().enumerate().map(|(index, case)| {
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

fn comparison_table(comparisons: &[Value], cases: &[&Value], recorded: &Value) -> gpui::Stateful<Div>
{
    let rows = comparisons.iter().zip(cases.windows(2)).enumerate().filter_map(|(index, (pair, cases))| {
        let row = array(&pair["components"]).iter().find(|row| {
            row["component"] == recorded["component"] && row["frequency_hz"] == recorded["frequency_hz"]
        })?;
        let pair_title = format!("{} → {}", subdivisions(cases[0]), subdivisions(cases[1]));
        Some((format!("study-historical-pair-{index}"), vec![pair_title, percent(&row["left_fraction"]),
            percent(&row["right_fraction"]), percent(&row["relative_delta"]), verdict(&row["status"]).to_owned()]))
    }).collect();
    table_with_spans("study-historical-pairs", "기록된 방사 도체의 수용 전력 대비 손실 및 비교",
        &["국부 분할 쌍", "이전 손실 비율", "다음 손실 비율", "상대 차이", "당시 판정"], &[3,3,3,2,2], rows)
}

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
        .children(cases.iter().enumerate().map(|(index, case)| {
            let normalization = array(&case["registered_files"]).iter().find(|file| file["role"] == "normalized_result");
            let plan = recorded(&case["analysis_plan"]["plan_id"]);
            let label = format!("{} · 원래 계획 {plan}", subdivisions(case));
            div().flex().flex_col().gap_1()
                .child(status(format!("study-historical-source-case-{index}"), label))
                .when_some(case["original_artifact_id"].as_str(), |entry, id| {
                    entry.child(status("study-historical-reused-id", format!("재사용한 원본 결과 {id}")))
                })
                .when_some(normalization, |entry, file| {
                    entry.child(status(format!("study-historical-source-uri-{index}"), recorded(&file["artifact"]["uri"]).to_owned()))
                        .child(status(format!("study-historical-source-digest-{index}"), format!("SHA-256 {}", recorded(&file["sha256"]))))
                })
        }))
}

fn subdivisions(case: &Value) -> String
{
    case["settings"]["feature_subdivisions"].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}분할"))
}

fn percent(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |n| format!("{:.6}%", 100. * n))
}

fn recorded(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}
