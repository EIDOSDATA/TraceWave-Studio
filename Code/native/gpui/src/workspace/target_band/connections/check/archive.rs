//! @brief 과거 규칙의 기대와 판정을 현재 규칙 목록과 분리해 읽기 전용으로 표시한다.

use super::{Workspace, control, evidence, label, text};
use gpui::{Context, Div, FocusHandle, Window, div, prelude::*};
use serde_json::Value;

const SIZE: usize = 8;

/// @brief 과거 검사 행과 현재 편집 목록은 독립적으로 페이지를 이동한다.
pub(super) struct Page
{
    first: usize,
    previous: FocusHandle,
    next: FocusHandle,
}

impl Page
{
    /// @brief 과거 검사에는 현재 도체 위치 이동 버튼을 만들지 않는다.
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            first: 0,
            previous: cx.focus_handle().tab_index(90).tab_stop(true),
            next: cx.focus_handle().tab_index(91).tab_stop(true),
        }
    }

    /// @brief 개정이나 범위가 바뀌면 첫 행부터 조회한다.
    pub(super) fn reset(&mut self)
    {
        self.first = 0;
    }

    /// @brief 검사 시점의 도체 이름과 판정 근거를 표시한다.
    pub(super) fn render(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let records = evidence::recorded(report);
        let count = records.len();
        if count == 0
        {
            return div().child(label("connection-check-history-empty", "기록된 기대 연결 검사 행이 없습니다.".to_owned()));
        }
        let start = self.first.min(count - 1);
        let end = (start + SIZE).min(count);
        div().flex().flex_col().gap_1()
            .child(label("connection-check-history-count", format!("당시 검사 {}~{end}번 · 총 {count}개", start + 1)))
            .child(div().flex().flex_wrap().gap_2()
                .when(start > 0, |panel| panel.child(control("connection-check-page-previous", "이전 검사 행", 90)
                    .track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.page_connection_check(true, window, cx)))))
                .when(end < count, |panel| panel.child(control("connection-check-page-next", "다음 검사 행", 91)
                    .track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.page_connection_check(false, window, cx))))))
            .children(records[start..end].iter().map(|row|
            {
                let id = text(&row["details"]["connection_id"]);
                label(format!("connection-check-history-{id}"), evidence::historical_caption(report, row))
            }))
    }
}

impl Workspace
{
    /// @brief 이동 후 사라진 버튼 대신 반대 방향 버튼에 초점을 돌린다.
    fn page_connection_check(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
            && let Some(report) = &view.verification.history.report
        {
            let count = evidence::recorded(report).len();
            let page = &mut view.verification.archive;
            if backwards
            {
                page.first = page.first.saturating_sub(SIZE);
            }
            else if page.first + SIZE < count
            {
                page.first += SIZE;
            }
            if page.first == 0
            {
                page.next.focus(window, cx);
            }
            else if page.first + SIZE >= count
            {
                page.previous.focus(window, cx);
            }
            cx.notify();
        }
    }
}
