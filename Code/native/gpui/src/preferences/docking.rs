//! @brief 화면 배치를 프로젝트와 분리해 미리 정하고 적용 전까지 모든 편집을 초안에 둔다.

#[cfg(test)]
mod tests;

use super::*;
use accessibility::{system_control, system_label};
use gpui::{AccessibleAction, Stateful};
use std::cell::Cell;
use std::rc::Rc;

const CONTROL_COUNT: usize = 8;

/// @brief 설정 창 자체의 스크롤 안에서만 키보드 초점을 따라간다.
struct Target
{
    focus: FocusHandle,
    pending: Rc<Cell<bool>>,
    _watch: Subscription,
}

/// @brief 같은 탭으로 돌아왔을 때 버튼마다 같은 초점 핸들을 유지한다.
pub(super) struct Controls
{
    scroll: ScrollHandle,
    targets: [Target; CONTROL_COUNT],
}

impl Controls
{
    /// @brief 표시 탭의 크기·배치·안내·복원 명령을 실제 표시 순서대로 연결한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<PreferencesView>) -> Self
    {
        let targets = std::array::from_fn(|index|
        {
            let focus = cx.focus_handle().tab_index(4 + index as isize).tab_stop(true);
            let pending = Rc::new(Cell::new(false));
            let request = pending.clone();
            let watch = cx.on_focus(&focus, window, move |_, _, cx|
            {
                request.set(true);
                cx.notify();
            });
            Target { focus, pending, _watch: watch }
        });
        Self { scroll: scroll.clone(), targets }
    }

    /// @brief 창이 작거나 글자가 커진 경우 가려진 명령만 본문 안으로 들인다.
    fn track(&self, index: usize, button: Stateful<Div>) -> Div
    {
        let target = &self.targets[index];
        let scroll = self.scroll.clone();
        let pending = target.pending.clone();
        let focus = target.focus.clone();
        div().min_w_0().child(button.track_focus(&focus)).on_children_prepainted(move |bounds, window, _|
        {
            if !pending.replace(false) || !focus.is_focused(window)
            {
                return;
            }
            let Some(item) = bounds.first() else
            {
                return;
            };
            let area = scroll.bounds();
            let delta = if item.top() < area.top()
            {
                area.top() - item.top()
            }
            else if item.bottom() > area.bottom()
            {
                area.bottom() - item.bottom()
            }
            else
            {
                return;
            };
            let mut offset = scroll.offset();
            offset.y += delta;
            scroll.set_offset(offset);
            window.on_next_frame(|window, _| window.refresh());
        })
    }
}

/// @brief 사용자에게 표시할 양쪽 패널 순서와 하단의 실제 적용 범위를 계산한다.
fn preview(layout: DesktopDocking, results: bool) -> String
{
    let (title, reversed, hidden) = if results
    {
        ("결과", layout.reverse_results(), layout.hide_results_summary())
    }
    else
    {
        ("설계", layout.design_reversed, layout.design_summary_hidden)
    };
    let placement = match (results, reversed)
    {
        (false, false) => "탐색 · 도면 · 속성",
        (false, true) => "속성 · 도면 · 탐색",
        (true, false) => "원본 · 결과 · 속성",
        (true, true) => "속성 · 결과 · 원본",
    };
    let dock = if hidden
    {
        "하단 탭만"
    }
    else
    {
        "하단 요약 표시"
    };
    format!("{title}   {placement} / {dock}")
}

