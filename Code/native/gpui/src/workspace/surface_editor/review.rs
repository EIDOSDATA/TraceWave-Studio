//! @brief 표면층의 저장값과 변경 후보, 개구 행 및 해석 제외 사유를 대조한다.

use super::view::area;
use super::{SurfaceEditor, label, rows, section_title, text};
use crate::workspace::stack_editor::millimeters;
use gpui::{Div, div, prelude::*};
use serde_json::Value;

/// @brief 선택지는 표시 이름, 실제 수량은 편집 표시 단위로 읽는다.
fn display(field: &Value) -> String
{
    let value = &field["value"];
    if let Some(option) = rows(&field["choices"]).iter().find(|choice| choice["value"] == *value)
    {
        return text(&option["label"]).to_owned();
    }
    match value
    {
        Value::Bool(true) => "켜짐".to_owned(),
        Value::Bool(false) => "꺼짐".to_owned(),
        Value::String(s) if !s.is_empty() =>
        {
            if let Some(unit) = field["unit"].as_str()
            {
                return format!("{s} {unit}");
            }
            s.clone()
        }
        _ => "미정".to_owned(),
    }
}

/// @brief 해석 포함을 요청한 상태와 해석기가 실행할 준비가 된 상태를 구분한다.
pub(super) fn em_status(report: &Value) -> &'static str
{
    let id = &report["record_id"];
    let status = rows(&report["em_status"]).iter()
        .find(|entry| entry["section"] == "surface" && entry["id"] == *id);
    match status.map(|entry| text(&entry["reason"]))
    {
        Some("excluded_by_user") => "사용자 설정으로 해석 제외",
        Some("unsupported_in_profile") => "현재 해석기가 지원하지 않는 표면층",
        Some(_) => "해석 제외 사유 확인 필요",
        None if id.is_null() => "선택한 표면층 없음",
        None => "해석 포함 요청 · 실행 전 물성 확인 필요",
    }
}

/// @brief 개구 수량이 미정인 칸은 원래의 '-' 문자를 유지한다.
fn opening_rows(report: &Value, prefix: &str) -> Div
{
    let openings = rows(&report["fields"]).iter().find(|field| field["key"] == "openings")
        .map_or("", |field| text(&field["value"]));
    div().w_full().flex().flex_col().gap_1()
        .child(label(format!("surface-{prefix}-count"), format!("개구 {}개 · X Y 폭 길이 (mm)", openings.lines().count())))
        .children(openings.lines().enumerate().map(|(index, line)|
        {
            label(format!("surface-{prefix}-row-{index}"), format!("{}   {line}", index + 1))
        }))
}

impl SurfaceEditor
{
    /// @brief 기존 레코드의 이름과 명시 두께, 매개변수 참조 및 출처를 보존한다.
    pub(super) fn source_summary(&self) -> Div
    {
        let report = &self.source.report;
        let mut panel = div().w_full().flex().flex_col().gap_1().child(section_title("저장한 원본"));
        let Some(id) = self.source.id else
        {
            return panel.child(label("surface-source-new", "새 표면층 · 원본 없음".to_owned()));
        };
        panel = panel.child(label("surface-source-id", id.to_string()));
        for field in rows(&report["fields"])
        {
            let key = text(&field["key"]);
            let original = &field["original"];
            if matches!(key, "name" | "kind" | "side" | "thickness" | "material_id")
            {
                panel = panel.child(label(format!("surface-old-{key}"),
                    format!("{}  {}", text(&field["label"]), display(field))));
            }
            if let Some(parameter) = original["parameter_id"].as_str()
            {
                panel = panel.child(label(format!("surface-parameter-{key}"),
                    format!("{} 매개변수 {parameter}", text(&field["label"]))));
            }
        }
        panel.child(opening_rows(report, "original"))
            .child(label("surface-original-em", em_status(report).to_owned()))
            .child(section_title("원본 출처와 사유"))
            .when(rows(&report["source_refs"]).is_empty(), |panel| panel
                .child(label("surface-no-source", "기록 없음".to_owned())))
            .children(rows(&report["source_refs"]).iter().enumerate().map(|(index, source)|
            {
                label(format!("surface-source-{index}"), source.as_str().map_or_else(|| source.to_string(), str::to_owned))
            }))
    }

    /// @brief 적용 이전에는 코어가 계산한 후보를, 이후에는 실제 게시 ID로 읽은 값을 표시한다.
    pub(super) fn comparison(&self) -> Div
    {
        let report = self.report();
        let mut panel = area().child(section_title("변경 내용"));
        let Some(review) = &self.review else
        {
            return panel;
        };
        panel = panel.child(label("surface-change-reason", format!("변경 사유  {}", review.fields.reason)));
        if review.remove
        {
            return panel.child(label("surface-remove-warning", "선택한 표면층과 모든 개구를 삭제합니다.".to_owned()));
        }
        let existing = rows(&self.source.report["fields"]);
        for field in rows(&report["fields"])
        {
            let key = text(&field["key"]);
            if key == "openings"
            {
                continue;
            }
            let old = existing.iter().find(|before| before["key"] == key);
            let title = text(&field["label"]);
            let value = display(field);
            let comparison = if let Some(old) = old
                && self.source.id.is_some() && old["value"] != field["value"]
            {
                format!("{title}  {} → {value}", display(old))
            }
            else
            {
                format!("{title}  {value}")
            };
            panel = panel.child(label(format!("surface-reviewed-{key}"), comparison));
        }
        panel.child(opening_rows(report, "reviewed"))
    }

    /// @brief 실제로 선택한 표면층 단면과 전체 적층 외면을 같은 mm 단위로 표시한다.
    pub(super) fn extent(&self) -> Div
    {
        let report = self.report();
        let stack = &report["stack_review"];
        let mut panel = area().child(section_title("단면과 해석 범위"));
        if let Some(layer) = rows(&stack["surfaces"]).iter().find(|row| row["id"] == report["record_id"])
        {
            let bounds = &layer["interval_si"];
            let lower = millimeters(&bounds[0]);
            let upper = millimeters(&bounds[1]);
            panel = panel.child(label("surface-interval", format!("표면층 Z (mm)  {lower} ~ {upper}")))
                .child(label("surface-em-status", em_status(report).to_owned()));
        }
        panel.child(label("surface-full-extent", format!("표면층 포함 외면 간 거리 (mm)  {}",
            millimeters(&stack["full_extent_si"]))))
            .child(label("surface-em-count", format!("해석 제외 총 {}건", rows(&report["em_status"]).len())))
            .child(label("surface-review-note", "표시·STEP·해석 설정은 개별 적용합니다. 전기 연결과 실제 가공 적합성은 별도 검토합니다.".to_owned()))
    }
}
