//! @brief 원본 고정값을 다시 대조하여 조회 개정, 실제 계산 입력 및 현재 편집 개정을 구분한다.

use super::validation_state;
use crate::result_view::{array, network::impedance, status, table_with_spans, workbench::same_result};
use crate::workspace::section_title;
use gpui::{Div, FontWeight, Role, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{Error, Project};

/// @brief 원본 읽기 오류와 개정 불일치를 구별하고 일치한 보고서만 화면으로 돌려준다.
pub(super) fn read(project: &Project, detail: &Value) -> Result<Value, String>
{
    let report = project.desktop_analysis_conditions(&detail["source"], &detail["pin"]).map_err(source_error)?;
    if !matches_detail(detail, &report)
    {
        return Err("원본 식별자와 개정 또는 포트 조건이 달라졌습니다. 결과를 다시 선택하십시오.".to_owned());
    }
    Ok(report)
}

/// @brief 원본 손상이나 누락을 발견하면 확인된 원인과 복구 후 다시 시도할 방법을 함께 표시한다.
pub(super) fn source_error(error: Error) -> String
{
    match error
    {
        Error::Integrity(message) | Error::MissingArtifact(message)
        | Error::Diagnostic { code: "E_HASH" | "E_MISSING_ARTIFACT", message, .. } =>
        {
            format!("{message} 원본 파일을 복원한 뒤 다시 선택하세요.")
        }
        _ => error.to_string(),
    }
}

/// @brief 다른 원본의 해시나 포트 조건, 등록 자료로 옮겨진 실행 전용 기록을 차단한다.
pub(super) fn matches_detail(detail: &Value, report: &Value) -> bool
{
    let descriptor = &detail["descriptor"];
    let columns = ["parameter_kind", "sample_count", "invalid_value_count", "port_ids", "reference_planes",
        "z0_ohm", "z0_frequency_dependent"];
    if !same_result(detail, report) || !report["lookup_revision"].is_string()
        || report["lookup_revision"] != detail["source_revision"]["id"]
        || report["source_document_role"] != detail["source_document_role"]
        || columns.iter().any(|key| report[*key] != descriptor[*key])
        || ["network", "smith", "radiation", "field"].iter().any(|key| report["views"][*key] != detail["available_views"][*key])
    {
        return false;
    }
    if report["source_document_role"] == "library_anchor"
    {
        let registered = &descriptor["source_snapshot"];
        return report["views"]["radiation"] == false && report["views"]["field"] == false
            && report["source"]["revision_id"] == report["lookup_revision"]
            && (report["input_revision"].is_null() || (report["input_revision"] == registered["revision_id"]
                && report["input_snapshot"] == registered["snapshot_id"]));
    }
    if report["source"]["kind"] == "solver"
    {
        return report["run_id"].is_string() && report["run_id"] == report["source"]["artifact_id"]
            && report["lookup_revision"] == report["input_revision"];
    }
    true
}

/// @brief 원래 실행을 가진 등록 자료만 별도 실행 이동 대상으로 삼는다.
pub(super) fn linked(report: &Value) -> bool
{
    report["source_document_role"] == "library_anchor" && report["source"]["kind"] == "network"
        && report["run_id"].is_string() && report["input_revision"].is_string() && report["input_snapshot"].is_string()
}

/// @brief 기준면 및 임피던스는 코어의 결과를 사용하고 포트 이름만 대조를 마친 설명에서 가져온다.
pub(super) fn port_conditions(report: &Value, descriptor: &Value) -> Stateful<Div>
{
    let names = array(&descriptor["port_names"]);
    let z0 = array(&report["z0_ohm"]);
    let planes = array(&report["reference_planes"]);
    let impedance_column = if report["z0_frequency_dependent"] == true
    {
        "첫 주파수 Z0"
    }
    else
    {
        "Z0"
    };
    let rows = array(&report["port_ids"]).iter().enumerate().map(|(index, id)|
    {
        let name = names.get(index).and_then(Value::as_str).unwrap_or_else(|| shown(id));
        let reference = z0.get(index).map_or_else(|| "미기록".to_owned(), impedance);
        let plane = planes.get(index).map_or("미기록", shown);
        (format!("advanced-basis-{index}"), vec![format!("{}번 {name}", index + 1), reference, plane.to_owned()])
    }).collect();
    table_with_spans("advanced-basis", "고정 복소 자료 포트와 기준", &["포트", impedance_column, "기준면"], &[3, 3, 5], rows)
}

/// @brief 범위가 바뀐 직후에는 이전 결과의 조건을 남기지 않는다.
pub(super) fn properties(detail: &Value, report: Option<&Value>) -> Stateful<Div>
{
    let panel = div().id("advanced-result-conditions").accessibility_id("advanced-result-conditions")
        .role(Role::Group).aria_label("선택한 결과 조건")
        .w_full().min_w_0().flex().flex_col().gap_2().p_2().bg(rgb(0xffffff))
        .child(section_title("결과 조건").text_sm().font_weight(FontWeight::SEMIBOLD));
    let Some(report) = report else
    {
        return panel.child(status("advanced-select-source", "결과 원본을 선택하면 당시 조건을 확인할 수 있습니다.".to_owned()));
    };
    let library = report["source_document_role"] == "library_anchor";
    let revision_label = if library
    {
        "조회 개정"
    }
    else
    {
        "입력 개정"
    };
    let design = if report["lookup_revision"] == report["current_revision"]
    {
        "현재 설계"
    }
    else
    {
        "과거 설계"
    };
    let condition = format!("{revision_label} {} · {design}", shown(&report["lookup_revision"]));
    let ports = array(&report["port_ids"]).len();
    let samples = report["sample_count"].as_u64().map_or_else(|| "미기록".to_owned(), |count| format!("{count}개"));
    let missing = report["invalid_value_count"].as_u64().map_or_else(|| "미기록".to_owned(), |count| format!("{count}개"));
    let kind = shown(&report["parameter_kind"]);
    let radiation = recorded(&report["views"]["radiation"]);
    let fields = recorded(&report["views"]["field"]);
    let states = &report["states"];
    let numerical = validation_state(&states["numerical"]);
    let physical = validation_state(&states["physics"]);
    let fabrication = validation_state(&states["manufacturing"]);
    let measurement = validation_state(&states["measurement"]);
    panel.child(status("advanced-source", shown(&detail["label"]).to_owned()))
        .child(status("advanced-revision", condition))
        .when_some(report["source"]["snapshot_id"].as_str(), |panel, id|
        {
            panel.child(status("advanced-snapshot", format!("보존 스냅샷 {id}")))
        })
        .when_some(report["run_id"].as_str(), |panel, id|
        {
            if library
            {
                return panel.child(status("advanced-original-run", format!("원래 실행 {id}")));
            }
            panel.child(status("advanced-run", format!("실행 {id}")))
        })
        .when(library, |panel|
        {
            panel.when_some(report["input_revision"].as_str(), |panel, id|
            {
                panel.child(status("advanced-input-revision", format!("원래 입력 개정 {id}")))
            })
        })
        .when_some(report["input_snapshot"].as_str(), |panel, id|
        {
            panel.child(status("advanced-input-snapshot", format!("원래 입력 스냅샷 {id}")))
        })
        .child(status("advanced-current-revision", format!("현재 편집 개정 {}", shown(&report["current_revision"]))))
        .when_some(report["input_matches_current"].as_bool(), |panel, matches|
        {
            let message = if matches
            {
                "계산 입력과 현재 편집 개정이 같습니다."
            }
            else
            {
                "계산 입력과 현재 편집 개정이 다릅니다."
            };
            panel.child(status("advanced-input-current", message.to_owned()).p_1().bg(rgb(0xf0f5fc)))
        })
        .child(status("advanced-data", format!("{kind} 복소 자료 · {ports}포트 · 주파수 {samples} · 미유효 행렬값 {missing}")))
        .child(status("advanced-recordings", format!("방사 조회 {radiation} · 내부 필드 조회 {fields}")))
        .child(status("advanced-validation", format!("수치 검증 {numerical} · 물리 검증 {physical} · 제작 {fabrication} · 측정 {measurement}")))
        .child(status("advanced-digest", format!("자료 SHA-256 {}", shown(&report["pin"]["dataset_sha256"]))))
}

/// @brief 기록이 비어 있는 값을 원본에 없는 숫자나 이름으로 대신하지 않는다.
fn shown(value: &Value) -> &str
{
    value.as_str().filter(|text| !text.is_empty()).unwrap_or("미기록")
}

/// @brief 조회할 수 없는 항목과 지원 여부를 알 수 없는 항목을 구분한다.
pub(super) fn recorded(value: &Value) -> &'static str
{
    match value.as_bool()
    {
        Some(true) => "가능",
        Some(false) => "미제공",
        None => "미정",
    }
}
