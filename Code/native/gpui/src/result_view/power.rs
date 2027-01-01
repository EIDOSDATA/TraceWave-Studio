//! @brief 봉인한 관측의 전력과 효율을 표시하고 원본 파일과 계산 조건을 분리한다.

mod rows;
mod selection;
#[cfg(test)]
mod tests;

use gpui::{Context, Div, FocusHandle, FontWeight, Pixels, Role, ScrollHandle, Stateful, Window, div, prelude::*, px, rems, rgb};
use serde_json::Value;

use super::network::impedance;
use super::{ResultView, array, source_conditions, status, table_with_cells, warnings, workbench};
use crate::workspace::{FocusTarget, Workspace, section_title};
use rows::{component_rows, efficiency_rows};

/// @brief 두 표의 열을 맞추고 수용 전력 대비 잔차와 반사 전력의 근거가 함께 보일 폭을 둔다.
const COLUMN_SPANS: &[u16] = &[11, 11, 10, 7];

/// @brief 원본 전환 시 관측 선택 또는 미기록 안내로 이동하고 표별로 독립적인 초점을 제공한다.
pub(super) struct PowerView
{
    failure: Option<selection::Failure>,
    pub(super) observation_id: uuid::Uuid,
    viewport: ScrollHandle,
    entry: FocusTarget,
    table_focus: FocusTarget,
    efficiency_focus: FocusTarget,
}

impl PowerView
{
    /// @brief 작업대의 실제 스크롤 영역에 맞춰 초점을 이동한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            failure: None,
            observation_id: uuid::Uuid::new_v4(),
            viewport: scroll.clone(),
            entry: FocusTarget::new(32, window, cx),
            table_focus: FocusTarget::new(35, window, cx),
            efficiency_focus: FocusTarget::new(36, window, cx),
        }
    }

    /// @brief 원본 오류로 표를 표시할 수 없으면 사라진 단추에 초점을 주지 않는다.
    pub(super) fn focus_handle(&self, view: &ResultView) -> Option<FocusHandle>
    {
        (view.detail.is_object() && view.error.is_none()).then(|| self.entry.handle())
    }

    /// @brief 자료 전체의 해시와 해당 주파수의 NF2FF 원본 해시를 서로 다른 속성으로 둔다.
    pub(super) fn properties(&self, view: &ResultView) -> Div
    {
        let detail = &view.detail;
        let panel = div().min_w_0().flex().flex_col().gap_2()
            .child(source_conditions("power", detail, view.source_identity(), reference(&detail["descriptor"]))
                .w_full().border_0().bg(rgb(0xffffff)));
        if self.failure.is_some()
        {
            return panel;
        }
        let Ok(Some((sample, hz))) = observation(detail, &view.metrics, view.frequency) else
        {
            return panel;
        };
        panel.child(div().min_w_0().flex().flex_col().gap_1().px_2()
            .child(section_title("방사 기록").text_sm().font_weight(FontWeight::SEMIBOLD))
            .child(status("power-selected-frequency", format!("선택 관측 {:.9} GHz", hz / 1e9)))
            .children(array(&sample["source_refs"]).iter().enumerate().map(|(index, source)|
            {
                div().min_w_0().flex().flex_col().gap_1()
                    .when_some(source["sha256"].as_str(), |panel, digest|
                    {
                        panel.child(status(format!("power-raw-digest-{index}"), format!("방사 원본 SHA-256 {digest}")))
                    })
                    .when_some(source["uri"].as_str(), |panel, uri|
                    {
                        panel.child(status(format!("power-raw-file-{index}"), format!("원본 {uri}")))
                    })
            })))
    }

    /// @brief 동일 원본으로 확인한 관측만 표시하고 포트 전용 자료는 미기록으로 남긴다.
    pub(super) fn render(&self, view: &ResultView, cx: &mut Context<Workspace>) -> Div
    {
        let metrics = &view.metrics;
        let main = div().min_w_0().w_full().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c));
        if let Some(failure) = &self.failure
        {
            return main.child(self.recovery(view, failure, cx));
        }
        if view.error.is_some() && metrics.is_null()
        {
            return main;
        }
        let entry = div().id("result-power-observation").accessibility_id("result-power-observation")
            .role(Role::Group).border_1().border_color(rgb(0xffffff)).p_1()
            .focus(|style| style.border_color(rgb(0x1464ce)));
        let (sample, hz) = match observation(&view.detail, metrics, view.frequency)
        {
            Ok(Some(record)) => record,
            Ok(None) =>
            {
                return main.child(self.entry.track(entry.aria_label("전력과 효율 미기록")
                    .child(super::empty::recording_status("result-power-state", "전력과 효율 미기록"))))
                    .child(warnings(metrics));
            }
            Err(reason) =>
            {
                return main.child(self.entry.track(entry.role(Role::Alert).aria_label(reason).child(reason)));
            }
        };
        let count = array(&metrics["rows"]).len();
        let caption = format!("기록 {}번 · 총 {count}개 · {:.9} GHz", view.frequency + 1, hz / 1e9);
        main.child(self.entry.track(entry.aria_label(caption)
                .child(view.frequency_controls(count, hz, cx))
                .child(status("result-power-sample-count", format!("관측 {}번 · 총 {count}개 · 기록 주파수만 표시", view.frequency + 1)))))
            .child(self.components_table(metrics, sample, hz))
            .when(sample["power_order_status"] == "requires_review", |panel|
            {
                panel.child(div().id("result-power-review").accessibility_id("result-power-review").role(Role::Status)
                    .aria_label("전력 순서와 효율 검토 필요").p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x884403))
                    .child("전력 순서와 효율을 확인하십시오. 음수와 100%를 넘는 값도 그대로 표시합니다."))
            })
            .child(self.efficiency_table(metrics, sample, hz))
            .children(array(&sample["reasons"]).iter().filter_map(Value::as_str).enumerate()
                .map(|(index, text)| status(format!("result-power-reason-{index}"), text.to_owned())))
            .child(warnings(metrics))
    }

    /// @brief 전력 성분별 원자료와 계산 근거를 따로 읽고 미기록 손실과 잔차를 구분한다.
    fn components_table(&self, metrics: &Value, sample: &Value, hz: f64) -> Div
    {
        let compact = compact_table(self.viewport.bounds().size.height);
        self.table_focus.track(div().id("result-power-focus").accessibility_id("result-power-focus").role(Role::Group)
            .aria_label("관측 주파수의 전력 성분").border_1().border_color(rgb(0xffffff))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .min_w_0().flex().flex_col().gap_1().when(compact, |panel| panel.gap_0())
            .child(section_title("전력 성분").text_sm().font_weight(FontWeight::SEMIBOLD)
                .when(compact, |title| title.line_height(rems(17. / 16.))))
            .child(power_table("result-power-table", "전력 성분 표", &["성분", "기록 값", "기록 근거", "상태"],
                component_rows(metrics, sample, hz), compact)))
    }

    /// @brief 효율은 선택 표본의 원래 분모와 백분율 표현 상태를 함께 표시한다.
    fn efficiency_table(&self, metrics: &Value, sample: &Value, hz: f64) -> Div
    {
        let compact = compact_table(self.viewport.bounds().size.height);
        self.efficiency_focus.track(div().id("result-efficiency-focus").accessibility_id("result-efficiency-focus").role(Role::Group)
            .aria_label("관측 주파수의 효율과 지향성").border_1().border_color(rgb(0xffffff))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .min_w_0().flex().flex_col().gap_1().when(compact, |panel| panel.gap_0())
            .child(section_title("효율과 방사 지표").text_sm().font_weight(FontWeight::SEMIBOLD)
                .when(compact, |title| title.line_height(rems(17. / 16.))))
            .child(power_table("result-efficiency-table", "효율과 방사 지표 표", &["성분", "기록 값", "분모", "상태"],
                efficiency_rows(metrics, sample, hz), compact)))
    }
}

