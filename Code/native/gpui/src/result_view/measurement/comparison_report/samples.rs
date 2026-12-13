//! @brief 보고서의 복소 차이, 정렬 표본 출처와 당시 생성 근거를 원문에서 표시한다.

use super::{array, comparison_conditions_panel, difference_text, measurement_context, section_title, status, table};
use gpui::{Div, Stateful, div, prelude::*, px};
use serde_json::Value;

/// @brief 미리보기 응답의 길이와 전체 보고서 표본 수를 구별해 실제 표시 범위를 반환한다.
pub(super) fn preview_page(preview: &Value) -> (&[Value], String)
{
    let points = array(&preview["points"]);
    let visible = &points[..points.len().min(super::PAGE_SIZE)];
    let total = integer(&preview["total"]);
    let range = if visible.is_empty()
    {
        format!("검토 표본 0개 · 총 {total}개")
    }
    else
    {
        format!("검토 표본 1~{}번 · 총 {total}개", visible.len())
    };
    (visible, range)
}

/// @brief 32점만 받은 1,001점 보고서와 짧은 보고서, 빈 자료의 분모와 범위를 확인한다.
#[test]
fn preview_uses_full_report_count()
{
    for (total, received, shown, label) in [
        (1001, 32, 8, "검토 표본 1~8번 · 총 1001개"),
        (3, 3, 3, "검토 표본 1~3번 · 총 3개"),
        (0, 0, 0, "검토 표본 0개 · 총 0개"),
    ]
    {
        let preview = serde_json::json!({"total":total, "points":vec![Value::Null; received]});
        let (rows, range) = preview_page(&preview);
        assert_eq!(rows.len(), shown);
        assert_eq!(range, label);
    }
}

pub(super) fn report_points(rows: &[Value], offset: usize, context: &Value) -> Div
{
    div().flex().flex_wrap().items_start().gap_3()
        .child(div().flex_1().min_w(px(320.)).child(points_table(rows, offset)))
        .when(context.is_object(), |panel| panel.child(comparison_conditions_panel()
            .child(section_title("측정 조건")).child(measurement_context(context))))
}

fn points_table(rows: &[Value], offset: usize) -> Stateful<Div>
{
    let rows = rows.iter().enumerate().map(|(index,row)|
    {
        let frequency = row["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(),|hz| format!("{:.9} GHz",hz / 1e9));
        let origins = &row["sample_origins"];
        let sides = format!("A {} · B {}",origin(&origins["left"]),origin(&origins["right"]));
        (format!("comparison-report-sample-{}",offset + index),vec![frequency,difference_text(&row["difference_ri"]),
            sides,text(&row["reason"]).to_owned()])
    }).collect();
    table("comparison-report-samples","고정 복소 차이", &["주파수","차이 B−A","표본 출처","비교 상태"],rows)
}

pub(super) fn evidence(summary: &Value) -> Div
{
    let comparison = &summary["input"]["comparison"];
    let executions = array(&summary["executions"]);
    let mut panel = div().flex().flex_col().gap_2()
        .child(status("comparison-report-ports", port_mapping(comparison)))
        .child(status("comparison-report-digest",format!("보고서 SHA-256 {}",text(&summary["record_ref"]["sha256"]))))
        .child(status("comparison-report-source-revision",format!("작성 기준 개정 {}",text(&summary["source_revision"]))));
    for (side,label) in [("left","기준 A"),("right","비교 B")]
    {
        let selected = &comparison[side];
        let record = &selected["record"];
        let source = &selected["source"];
        let id = source_label(source);
        panel = panel.child(status(format!("comparison-report-{side}-source"),
            format!("{label} 원본 {id} · SHA-256 {}",text(&selected["pin"]["dataset_sha256"]))))
            .when(!record.is_null(),|panel| panel.child(status(format!("comparison-report-{side}-record"),format!(
                "{label} 기록 {} · 생성 개정 {} · SHA-256 {}",text(&record["id"]),text(&record["revision_id"]),text(&record["sha256"])))));
    }
    let rows = executions.iter().enumerate().map(|(index,execution)|
    {
        (format!("comparison-report-receipt-{index}"),vec![(index + 1).to_string(),text(&execution["input_sha256"]).to_owned(),
            text(&execution["result_hash"]).to_owned(),text(&execution["identity_hash"]).to_owned()])
    }).collect();
    panel.child(table("comparison-report-receipts","비교 계산 영수증",&["페이지","입력 SHA-256","결과 SHA-256","엔진 식별자"],rows))
        .child(status("comparison-report-physical","제출 조건 비교 · 불확도 전파와 독립 실측 판정 미수행".to_owned()))
}

fn origin(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("interpolated") => "보간",
        Some("missing") | None => "부재",
        Some("computed") | Some("calculated") => "계산",
        Some("imported") => "가져온 표본",
        Some("measured") => "측정",
        Some("native") | Some("exact") | Some("original") => "원래 표본",
        Some(value) => value,
    }
}

pub(super) fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

pub(super) fn integer(value: &Value) -> usize
{
    value.as_u64().unwrap_or_default() as usize
}

/// @brief 설계 스윕 후보의 보고서에도 연구 ID와 사용자가 보는 후보 번호를 남긴다.
fn source_label(source: &Value) -> String
{
    if source["kind"] == "sweep" && let (Some(study), Some(index)) =
        (source["study_id"].as_str(), source["index"].as_u64())
    {
        return format!("연구 {study} · 후보 {}", index + 1);
    }
    source["dataset_id"].as_str().or(source["artifact_id"].as_str()).unwrap_or("미정").to_owned()
}

/// @brief 보고서의 고정 포트 대응은 현재 비교에서 바꾼 순서와 무관하다.
fn port_mapping(comparison: &Value) -> String
{
    let order = array(&comparison["right_port_order"]);
    let mapped = order.iter().enumerate().map(|(port, target)|
    {
        let target = target.as_u64().map_or_else(|| "미정".to_owned(), |number| (number + 1).to_string());
        format!("A {} → B {target}", port + 1)
    }).collect::<Vec<_>>();
    if mapped.is_empty()
    {
        return "당시 포트 대응 미기록".to_owned();
    }
    format!("당시 포트 대응 · {}", mapped.join(" · "))
}

#[cfg(test)]
mod tests
{
    use super::{origin, port_mapping, source_label};
    use serde_json::json;

    /// @brief 보간, 직접 표본과 미기록을 분리하고 저장한 순열과 연구 후보 순번을 한 번만 변환한다.
    #[test]
    fn evidence_uses_recorded_ports_and_sample_origins()
    {
        assert_eq!(origin(&json!("interpolated")), "보간");
        assert_eq!(origin(&json!("imported")), "가져온 표본");
        assert_eq!(origin(&json!("missing")), "부재");
        assert_eq!(port_mapping(&json!({"right_port_order":[1,0]})), "당시 포트 대응 · A 1 → B 2 · A 2 → B 1");
        assert_eq!(source_label(&json!({"kind":"sweep","study_id":"id","index":2})), "연구 id · 후보 3");
    }
}
