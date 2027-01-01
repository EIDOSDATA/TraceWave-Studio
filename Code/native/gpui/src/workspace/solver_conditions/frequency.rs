//! @brief 같은 해석 조건에서 저장 대역, 등간격 개수와 명시 직접 표본을 읽는다.

use super::{HistoricalComparison, TargetComparison, Workspace, condition_card, control, label, rows, shown, table_with_spans};
use crate::workspace::scroll_focus;
use gpui::{Context, Div, FocusHandle, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;

mod samples;

const PAGE: usize = 12;

pub(super) struct FrequencyView
{
    cursor: samples::Cursor,
    entries: samples::RowFocus,
    previous: FocusHandle,
    next: FocusHandle,
    anchor: ScrollAnchor,
    _scroll: [Subscription; 2],
}

impl FrequencyView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let previous = cx.focus_handle().tab_index(44).tab_stop(true);
        let next = cx.focus_handle().tab_index(45).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = [scroll_focus(&previous, &anchor, window, cx), scroll_focus(&next, &anchor, window, cx)];
        Self
        {
            cursor: samples::Cursor::new(0),
            entries: samples::RowFocus::new(scroll, cx),
            previous,
            next,
            anchor,
            _scroll: reveal,
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.cursor = samples::Cursor::new(0);
        self.entries.clear();
    }

    /// @brief 다른 탭에서 되돌아오면 원래 표본만 유지하고 지난 표의 요청은 무효화한다.
    pub(super) fn leave(&mut self)
    {
        self.cursor = self.cursor.renew();
        self.entries.clear();
    }

    pub(super) fn render(&self, condition: &Value, target: &TargetComparison, history: &HistoricalComparison,
        cx: &mut Context<Workspace>) -> Div
    {
        let band = &condition["settings"]["frequency_hz"];
        let pane = condition_card(condition);
        if let Some(comparison) = target.render(cx)
        {
            return pane.child(comparison);
        }
        if !band.is_object()
        {
            return pane.child(label("solver-frequency-unset", "저장된 주파수 대역이 없습니다.".to_owned()));
        }
        let points = rows(&band["points"]);
        let method = if points.is_empty() { "등간격" } else { "명시 직접 표본" };
        let data = vec![
            ("solver-frequency-start".to_owned(), vec!["시작 주파수".to_owned(), shown(&band["start"], "Hz"), ghz(&band["start"])]),
            ("solver-frequency-stop".to_owned(), vec!["끝 주파수".to_owned(), shown(&band["stop"], "Hz"), ghz(&band["stop"])]),
            ("solver-frequency-count".to_owned(), vec!["결과 표본 수".to_owned(), shown(&band["count"], "개"), String::new()]),
            ("solver-frequency-kind".to_owned(), vec!["표본 방식".to_owned(), method.to_owned(), String::new()]),
        ];
        pane.child(table_with_spans("solver-frequency-band", "저장 주파수 대역", &["항목", "저장 값", "GHz"], &[3, 3, 2], data))
            .child(div().flex().flex_wrap().gap_2().child(target.open_button(cx)).child(history.open_button(cx)))
            .when(!points.is_empty(), |pane| pane.child(self.samples(condition, points, cx)))
    }
}

/// @brief 저장 대역과 출처 대역을 같은 단위로 읽고 비교 상태를 표에 넣는다.
pub(super) fn band_comparison_rows(prefix: &str, current: &Value, source: &Value, comparison: &Value) -> Vec<(String, Vec<String>)>
{
    let method = |band: &Value| {
        if band["recorded_only"] == true { "봉인 표본" } else if band["points"].is_array() { "명시 직접 표본" } else { "등간격" }
    };
    [
        ("start", "시작 주파수", shown(&current["start"], "Hz"), shown(&source["start"], "Hz")),
        ("stop", "끝 주파수", shown(&current["stop"], "Hz"), shown(&source["stop"], "Hz")),
        ("count", "표본 수", shown(&current["count"], "개"), shown(&source["count"], "개")),
        ("method", "표본 방식", method(current).to_owned(), method(source).to_owned()),
    ].into_iter().map(|(key, title, current, source)| {
        let change = match comparison[key].as_bool()
        {
            Some(true) => "변경",
            Some(false) => "같음",
            None => "미정",
        };
        (format!("{prefix}-{key}"), vec![title.to_owned(), current, source, change.to_owned()])
    }).collect()
}

pub(super) fn first_difference(comparison: &Value, source: &str) -> Option<String>
{
    let difference = &comparison["first_point_difference"];
    difference.is_object().then(|| {
        let point = |value: &Value| if value.is_null() { "없음".to_owned() } else { shown(value, "Hz") };
        format!("명시 목록에서 달라진 위치 {} · 처음 {}번 · 현재 {} · {source} {}",
            shown(&comparison["changed_points"], "개"), shown(&difference["position"], ""),
            point(&difference["current"]), point(&difference["candidate"]))
    })
}

/// @brief 표시용 GHz 변환은 옆 열의 Hz 원문에 영향을 주지 않는다.
fn ghz(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(), |hz| format!("{:.9}", hz / 1e9).trim_end_matches('0').trim_end_matches('.').to_owned())
}
