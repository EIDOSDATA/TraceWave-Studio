//! @brief 최근 검사 목록은 독립 스크롤을 쓰고 작업자별 상세는 환경 본문으로 이동한다.

use super::RECENT;
use crate::environment::{EnvironmentView, Section, controls::{Target, activate}, layout::Palette};
use crate::workspace::control_frame_base;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, px, rgb};

/// @brief 작업자 상세에서 돌아올 때 이전 화면의 절대 위치 대신 현재 목록의 행 번호로 이동한다.
struct RecordTarget
{
    focus: FocusHandle,
    _watch: Subscription,
}

impl RecordTarget
{
    /// @brief Tab으로 이동할 때도 바깥 본문과 안쪽 검사 목록의 스크롤을 함께 맞춘다.
    fn new(index: usize, window: &mut Window, cx: &mut Context<EnvironmentView>) -> Self
    {
        let focus = cx.focus_handle().tab_index(12 + index as isize).tab_stop(true);
        let watch = cx.on_focus(&focus, window, move |view, _, cx|
        {
            view.reveal_record(index);
            cx.notify();
        });
        Self { focus, _watch: watch }
    }
}

pub(in crate::environment) struct Controls
{
    pub(in crate::environment) list_scroll: ScrollHandle,
    rows: [RecordTarget; RECENT],
    pub(super) workers: [Target; 2],
    pub(super) next: Target,
    pub(super) save: FocusHandle,
}

impl Controls
{
    /// @brief 검사가 추가될 때마다 같은 순번의 접근성 초점을 재사용한다.
    pub(in crate::environment) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<EnvironmentView>) -> Self
    {
        let list_scroll = ScrollHandle::new();
        let rows = std::array::from_fn(|index| RecordTarget::new(index, window, cx));
        // 저장 거절 사유는 두 실행 파일에 공통이다. 작업자를 바꿔도 사유와 표를 함께 보여 준다.
        let summary = ScrollAnchor::for_handle(scroll.clone());
        let workers = std::array::from_fn(|index| Target::with_anchor(20 + index as isize, summary.clone(), window, cx));
        Self
        {
            list_scroll, rows, workers,
            next: Target::new(23, scroll, window, cx),
            save: cx.focus_handle().tab_index(22).tab_stop(true),
        }
    }
}

/// @brief 시각 순서 밖으로 넘어가거나 없는 기록에 접근하지 않는다.
pub(super) fn movement(index: usize, count: usize, key: &str) -> Option<usize>
{
    if index >= count
    {
        return None;
    }
    match key
    {
        "home" => Some(0),
        "end" => Some(count - 1),
        "up" | "left" => index.checked_sub(1),
        "down" | "right" if index + 1 < count => Some(index + 1),
        _ => None,
    }
}

/// @brief 검사 이력과 작업자 표는 각자 행 수와 초점 순서를 가진다.
#[derive(Clone, Copy)]
pub(super) enum Choice
{
    Record,
    Worker,
}

impl EnvironmentView
{
    /// @brief 같은 순번에 새 기록이 들어와도 이전 행의 키보드·포인터·접근성 요청으로 선택하지 않는다.
    pub(super) fn diagnostic_choice(
        &self, choice: Choice, index: usize, id: String, title: String, cx: &mut Context<Self>,
    ) -> Stateful<Div>
    {
        let (base, count) = match choice
        {
            Choice::Record => (12, self.diagnosis.records.len()),
            Choice::Worker => (20, self.diagnosis_controls.workers.len()),
        };
        let generation = self.probe.generation();
        let select = move |view: &mut Self, next: usize, window: &mut Window, cx: &mut Context<Self>|
        {
            if view.section != Section::Diagnosis || view.diagnosis.saving || view.probe.generation() != generation
            {
                return;
            }
            match choice
            {
                Choice::Record => view.select_record(next, window, cx),
                Choice::Worker => view.select_diagnostic_worker(next, window, cx),
            }
        };
        let button = control_frame_base(format!("{id}-{generation}"), title, base + index as isize)
            .accessibility_id(id)
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                if let Some(next) = movement(index, count, event.keystroke.key.as_str())
                {
                    cx.stop_propagation();
                    select(view, next, window, cx);
                }
            }));
        activate(button, cx, move |view, window, cx| select(view, index, window, cx))
    }

    /// @brief 진단 탭을 다시 배치한 뒤에는 최근 기록이 아닌 마지막으로 선택한 행을 노출한다.
    pub(in crate::environment) fn restore_record(&self, window: &mut Window, cx: &mut Context<Self>)
    {
        let generation = self.probe.generation();
        cx.on_next_frame(window, move |view, _, cx|
        {
            if view.probe.generation() == generation && view.diagnosis.latest().is_some()
            {
                view.reveal_record(view.diagnosis.selected);
                cx.notify();
            }
        });
    }

    /// @brief 본문을 처음으로 되돌린 뒤 현재 배치에서 필요한 만큼만 목록을 움직인다.
    fn reveal_record(&self, index: usize)
    {
        self.body_scroll.set_offset(Default::default());
        self.diagnosis_controls.list_scroll.scroll_to_item(index);
    }

    /// @brief 이력 탐색은 경로 편집기의 유효한 후보 검사 결과나 적용 경로 상태를 바꾸지 않는다.
    fn select_record(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.diagnosis.select(index)
        {
            self.probe.invalidate();
            self.reveal_record(index);
            self.diagnosis_controls.rows[index].focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 포인터, 접근성 실행 및 방향키 모두 원래 검사 한 건으로 이동한다.
    pub(super) fn record_list(&self, palette: Palette, narrow: bool, cx: &mut Context<Self>) -> Div
    {
        let targets = &self.diagnosis_controls;
        let limit = if narrow
        {
            84.
        }
        else
        {
            124.
        };
        let mut list = div().id("environment-diagnostic-list").accessibility_id("environment-diagnostic-list")
            .role(Role::Group).aria_label("최근 검사 기록 · 방향키와 Home, End로 이동")
            .w_full().min_w_0().max_h(px(limit)).overflow_y_scroll()
            .track_scroll(&targets.list_scroll).flex().flex_col().gap_1();
        for (index, record) in self.diagnosis.records.iter().enumerate()
        {
            let name = record.title(index == self.diagnosis.selected);
            let button = self.diagnostic_choice(Choice::Record, index, format!("environment-diagnostic-{index}"), name.clone(), cx)
                .w_full().min_w_0().flex_none().border_2().border_color(rgb(palette.line)).text_sm()
                .aria_selected(index == self.diagnosis.selected).child(name)
                .when(index == self.diagnosis.selected, |button| button.bg(rgb(palette.header))
                    .border_color(rgb(palette.highlight)))
                .focus(move |style| style.bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink)).underline());
            let focus = targets.rows[index].focus.clone().tab_stop(index == self.diagnosis.selected);
            list = list.child(button.track_focus(&focus));
        }
        div().w_full().child(list)
    }

    /// @brief 작업자를 바꿔도 검사 범위와 저장할 기록은 그대로 둔다.
    fn select_diagnostic_worker(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(target) = self.diagnosis_controls.workers.get(index)
        {
            if self.diagnosis.worker != index
            {
                self.probe.invalidate();
                self.diagnosis.worker = index;
            }
            target.focus.focus(window, cx);
            cx.notify();
        }
    }
}