impl PreferencesView
{
    /// @brief 시안의 표시 탭에서 다른 탭의 키 지정과 색상은 바꾸지 않는다.
    pub(super) fn display_settings(
        &self, factor: f32, colors: Option<SystemColors>, cx: &mut Context<Self>,
    ) -> Div
    {
        let layout = self.draft_layout;
        let keys = self.draft.shortcuts;
        let command = |title: &str, action: ShortcutCommand| format!("{title}    {}", action.shortcut(keys));
        let primary = if layout.shared
        {
            "설계와 결과 패널 좌우 바꾸기"
        }
        else
        {
            "설계 패널 좌우 바꾸기"
        };
        let summary = if layout.shared
        {
            "설계와 결과에서 하단 요약 접기"
        }
        else
        {
            "설계에서 하단 요약 접기"
        };
        let control = |index: usize, id: &'static str, title: &'static str, selected: bool,
                       update: fn(&mut Self), cx: &mut Context<Self>|
        {
            let button = toggle(id, title, selected, 4 + index as isize, colors);
            self.controls.track(index, change(button, update, cx))
        };
        let switches = div().min_w(px(250.)).flex_1().flex().flex_col().gap_1()
            .child(section_title("작업 공간").text_sm())
            .child(control(1, "preferences-layout-separate", "설계와 결과 배치를 따로 기억", !layout.shared,
                |view| view.draft_layout.shared = !view.draft_layout.shared, cx))
            .child(control(2, "preferences-layout-design", primary, layout.design_reversed,
                |view| view.draft_layout.design_reversed = !view.draft_layout.design_reversed, cx))
            .child(control(3, "preferences-summary-design", summary, layout.design_summary_hidden,
                |view| view.draft_layout.design_summary_hidden = !view.draft_layout.design_summary_hidden, cx))
            .when(!layout.shared, |panel| panel
                .child(control(4, "preferences-layout-results", "결과 패널 좌우 바꾸기", layout.results_reversed,
                    |view| view.draft_layout.results_reversed = !view.draft_layout.results_reversed, cx))
                .child(control(5, "preferences-summary-results", "결과에서 하단 요약 접기", layout.results_summary_hidden,
                    |view| view.draft_layout.results_summary_hidden = !view.draft_layout.results_summary_hidden, cx)))
            .child(control(6, "preferences-display-hints", "작업 영역에 단축키 안내 표시", self.draft.keyboard_hints,
                |view| view.draft.keyboard_hints = !view.draft.keyboard_hints, cx))
            .child(self.controls.track(7, change(system_control("preferences-layout-reset", "기본 배치 복원", 11, colors, false),
                |view| view.draft_layout = DesktopDocking::default(), cx)));
        let info = div().min_w(px(250.)).flex_1().flex().flex_col().gap_1()
            .child(section_title("배치 미리보기").text_sm())
            .child(system_label("preferences-preview-design", preview(layout, false), colors))
            .child(system_label("preferences-preview-results", preview(layout, true), colors))
            .child(system_label("preferences-layout-recovery",
                "창이 좁아지면 탭이나 위아래 배치로 조정합니다. 다시 넓히면 선택한 배치가 돌아옵니다.".to_owned(), colors))
            .child(section_title("현재 단축키").text_sm())
            .child(system_label("preferences-display-palette", command("명령 찾기", ShortcutCommand::Palette), colors))
            .child(system_label("preferences-display-region", command("영역 간 이동", ShortcutCommand::Region), colors))
            .child(system_label("preferences-display-rename", command("선택 객체 이름 변경", ShortcutCommand::Rename), colors))
            .child(system_label("preferences-display-cancel", command("입력 취소", ShortcutCommand::Cancel), colors));
        div().w_full().min_w_0().flex().flex_col().gap_2().text_sm()
            .child(system_label("preferences-display-policy",
                "사용자 표시 설정입니다. 프로젝트의 단위와 물리 조건은 유지합니다.".to_owned(), colors))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(system_label("preferences-dpi", format!("현재 디스플레이 배율 {:.0}%", 100. * factor), colors))
                .child(control(0, "preferences-large", "앱 글자와 컨트롤 125%", self.draft.larger_controls,
                    |view| view.draft.larger_controls = !view.draft.larger_controls, cx)))
            .child(div().w_full().flex().flex_wrap().gap_3().child(switches).child(info))
    }
}

/// @brief 접근성 실행과 포인터 입력이 동일한 초안만 갱신하고 사용자 적용 전에는 저장하지 않는다.
fn change(
    button: Stateful<Div>, update: fn(&mut PreferencesView), cx: &mut Context<PreferencesView>,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |view, _: &(), _, cx|
    {
        if view.section == Section::Display && view.saved.is_some() && !view.writing
        {
            update(view);
            view.status = None;
            cx.notify();
        }
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}
