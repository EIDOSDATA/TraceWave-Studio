//! @brief 명시 표본 목록과 현재 행의 입력을 나란히 배치하고 좁은 창에서는 아래로 잇는다.

use super::{EDIT_PAGE_ROWS, SampleDraft, Workspace, control, label};
use crate::workspace::named_control_frame;
use gpui::{Context, Div, Role, div, prelude::*, px, rems, rgb};

/// @brief 단위가 포함된 원문을 임의로 분해하지 않고 번호와 값의 시작점을 맞춘다.
fn columns(number: String, value: String) -> Div
{
    div().w_full().flex().gap_2()
        .child(div().w(rems(2.25)).flex_none().child(number))
        .child(div().min_w_0().flex_1().truncate().child(value))
}

impl SampleDraft
{
    /// @brief 세로 방향키와 같은 순서로 표본을 한 행씩 표시한다.
    fn sample_list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let end = (self.offset + EDIT_PAGE_ROWS).min(self.lines.len());
        let first = if end == 0 { 0 } else { self.offset + 1 };
        let rows = self.lines.iter().enumerate().skip(self.offset).take(EDIT_PAGE_ROWS).map(|(index, value)|
        {
            let selected = self.selected == Some(index);
            let text = if selected
            {
                "편집 중"
            }
            else if value.trim().is_empty()
            {
                "미입력"
            }
            else
            {
                value
            };
            let number = index + 1;
            named_control_frame(format!("target-samples-row-{index}"), format!("{number} · {text}"),
                140 + (index - self.offset) as isize)
                .w_full().py_0().text_sm().aria_selected(selected)
                .when(selected, |row| row.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                .child(columns(number.to_string(), text.to_owned()))
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    view.change_samples(|samples, cx| samples.select(index, window, cx), cx)
                }))
        });
        // 입력 초점이 편집 카드 안쪽에 맞춰질 때 목록 제목과 여덟째 행도 함께 보인다.
        div().min_w_0().flex_basis(rems(11.5)).flex_grow(1.).flex().flex_col().gap_1().pt(rems(0.875))
            .child(label("target-samples-summary", format!("명시 표본 {first}~{end}번 · 총 {}개", self.lines.len())))
            .child(columns("번호".to_owned(), "주파수와 단위".to_owned()).px_2().py_1().bg(rgb(0xe4ebf3)).text_sm())
            .child(div().id("target-samples-list").accessibility_id("target-samples-list")
                .role(Role::Group).aria_label("명시 표본 초안").flex().flex_col().gap(px(2.)).children(rows))
    }

    /// @brief 쪽을 넘겨 선택이 풀려도 같은 위치에서 이동 단추와 진단을 읽는다.
    fn sample_pages(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        div().id("target-samples-pages").anchor_scroll(Some(self.pages_anchor.clone()))
            .flex().flex_wrap().gap_2()
            .when(self.offset > 0, |row| row.child(control("target-samples-previous", "이전 표본", 150)
                .track_focus(&self.previous)
                .focus(|style| style.border_color(rgb(0x0b2545)).underline())
                .on_click(cx.listener(|view, _, window, cx|
                {
                    view.change_samples(|samples, cx| samples.page(true, window, cx), cx)
                }))))
            .when(self.offset + EDIT_PAGE_ROWS < self.lines.len(), |row| row.child(control("target-samples-next", "다음 표본", 151)
                .track_focus(&self.next)
                .focus(|style| style.border_color(rgb(0x0b2545)).underline())
                .on_click(cx.listener(|view, _, window, cx|
                {
                    view.change_samples(|samples, cx| samples.page(false, window, cx), cx)
                }))))
    }

    /// @brief 행 추가나 삭제 후에도 비교값이 편집 시작 시점의 같은 순번임을 명시한다.
    fn sample_editor(&self, alert: Option<gpui::Stateful<Div>>, cx: &mut Context<Workspace>) -> Div
    {
        let actions = div().flex().flex_wrap().gap_2()
            .when(self.lines.len() < self.maximum, |row| row.child(control("target-samples-add", "표본 추가", 154)
                .track_focus(&self.add)
                .on_click(cx.listener(|view, _, window, cx|
                {
                    view.change_samples(|samples, cx| samples.add(window, cx), cx)
                }))))
            .when(self.selected.is_some(), |row| row.child(control("target-samples-delete", "선택한 표본 삭제", 155)
                .on_click(cx.listener(|view, _, window, cx|
                {
                    view.change_samples(|samples, cx| samples.delete(window, cx), cx)
                }))));
        let alert = alert.map(|banner| banner.text_sm().px_1());
        let (pages, input) = if self.selected.is_some() { (None, alert) } else { (alert, None) };
        let editor = div().id("target-samples-edit-body").anchor_scroll(Some(self.entry_anchor.clone()))
            .flex().flex_col().gap_2()
            .when(self.lines.len() > EDIT_PAGE_ROWS, |panel| panel.child(self.sample_pages(cx)))
            .children(pages)
            .when_some(self.selected, |panel, index|
            {
                let initial = self.initial_lines.get(index).map(String::as_str).unwrap_or("표본 없음");
                panel.child(div().id("target-samples-entry-anchor")
                    .accessibility_id("target-samples-selection").role(Role::Group)
                    .aria_label(format!("{}번 표본 편집", index + 1))
                    .flex().flex_col().gap_2()
                    .on_key_down(cx.listener(Workspace::navigate_sample))
                    .child(self.entry.clone())
                    .children(input)
                    .child(label("target-samples-initial", format!("편집 시작 시 {}번 · {initial}", index + 1)))
                    .child(label("target-samples-keys", format!(
                        "↑ ↓ 한 행 이동 · Page Up, Page Down {EDIT_PAGE_ROWS}행 이동"
                    ))))
            });
        div().min_w_0().flex_basis(rems(21.25)).flex_grow(2.).flex().flex_col().gap_3()
            .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).p_3()
            .child(editor)
            .when(self.selected.is_none() && !self.lines.is_empty(), |panel|
            {
                panel.child(label("target-samples-pick", "목록에서 편집할 주파수를 선택하십시오.".to_owned()))
            })
            .child(actions)
            .child(label("target-samples-explicit-help",
                "대역 안에서 중복 없이 오름차순으로 입력하세요. 예시 2400 MHz".to_owned()))
    }

    /// @brief 번호와 현재 입력을 한 화면에서 비교하고 창이 좁아지면 입력란을 목록 아래에 둔다.
    pub(super) fn render_explicit(&self, alert: Option<gpui::Stateful<Div>>, cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().flex().flex_wrap().gap_3().items_start()
            .child(self.sample_list(cx))
            .child(self.sample_editor(alert, cx))
    }
}
