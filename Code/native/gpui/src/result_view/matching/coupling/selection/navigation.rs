//! @brief 회로 목록과 입력 표의 초점을 다른 스크롤 영역에서 추적하고 페이지 이동 시 원문을 다시 대조한다.

use super::{MatchingView, PAGE_SIZE, Source, Value, Workspace, array, command, control, number, samples, status};
use super::super::single_table;
use crate::workspace::FocusTarget;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, ScrollHandle, Stateful, Window, div, prelude::*, rgb};
use tracewave_core::Project;

/// @brief 복소 자료 라이브러리는 회로와 복소 자료 각각 최대 32개를 보존한다.
const MAX_ENTRIES: usize = 32;

pub(in crate::result_view::matching) struct Controls
{
    scroll: ScrollHandle,
    circuits: Vec<FocusTarget>,
    pub(super) loads: Vec<FocusTarget>,
    pub(super) check: FocusTarget,
    pub(super) recheck: FocusTarget,
    actions: [FocusTarget; 4],
}

impl Controls
{
    /// @brief 화면이 바뀌어도 고정 표본 범위와 회로 목록의 초점을 다시 만든 단추에 전달한다.
    pub(in crate::result_view::matching) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let scroll = ScrollHandle::new();
        // 작은 창에서는 회로 목록이 작업 본문 첫 영역이다. 본문과 목록 안의 스크롤을 따로 맞춘다.
        let circuits = (0..MAX_ENTRIES).map(|index| FocusTarget::in_area(100 + index as isize, window, cx, |view, window| {
            if crate::result_view::workbench::side_widths(window.viewport_size().width).is_none()
            {
                let mut offset = view.scroll.offset();
                offset.y = gpui::px(0.);
                view.scroll.set_offset(offset);
            }
            view.results.as_ref().map_or(&view.scroll, |results| results.matching.list_scroll())
        })).collect();
        let loads = (0..MAX_ENTRIES).map(|index| FocusTarget::new(53 + index as isize, window, cx)).collect();
        Self
        {
            scroll, circuits, loads,
            check: FocusTarget::new(47, window, cx),
            recheck: FocusTarget::new(90, window, cx),
            actions: std::array::from_fn(|i| FocusTarget::new(86 + i as isize, window, cx)),
        }
    }

    /// @brief 설계 작업의 기존 회로 목록과 양쪽 패널을 사용하는 목록을 구별한다.
    pub(in crate::result_view::matching) fn circuit(&self, index: usize, button: Stateful<Div>) -> Stateful<Div>
    {
        if let Some(target) = self.circuits.get(index)
        {
            return target.track(button).w_full().flex_none().id(format!("matching-list-row-{index}"));
        }
        button
    }
}

/// @brief 첫·마지막 표본과 인접 범위 이동을 단추와 키보드에서 동일하게 제한한다.
pub(super) fn move_to(page: &Value, key: &str) -> Option<usize>
{
    let offset = number(&page["offset"]);
    let total = number(&page["total"]);
    let last = total.saturating_sub(1) / PAGE_SIZE * PAGE_SIZE;
    match key
    {
        "home" if offset > 0 => Some(0),
        "left" if offset > 0 => Some(offset.saturating_sub(PAGE_SIZE)),
        "right" if offset < last => page["next_offset"].as_u64().and_then(|next| usize::try_from(next).ok())
            .filter(|next| *next == offset + PAGE_SIZE && *next <= last),
        "end" if offset < last => Some(last),
        _ => None,
    }
}

impl MatchingView
{
    /// @brief 작업대의 회로 목록을 다른 결과 원본 목록의 위치와 분리한다.
    pub(in crate::result_view) fn list_scroll(&self) -> &ScrollHandle
    {
        &self.input_controls.scroll
    }

    /// @brief 고정 부하의 원문 대조에 실패하면 이전 페이지로 새 결합을 시작할 수 없게 한다.
    fn move_input(&mut self, project: &Project, key: &str) -> Option<FocusHandle>
    {
        let offset = move_to(&self.coupling.load.as_ref()?.page, key)?;
        if let Err(error) = self.recheck_load(project)
        {
            return self.rejected_load(error);
        }
        let load = self.coupling.load.as_mut()?;
        match samples(project, &load.details, offset, PAGE_SIZE)
        {
            Ok(page) =>
            {
                load.page = page;
                self.coupling.renew_input();
                self.notice = None;
                Some(self.load_page_focus.handle())
            }
            Err(error) => self.rejected_load(error),
        }
    }

    /// @brief 새 페이지의 첫 행과 범위에 초점을 두며 경계에서 사라지는 단추를 계속 가리키지 않는다.
    pub(super) fn input_samples(&self, load: &Source, cx: &mut Context<Workspace>) -> Div
    {
        let generation = self.coupling.input_generation;
        let page = &load.page;
        let total = number(&page["total"]);
        let offset = number(&page["offset"]);
        let end = offset + array(&page["samples"]).len();
        let caption = if end == offset + 1
        {
            format!("입력 표본 {end}번 · 총 {total}개")
        }
        else
        {
            format!("입력 표본 {}~{end}번 · 총 {total}개", offset + 1)
        };
        let range = status("matching-load-page", caption.clone()).role(Role::Group).aria_label(caption)
            .border_1().border_color(rgb(0xd5deea)).p_1()
            .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce)))
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, window, cx|
            {
                let key = event.keystroke.key.as_str();
                if matches!(key, "home" | "left" | "right" | "end")
                {
                    cx.stop_propagation();
                    let focus = workspace.update_results(|view, project| view.matching.move_input(project, key)).flatten();
                    if let Some(handle) = focus
                    {
                        handle.focus(window, cx);
                    }
                    cx.notify();
                }
            }));
        let mut actions = div().flex().flex_wrap().gap_1();
        for (index, (id, key, name)) in [
            ("matching-load-first", "home", "첫 입력 표본"),
            ("matching-load-prev", "left", "이전 입력 표본"),
            ("matching-load-next", "right", "다음 입력 표본"),
            ("matching-load-last", "end", "마지막 입력 표본"),
        ].into_iter().enumerate()
        {
            let Some(destination) = move_to(page, key) else
            {
                continue;
            };
            if (key == "home" && offset == PAGE_SIZE) || (key == "end" && destination == offset + PAGE_SIZE)
            {
                continue;
            }
            let button = command(control(id, name, 86 + index as isize), cx, move |view, project|
            {
                if view.matching.page != super::Page::Load || view.matching.coupling.input_generation != generation
                {
                    return None;
                }
                view.matching.move_input(project, key)
            });
            actions = actions.child(self.input_controls.actions[index].track(button));
        }
        div().flex().flex_col().min_w_0().gap_2()
            .child(self.load_page_focus.track_section(range))
            .child(status("matching-input-shortcuts", "표본 범위에서 좌우 방향키, Home, End로 이동".to_owned()))
            .child(actions)
            .child(single_table(page, &load.details["descriptor"]["parameter_kind"]))
    }
}
