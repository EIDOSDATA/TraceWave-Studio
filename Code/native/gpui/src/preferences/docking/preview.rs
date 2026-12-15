//! @brief 미적용 초안의 좌우 순서와 하단 접힘을 실제 설계·결과 화면과 같은 규칙으로 그린다.

use super::{DesktopDocking, ShortcutCommand, SystemColors};
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use tracewave_core::DesktopShortcuts;

/// @brief 한 화면의 왼쪽·가운데·오른쪽 영역과 하단 요약을 읽기 순서대로 유지한다.
pub(super) struct LayoutRow
{
    title: &'static str,
    panes: [&'static str; 3],
    bottom: &'static str,
}

impl LayoutRow
{
    /// @brief 결과 전용 선택은 공유 중에도 유지하고 현재 적용될 순서만 계산한다.
    pub(super) fn new(layout: DesktopDocking, results: bool) -> Self
    {
        let (title, mut panes, reversed, hidden) = if results
        {
            ("결과", ["원본", "결과", "속성"], layout.reverse_results(), layout.hide_results_summary())
        }
        else
        {
            ("설계", ["탐색", "도면", "속성"], layout.design_reversed, layout.design_summary_hidden)
        };
        if reversed
        {
            panes.swap(0, 2);
        }
        let bottom = if hidden
        {
            "하단 탭만"
        }
        else
        {
            "하단 요약 표시"
        };
        Self { title, panes, bottom }
    }

    /// @brief 보조 기술에서도 화면과 동일한 세 영역의 순서와 하단 상태를 전달한다.
    pub(super) fn description(&self) -> String
    {
        format!("{}   {}   ·   {}", self.title, self.panes.join(" · "), self.bottom)
    }

    /// @brief 넓은 중앙과 양쪽 패널을 나누고 그 아래에 선택한 하단 상태를 표시한다.
    pub(super) fn draw(&self, id: &'static str, colors: Option<SystemColors>) -> Stateful<Div>
    {
        let name = self.description();
        let line = colors.map_or(0xc8d5e4, |palette| palette.foreground);
        let paper = colors.map_or(0xf1f5fa, |palette| palette.background);
        let center = colors.map_or(0xe3efff, |palette| palette.selection);
        let ink = colors.map_or(0x1157b3, |palette| palette.selection_text);
        let mut panels = div().w_full().grid().grid_cols(4);
        for (index, title) in self.panes.iter().enumerate()
        {
            panels = panels.child(div().flex().items_center().justify_center().child(*title)
                .when(index == 1, |cell| cell.col_span(2).border_x_1().border_color(rgb(line))
                    .bg(rgb(center)).text_color(rgb(ink))));
        }
        div().id(id).accessibility_id(id).role(Role::Label).aria_label(name.clone()).aria_value(name)
            .w_full().flex().items_center().gap_2()
            .child(div().flex_none().child(self.title))
            .child(div().min_w_0().flex_1().flex().flex_col().border_1().border_color(rgb(line))
                .child(panels)
                .child(div().flex().justify_center().border_t_1().border_color(rgb(line))
                    .bg(rgb(paper)).child(self.bottom)))
    }
}

/// @brief 공유 여부가 결과 전용 값에 미치는 영향을 적용 전에 알린다.
pub(super) fn scope(layout: DesktopDocking) -> &'static str
{
    if layout.shared
    {
        "공유 · 결과값 유지"
    }
    else
    {
        "개별 배치"
    }
}

/// @brief 좁은 창에서도 바꾼 키를 먼저 확인하고 현재 동작하는 키와 구분한다.
pub(super) fn bindings(applied: DesktopShortcuts, draft: DesktopShortcuts) -> [(&'static str, &'static str, String, bool); 4]
{
    let mut rows = [
        ("preferences-display-palette", "명령 찾기", ShortcutCommand::Palette),
        ("preferences-display-region", "영역 간 이동", ShortcutCommand::Region),
        ("preferences-display-rename", "선택 객체 이름 변경", ShortcutCommand::Rename),
        ("preferences-display-cancel", "입력 취소", ShortcutCommand::Cancel),
    ].map(|(id, title, command)|
    {
        let old = command.shortcut(applied);
        let new = command.shortcut(draft);
        let changed = old != new;
        let key = if changed
        {
            format!("적용 {old} · 초안 {new}")
        }
        else
        {
            old
        };
        (id, title, key, changed)
    });
    rows.sort_by_key(|row| !row.3);
    rows
}

/// @brief 적용 완료 후에는 원래 명령 순서와 단일 키 표시로 돌아간다.
pub(super) fn shortcuts(applied: DesktopShortcuts, draft: DesktopShortcuts, colors: Option<SystemColors>) -> Div
{
    let mut list = div().w_full().flex().flex_col();
    let line = colors.map_or(0xc8d5e4, |palette| palette.foreground);
    let highlight = colors.map_or(0xe3efff, |palette| palette.selection);
    let ink = colors.map_or(0x1157b3, |palette| palette.selection_text);
    for (id, title, key, changed) in bindings(applied, draft)
    {
        let caption = format!("{title}    {key}");
        let badge = div().px_1().border_1().border_color(rgb(line)).rounded_sm()
            .when(changed, |badge| badge.bg(rgb(highlight)).text_color(rgb(ink)))
            .child(key);
        list = list.child(div().id(id).accessibility_id(id).role(Role::Label)
            .aria_label(caption.clone()).aria_value(caption)
            .flex().flex_wrap().items_center().justify_between().gap_x_1()
            .child(title)
            .child(badge));
    }
    list
}
