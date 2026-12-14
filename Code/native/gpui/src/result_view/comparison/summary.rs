//! @brief 두 슬롯의 실제 기준면과 페이지별 비교 가능한 표본 수를 속성에 표시한다.

use super::{ComparisonView, array};
use crate::result_view::status;
use crate::workspace::section_title;
use gpui::{Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 공통 주파수 수와 기준까지 일치해 차이를 구할 수 있는 수를 구분한다.
pub(super) fn counts(rows: &[Value]) -> [usize; 2]
{
    let common = rows.iter().filter(|row| row["right_index"].is_u64()).count();
    let comparable = rows.iter().filter(|row| row["status"] == "comparable").count();
    [common, comparable]
}

/// @brief 어느 한쪽이라도 미정인 조건을 일치 또는 불일치로 단정하지 않는다.
pub(super) fn condition_counts(rows: &[Value]) -> [usize; 3]
{
    let changed = rows.iter().filter(|row| row["difference"] == "different").count();
    let equal = rows.iter().filter(|row| row["difference"] == "equal").count();
    let unknown = rows.len() - changed - equal;
    [changed, equal, unknown]
}

/// @brief 표시 자릿수나 배열 요약 때문에 두 셀이 같아 보여도 원본의 차이를 누락하지 않는다.
pub(super) fn same_display_differences(rows: &[Value]) -> Vec<&str>
{
    rows.iter().filter(|row|
    {
        row["difference"] == "different" && row["left_display"].is_string()
            && row["left_display"] == row["right_display"]
    }).filter_map(|row| row["label"].as_str()).collect()
}

/// @brief 채널에 적용한 오른쪽 포트 순열 그대로 입력·출력 기준면을 읽는다.
pub(super) fn reference(descriptor: &Value, channel: [usize; 2]) -> String
{
    let port = |index: usize|
    {
        let name = descriptor["port_names"][index].as_str().unwrap_or("이름 미정");
        let plane = descriptor["reference_planes"][index].as_str().unwrap_or("기준면 미정");
        format!("{} · {name} ({plane})", index + 1)
    };
    let [row, column] = channel;
    if row == column
    {
        return format!("포트 {}", port(row));
    }
    format!("출력 {}\n입력 {}", port(row), port(column))
}

impl ComparisonView
{
    /// @brief 목록의 예비 선택이 바뀌어도 A와 B의 비교 근거를 바꾸지 않는다.
    pub(in crate::result_view) fn properties(&self) -> Div
    {
        if let Some(panel) = self.installation_properties()
        {
            return panel;
        }
        let title = if self.has_record()
        {
            "측정 조건"
        }
        else
        {
            "비교 조건"
        };
        let mut panel = comparison_conditions_panel().w_full().border_0().bg(rgb(0xffffff))
            .child(section_title(title))
            .child(status("comparison-scope", "A와 B의 고정 원본을 유지합니다.".to_owned()));
        if self.curves.inspecting && let Some(curve) = self.curve_properties()
        {
            panel = panel.child(curve);
        }
        for (slot, side) in ["A", "B"].into_iter().enumerate()
        {
            let detail = &self.original[slot];
            let label = detail["label"].as_str().unwrap_or("미선택");
            panel = panel.child(status(format!("comparison-held-{slot}"), format!("{side} · {label}"))
                .p_2().bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)));
            if detail.is_object() && !self.order.is_empty()
            {
                let channel = if slot == 0
                {
                    self.channel
                }
                else
                {
                    self.channel.map(|index| self.order[index])
                };
                panel = panel.child(status(format!("comparison-plane-{slot}"), reference(&detail["descriptor"], channel)));
            }
        }
        if self.pages.failure.is_some() && self.pages.page.is_object()
        {
            panel = panel.child(status("comparison-stale", "조회 실패\n마지막 확인 자료".to_owned())
                .p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)));
        }
        if self.pages.page.is_object() && self.pages.conditions
        {
            let rows = array(&self.pages.page["items"]);
            let [changed, equal, unknown] = condition_counts(rows);
            panel = panel.child(status("comparison-conditions-summary",
                format!("이 페이지 {}건\n다름 {changed}건 · 일치 {equal}건\n미정 포함 {unknown}건", rows.len())));
            let fields = same_display_differences(rows);
            if !fields.is_empty()
            {
                let text = format!("{}\n표시값은 같지만 원본 조건이 다릅니다.", fields.join(" · "));
                panel = panel.child(status("comparison-summary-difference", text)
                    .p_2().bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)));
            }
            if self.has_record()
            {
                panel = panel.child(status("comparison-conditions-acceptance", "실측 일치 판정 보류".to_owned())
                    .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)));
            }
        }
        if self.pages.page.is_object() && !self.pages.conditions
        {
            let rows = array(&self.pages.page["points"]);
            let [common, comparable] = counts(rows);
            let text = if self.pages.page["math_comparability"]["status"] == "not_comparable"
            {
                "회로망 비교 조건 불일치"
            }
            else
            {
                frequency_label(rows)
            };
            panel = panel.child(status("comparison-math", text.to_owned()))
                .child(status("comparison-common", format!("이 페이지 {}개 중 공통 주파수 {common}개", rows.len())))
                .child(status("comparison-comparable", format!("{}개 중 복소 차이 계산 가능 {comparable}개", rows.len())))
                .child(status("comparison-missing", format!("B 미기록 주파수 {}개", rows.len() - common)));
        }
        let context = &self.pages.page["measurement_context"];
        if context.is_object()
        {
            panel = panel.child(measurement_context(context));
        }
        else if !self.has_record()
        {
            panel = panel.child(status("comparison-physics", "독립 물리 비교 검증 미확립".to_owned()));
        }
        if !self.curves.inspecting && let Some(curve) = self.curve_properties()
        {
            panel = panel.child(curve);
        }
        div().min_w_0().child(panel)
    }
}