/// @brief 표 전체가 본문보다 높아지는 작은 창에서만 행 간격을 줄인다.
fn compact_table(height: Pixels) -> bool
{
    height < px(380.)
}

/// @brief 글자 크기와 열 비율, 단위 및 접근성 이름을 유지하며 각 칸의 위아래 여백을 좁힌다.
fn power_table(
    id: &'static str, title: &'static str, headers: &[&'static str], rows: Vec<(String, Vec<String>)>, compact: bool,
) -> Stateful<Div>
{
    table_with_cells(id, title, headers, COLUMN_SPANS, rows,
        |_, row| row, |_, _, cell| cell.when(compact, |cell| cell.my(rems(-3. / 16.))))
        .when(compact, |table| table.line_height(rems(17. / 16.)))
}

/// @brief 표본이 없는 결과와 다른 원본의 응답 또는 유효하지 않은 선택을 구별한다.
fn observation<'a>(detail: &Value, metrics: &'a Value, index: usize) -> Result<Option<(&'a Value, f64)>, &'static str>
{
    if !workbench::same_result(detail, metrics)
    {
        return Err("선택한 원본과 전력 기록의 봉인 정보가 다릅니다. 결과를 다시 선택하십시오.");
    }
    if metrics["status"] == "unavailable"
    {
        return Ok(None);
    }
    let sample = array(&metrics["rows"]).get(index).ok_or("선택한 전력 관측을 찾을 수 없습니다.")?;
    let hz = sample["frequency_hz"].as_f64().filter(|hz| hz.is_finite() && *hz > 0.)
        .ok_or("선택한 전력 관측의 주파수를 확인할 수 없습니다.")?;
    Ok(Some((sample, hz)))
}

/// @brief 주파수 의존 기준은 고정값으로 단정하지 않고 주파수별 원본 기록으로 안내한다.
pub(super) fn reference(descriptor: &Value) -> String
{
    if descriptor["z0_frequency_dependent"] == true
    {
        return "포트별 Z0 · 주파수별 회로망 기록".to_owned();
    }
    let names = array(&descriptor["port_names"]);
    let values = array(&descriptor["z0_ohm"]);
    let ports = names.iter().enumerate().filter_map(|(index, name)|
    {
        let name = name.as_str()?;
        Some(format!("{name} (Z0 {})", impedance(values.get(index).unwrap_or(&Value::Null))))
    }).collect::<Vec<_>>();
    if ports.is_empty()
    {
        return "포트와 Z0 미기록".to_owned();
    }
    format!("포트 {}", ports.join(" · "))
}
