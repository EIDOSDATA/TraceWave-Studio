//! @brief 기록 원본, 조건과 직접 표본의 차이를 접근성 표로 제공한다.

use super::{ComparisonView, Workspace, reason};
use crate::result_view::{network::scalar, table, table_with_spans};
use gpui::{Div, Stateful, div, prelude::*};
use serde_json::Value;
use crate::result_view::table::table_with_cells;

impl ComparisonView
{
    /// @brief 비교 슬롯의 생성 개정과 해시는 목록에서 마지막으로 누른 결과와 구분한다.
    pub(super) fn sources(&self) -> Stateful<Div>
    {
        let names = ["기준 A", "비교 B"];
        let ids = ["comparison-source-a", "comparison-source-b"];
        let slot_rows = self.original.iter().enumerate().map(|(index, source)|
        {
            let text = |value: &Value| value.as_str().unwrap_or("미선택").to_owned();
            let mut digest = source["pin"]["dataset_sha256"].as_str().map_or_else(|| "미선택".to_owned(), split_hash);
            let mut label = text(&source["label"]);
            if let Some(snapshot) = source["source"]["snapshot_id"].as_str()
            {
                label.push_str(&format!("\n보존 스냅샷 {snapshot}"));
            }
            if let Some(record_id) = source["record_ref"]["id"].as_str()
            {
                let revision = text(&source["record_ref"]["revision_id"]);
                label.push_str(&format!("\n측정 기록 {record_id}\n기록 생성 개정 {revision}"));
                if let Some(hash) = source["record_ref"]["sha256"].as_str()
                {
                    digest.push_str(&format!("\n기록\n{}", split_hash(hash)));
                }
            }
            (ids[index].to_owned(), vec![names[index].to_owned(), label,
                text(&source["source_revision"]["id"]), digest])
        }).collect();
        let hash_column = if self.has_record()
        {
            "고정 SHA-256"
        }
        else
        {
            "자료 SHA-256"
        };
        table_with_spans("comparison-source-table", "고정 비교 원본",
            &["자료", "원본 이름", "입력 개정", hash_column], &[1, 3, 3, 3], slot_rows)
    }
}

fn split_hash(hash: &str) -> String
{
    hash.as_bytes().chunks(16).filter_map(|part| std::str::from_utf8(part).ok()).collect::<Vec<_>>().join("\n")
}

pub(in crate::result_view) fn conditions(rows: &[Value]) -> Div
{
    let items = rows.iter().map(|row|
    {
        let field = row["field"].as_str().unwrap_or_default();
        let text = |key: &str| row[key].as_str().unwrap_or("미정").to_owned();
        let state = match row["difference"].as_str()
        {
            Some("equal") => "일치",
            Some("different") => "다름",
            Some("one_unknown") => "한쪽 미정",
            _ => "양쪽 미정",
        };
        (format!("comparison-condition-{field}"), vec![text("label"), text("left_display"), text("right_display"), state.to_owned()])
    }).collect();
    div().child(table("comparison-condition-table", "두 원본의 기록 조건", &["조건", "기준 A", "비교 B", "상태"], items))
}

/// @brief 지수와 허수 단위가 끊기지 않도록 복소 차이와 상태 열에 더 넓은 폭을 배정한다.
pub(super) fn difference_table(
    view: &ComparisonView, rows: &[Value], unit: &str, cx: &gpui::Context<Workspace>,
) -> Stateful<Div>
{
    let items = rows.iter().enumerate().map(|(position, row)|
    {
        let delta = difference_text(&row["difference_ri"]);
        let explanation = reason(row);
        let frequency = row["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(),
            |frequency| format!("{:.9} GHz", frequency / 1e9));
        let index = row["left_index"].as_u64().unwrap_or_default();
        let shown = view.pages.trace.get(position).map_or([None; 2], |point| point.magnitude);
        let [left, right] = shown.map(|value|
            value.map_or_else(|| "미정".to_owned(), |number| format!("{} {unit}", scalar(number)).trim_end().to_owned()));
        (format!("comparison-sample-{index}"), vec![frequency, left, right, delta, explanation])
    }).collect();
    table_with_cells("comparison-difference-table", "두 원본의 복소 차이",
        &["주파수", "기준 A 크기", "비교 B 크기", "차이 B−A", "표본 상태"], &[2, 2, 2, 3, 3], items,
        |_, row| row, |index, _, cell| view.sample_cell(cell, index, cx))
        .text_size(gpui::px(12.5))
}

pub(in crate::result_view) fn difference_text(pair: &Value) -> String
{
    match (pair[0].as_f64(), pair[1].as_f64())
    {
        (Some(real), Some(imaginary)) => format!("{real:.8e} {imaginary:+.8e}j"),
        _ => "미정".to_owned(),
    }
}
