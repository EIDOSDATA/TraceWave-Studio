//! @brief 기판 평면, 외부 물체의 사용 범위, 미정 항목과 실제 검토한 입력을 함께 표시한다.

use super::draft::caption;
use super::model::{KEYS, Review, field};
use super::{InstallationEditor, label, section_title};
use crate::board_scene::LayerVisibility;
use gpui::{Div, Role, Stateful, canvas, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 누락 목록은 코어의 판정만 사용하고 알려진 조건의 제목으로 읽어 준다.
pub(super) fn missing(report: &Value, key: &str) -> String
{
    let labels = report[key].as_array().into_iter().flatten()
        .filter_map(Value::as_str).map(|key| caption(report, key)).collect::<Vec<_>>();
    if labels.is_empty()
    {
        return "없음".to_owned();
    }
    labels.join(", ")
}

/// @brief 미정과 수치 영을 구분하고 원문은 입력된 그대로 표시한다.
fn display(report: &Value, key: &str) -> String
{
    let value = field(report, key).map_or(&report["name"], |row| &row["value"]);
    if let Some(number) = value["number"].as_number()
    {
        return number.to_string();
    }
    match value.as_str()
    {
        Some(text) if key == "name" => text.to_owned(),
        Some(text) => super::condition_text(text),
        None => "미정".to_owned(),
    }
}

/// @brief 표시·STEP 출력 설정과 해석 제외의 원인을 구분한다.
pub(super) fn part_status(selection: &Value, part: &Value) -> String
{
    let name = part["name"].as_str().unwrap_or("외부 물체");
    let flag = |key: &str|
    {
        if part[key] == true
        {
            return "포함";
        }
        "제외"
    };
    let excluded = selection["em_status"].as_array().into_iter().flatten()
        .find(|row| row["section"] == "part" && row["id"] == part["id"]);
    let em = match excluded.and_then(|row| row["reason"].as_str())
    {
        Some("unsupported_in_profile") => "제외 (미지원)",
        Some("excluded_by_user") => "제외 (사용자 설정)",
        Some(_) => "제외",
        None => flag("include_in_em"),
    };
    format!("{name} · 표시 {} · STEP {} · 해석 {em}", flag("visible"), flag("include_in_export"))
}

impl InstallationEditor
{
    /// @brief 저장한 값과 코어가 확인한 값을 비교하고 변경된 항목만 강조한다.
    pub(super) fn comparison(&self, review: &Review, narrow: bool, target: Option<Stateful<Div>>) -> Div
    {
        let title = if self.applied.is_some()
        {
            "적용한 설치 조건"
        }
        else
        {
            "설치 조건 변경 검토"
        };
        let order = review.comparison_keys(&self.source, narrow);
        let inline = target.is_some();
        let heading = if narrow && !inline
        {
            format!("{title} · {}", self.source.fields.values["name"])
        }
        else
        {
            title.to_owned()
        };
        let reason = review.reason_position(&self.source, inline);
        let row = |key: &str|
        {
            let before = display(&self.source.report, key);
            let after = display(&review.report, key);
            let name = caption(&review.report, key);
            let changed = before != after;
            let text = if changed
            {
                format!("{name}  {before} → {after}")
            }
            else
            {
                format!("{name}  {after}")
            };
            label(format!("installation-reviewed-{key}"), text).w_full().px_2()
                .when(!inline, |row| row.py_2())
                .when(changed, |row| row.bg(rgb(0xe3f0fb)).text_color(rgb(0x124778)))
        };
        div().w_full().flex().flex_col().gap_2().when(inline, |table| table.gap_1())
            .child(section_title(heading))
            .children(target)
            .children(order[..reason].iter().copied().map(row))
            .child(label("installation-reviewed-reason", format!("변경 사유  {}", review.fields.reason)))
            .children(order[reason..].iter().copied().map(row))
    }

    /// @brief 온습도 대조의 누락을 설치 조건 전체의 미정 목록과 구분한다.
    pub(super) fn diagnosis(&self) -> Div
    {
        let report = self.review.as_ref().map_or(&self.source.report, |review| &review.report);
        let title = if self.review.is_some()
        {
            "검토한 조건"
        }
        else
        {
            "저장한 조건"
        };
        let climate = format!("온습도 대조에 필요한 미정 입력  {}", missing(report, "missing_required"));
        div().w_full().flex().flex_col().gap_2()
            .child(section_title(title))
            .child(label("installation-missing", format!("전체 미정 항목  {}", missing(report, "missing"))))
            .child(div().id("installation-required").accessibility_id("installation-required")
                .role(Role::Status).aria_label(climate.clone()).text_sm().p_2()
                .text_color(rgb(0x744411)).bg(rgb(0xfff5e3)).child(climate))
            .child(label("installation-warning",
                "실제 제작·측정 조건은 미확정입니다. 입력값은 해석 물성이나 물체 배치를 바꾸지 않습니다.".to_owned()))
    }

    /// @brief 저장 기판은 기존 설계의 좌표로 그린다. 외부 물체는 배치 검증 없이 기판에 합성하지 않는다.
    pub(super) fn board(&self) -> Div
    {
        let drawing = self.drawing.clone();
        let description = format!("저장 기판의 XY 평면 · 도형 {}개", drawing.shape_count);
        let selection = &self.source.selection;
        let parts = selection["parts"].as_array().map_or(&[][..], Vec::as_slice);
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("저장 기판 · XY 평면"))
            .child(div().id("installation-board").accessibility_id("installation-board")
                .role(Role::Image).aria_label(description).w_full().h(px(180.)).overflow_hidden()
                .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xf5f8fc))
                .child(canvas(|_, _, _| (), move |bounds, _, window, _|
                {
                    drawing.paint(window, &drawing.projection(bounds, 1.0), None, &LayerVisibility::default());
                }).size_full()))
            .children(self.drawing.omissions.iter().enumerate()
                .map(|(index, reason)| label(format!("installation-omission-{index}"), reason.clone())))
            .child(section_title("선택한 시나리오의 외부 물체"))
            .when(parts.is_empty(), |panel| panel.child(label("installation-no-parts", "등록된 물체 없음".to_owned())))
            .children(parts.iter().enumerate().map(|(index, part)|
                label(format!("installation-part-{index}"), part_status(selection, part))))
            .when(!parts.is_empty(), |panel| panel.child(label("installation-contact", "접촉·간극 미평가".to_owned())))
    }

    /// @brief 시나리오와 개별 조건에 남은 출처를 각각 보존한 순서대로 보여 준다.
    pub(super) fn sources(&self) -> Div
    {
        let report = &self.source.report;
        let mut panel = div().w_full().flex().flex_col().gap_1().child(section_title("저장한 출처와 사유"));
        let mut empty = true;
        for key in KEYS
        {
            let (entry, name) = match field(report, key)
            {
                Some(row) => (row, caption(report, key)),
                None => (report, "시나리오".to_owned()),
            };
            for (index, source) in entry["source_refs"].as_array().into_iter().flatten().enumerate()
            {
                empty = false;
                let text = source.as_str().map_or_else(|| source.to_string(), str::to_owned);
                panel = panel.child(label(format!("installation-source-{key}-{index}"), format!("{name} · {text}")));
            }
        }
        if empty
        {
            panel = panel.child(label("installation-source-empty", "기록 없음".to_owned()));
        }
        panel
    }
}
