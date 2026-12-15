//! @brief 긴 조건표의 시작과 끝을 오가고 마지막 성공 자료 앞에서 실패한 조회를 복구한다.

use super::{ComparisonView, Workspace};
use crate::result_view::status;
use crate::workspace::named_control;
use gpui::{Context, Div, Role, div, prelude::*, rgb};

impl ComparisonView
{
    /// @brief 원본을 다시 확인하기 전까지 이전 표가 현재 결과로 보이지 않게 한다.
    pub(super) fn recovery(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let (request, message) = self.pages.failure.as_ref()?;
        let request = *request;
        let start = request.offset + 1;
        let title = format!("{start}번부터 다시 조회");
        let button = named_control("comparison-retry", title, 102);
        let button = self.page_command(button, cx, move |view, project|
        {
            let comparison = &mut view.comparison;
            Some(comparison.read(project, comparison.pages.conditions, request))
        });
        let mut text = format!("{start}번부터 읽지 못했습니다. 고정한 원본을 확인한 뒤 다시 조회하세요.");
        if self.pages.page.is_object()
        {
            text.push_str(" 아래는 마지막으로 확인한 자료입니다.");
        }
        text.push_str(&format!("\n{message}"));
        let alert = div().id("comparison-error").accessibility_id("comparison-error").role(Role::Alert)
            .aria_label(text.clone()).text_color(rgb(0x91251e)).child(text);
        Some(div().flex().flex_col().items_start().gap_1().p_2().bg(rgb(0xffefed))
            .child(self.retry.track_section(button)).child(alert))
    }

    /// @brief 첫 쪽과 마지막 쪽에서는 이동할 수 있는 방향만 노출한다.
    pub(super) fn page_controls(&self, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let offset = self.pages.page["offset"].as_u64().unwrap_or_default() as usize;
        let total = self.pages.page["total"].as_u64().unwrap_or_default();
        let range = if count == 0
        {
            format!("표시 0건 · 총 {total}건")
        }
        else if count == 1
        {
            format!("{}번 · 총 {total}건", offset + 1)
        }
        else
        {
            format!("{}~{}번 · 총 {total}건", offset + 1, offset + count)
        };
        let label = status("comparison-range", range).border_1().border_color(rgb(0xffffff))
            .focus(|style| style.border_color(rgb(0x1464ce)));
        let mut line = div().id("comparison-page-controls").flex().flex_wrap().items_center().gap_2()
            .child(self.range.track_section(label));
        let choices = [
            ("comparison-page-prev", "이전 쪽"), ("comparison-page-next", "다음 쪽"),
            ("comparison-page-first", "첫 쪽"), ("comparison-page-last", "끝 쪽"),
        ];
        for (index, ((id, title), destination)) in choices.into_iter().zip(self.pages.requests()).enumerate()
        {
            if let Some(request) = destination
            {
                let button = named_control(id, title, 104 + index as isize);
                let button = self.page_command(button, cx, move |view, project|
                {
                    let comparison = &mut view.comparison;
                    Some(comparison.read(project, comparison.pages.conditions, request))
                });
                line = line.child(self.page_focus[index].track_section(button));
            }
        }
        if self.pages.conditions && count > 1
        {
            line = line.child(self.edge(false, count, cx));
        }
        div().child(line)
    }

    /// @brief 스크롤 거리가 늘어난 조건표에서 새 조회 없이 양 끝을 키보드로 이동한다.
    pub(super) fn edge(&self, bottom: bool, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let offset = self.pages.page["offset"].as_u64().unwrap_or_default() as usize;
        let (id, title) = if bottom
        {
            ("comparison-to-first", format!("첫 행으로 · {}번", offset + 1))
        }
        else
        {
            ("comparison-to-last", format!("끝 행으로 · {}번", offset + count))
        };
        let index = usize::from(bottom);
        let button = named_control(id, title, 108 + index as isize);
        let button = self.page_command(button, cx, move |view, _|
        {
            if bottom
            {
                return Some(view.comparison.range.handle());
            }
            Some(view.comparison.edges[1].handle())
        });
        self.edges[index].track(button)
    }
}