pub(in crate::result_view) fn comparison_conditions_panel() -> gpui::Stateful<Div>
{
    div().id("comparison-summary").accessibility_id("comparison-summary").role(Role::Group)
        .aria_label("고정 원본 비교 조건").w(px(234.)).max_w_full().flex_none().flex().flex_col().gap_2().p_2()
        .bg(rgb(0xf8fafc)).border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3))
}

/// @brief 비교의 실제 고정 기록과 보고서에 함께 보존된 측정 조건을 표시한다.
pub(in crate::result_view) fn measurement_context(context: &Value) -> Div
{
    let mut panel = div().flex().flex_col().gap_2();
    for (side, label) in [("left", "기준 A"), ("right", "비교 B")]
    {
        let source = &context[side];
        let summary = &source["summary"];
        if source["record"].is_null()
        {
            panel = panel.child(status(format!("comparison-{side}-specimen"), format!("{label} · 측정 기록 미지정")));
            continue;
        }
        let field = |key: &str| summary[key].as_str().unwrap_or("미정");
        let class = match summary["data_class"].as_str()
        {
            Some("synthetic_fixture") => "합성 검증 자료",
            Some("measurement") => "사용자 제출 측정",
            _ => "자료 분류 미정",
        };
        panel = panel.child(status(format!("comparison-{side}-specimen"), format!("{label} · 시료 {} · {class}", field("specimen"))))
            .child(status(format!("comparison-{side}-calibration"), format!("교정 {} · 기준면 {}", field("calibration"), field("reference_planes"))))
            .child(status(format!("comparison-{side}-uncertainty"), format!("불확도 {}", field("uncertainty"))))
            .when(summary["context_status"] == "incompatible_scope", |view|
            {
                view.child(status(format!("comparison-{side}-scope"), "교정 범위 또는 기준면 차이".to_owned()))
            });
    }
    panel.when(context["physical_acceptance"] == "not_established", |view|
    {
        view.child(status("comparison-measurement-acceptance", "실측 일치 판정 보류".to_owned())
            .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)))
    }).when(context["uncertainty_propagation"] == "not_performed", |view|
    {
        view.child(status("comparison-measurement-uncertainty", "불확도 전파 미수행".to_owned()))
    })
}

/// @brief 주파수 축이 정확히 일치해도 파생 원본의 계산 이력에 있는 RI 보간을 구분한다.
fn frequency_label(rows: &[Value]) -> &'static str
{
    if rows.iter().any(|row|
    {
        let origin = &row["sample_origins"];
        origin["left"] == "interpolated" || origin["right"] == "interpolated"
    })
    {
        return "같은 주파수 비교 · 보간 표본 포함";
    }
    if rows.iter().any(|row|
    {
        let origin = &row["sample_origins"];
        origin["left"] == "derived" || origin["right"] == "derived"
    })
    {
        return "같은 주파수 비교 · 파생 표본 포함";
    }
    "같은 주파수의 직접 표본 비교"
}

#[cfg(test)]
mod tests
{
    use super::frequency_label;
    use serde_json::json;

    /// @brief 한쪽의 계보에 보간이 있으면 공통 주파수로 읽어도 직접 표본으로 표시하지 않는다.
    #[test]
    fn matched_frequency_retains_interpolation_provenance()
    {
        let mut rows = [json!({"sample_origins":{"left":"imported","right":"measured"}})];
        assert!(frequency_label(&rows).contains("직접"));
        for key in ["left", "right"]
        {
            rows[0]["sample_origins"][key] = json!("interpolated");
            assert!(frequency_label(&rows).contains("보간"));
            rows[0]["sample_origins"][key] = json!("derived");
            assert!(frequency_label(&rows).contains("파생"));
            rows[0]["sample_origins"][key] = json!("imported");
        }
    }
}
