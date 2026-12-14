//! @brief 기준 조건 없이 명시 주파수, 격자와 종료값을 입력해 새 저장 조건을 만든다.

use super::{Workspace, control, section_title, termination::output_number};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window,
    div, prelude::*, px};
use serde_json::{Number, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const FIELDS: [(&str, &str, &str); 9] = [
    ("solver-create-name", "새 해석 조건 이름", "condition.name"),
    ("solver-create-start", "시작 주파수 (GHz)", "settings.frequency_hz.start"),
    ("solver-create-stop", "끝 주파수 (GHz)", "settings.frequency_hz.stop"),
    ("solver-create-count", "등간격 표본 수", "settings.frequency_hz.count"),
    ("solver-create-grid", "최대 셀 크기 (mm)", "settings.grid_mm"),
    ("solver-create-air", "공기 여유 (mm)", "settings.air_padding_mm"),
    ("solver-create-curve", "곡선 근사 오차 (mm)", "settings.curve_tolerance_mm"),
    ("solver-create-steps", "최대 계산 단계", "settings.max_timesteps"),
    ("solver-create-energy", "종료 에너지 비율", "settings.end_criterion"),
];

pub(super) struct ConditionCreation
{
    draft: Option<ConditionDraft>,
    open: FocusHandle,
    anchor: ScrollAnchor,
    _scroll: Subscription,
}

impl ConditionCreation
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let open = cx.focus_handle().tab_index(100).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = scroll_focus(&open, &anchor, window, cx);
        Self { draft: None, open, anchor, _scroll: reveal }
    }

    /// @brief 새 조건을 작성하는 동안 이전 화면에서 보낸 조회가 초점을 가져가지 않게 한다.
    pub(super) fn is_open(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(super) fn button(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        div().id("solver-create-entry").anchor_scroll(Some(self.anchor.clone())).flex()
            .child(control("solver-create-open", "새 해석 조건", 100).track_focus(&self.open)
                .on_click(cx.listener(|view, _, window, cx| view.open_condition_creation(window, cx))))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        self.draft.as_ref().map(|draft| draft.render(cx))
    }
}

struct ConditionDraft
{
    revision: Uuid,
    command: Uuid,
    inputs: [Entity<Note>; FIELDS.len()],
    anchors: [ScrollAnchor; FIELDS.len()],
    actions: [FocusHandle; 2],
    actions_anchor: ScrollAnchor,
    _scroll: Vec<Subscription>,
    error: Option<String>,
}

impl ConditionDraft
{
    fn new(revision: Uuid, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let inputs = std::array::from_fn(|index| {
            let (id, label, _) = FIELDS[index];
            cx.new(|cx| Note::new(id, label, cx).with_tab_index(34 + index as isize))
        });
        let anchors = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        let mut subscriptions: Vec<_> = inputs.iter().zip(&anchors).map(|(input, anchor)| {
            let focus = input.read(cx).focus.clone();
            scroll_focus(&focus, anchor, window, cx)
        }).collect();
        let actions_anchor = ScrollAnchor::for_handle(scroll.clone());
        let actions = std::array::from_fn(|index| {
            let focus = cx.focus_handle().tab_index(43 + index as isize).tab_stop(true);
            subscriptions.push(scroll_focus(&focus, &actions_anchor, window, cx));
            focus
        });
        Self { revision, command: Uuid::new_v4(), inputs, anchors, actions, actions_anchor, _scroll: subscriptions, error: None }
    }

    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(section_title("새 해석 조건"))
            .child(self.field(0))
            .child(section_title("대역과 표본"))
            .child(div().flex().flex_wrap().gap_2().children((1..=3).map(|index| self.field(index))))
            .child(section_title("격자"))
            .child(div().flex().flex_wrap().gap_2().children((4..=6).map(|index| self.field(index))))
            .child(section_title("종료 조건"))
            .child(div().flex().flex_wrap().gap_2().children((7..=8).map(|index| self.field(index))))
            .when_some(self.error.as_ref(), |pane, error| pane.child(div().id("solver-create-error").accessibility_id("solver-create-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().id("solver-create-actions").anchor_scroll(Some(self.actions_anchor.clone())).flex().flex_wrap().gap_2()
                .child(control("solver-create-apply", "새 조건 적용", 43).track_focus(&self.actions[0])
                    .on_click(cx.listener(|view, _, window, cx| view.apply_condition_creation(window, cx))))
                .child(control("solver-create-cancel", "취소", 44).track_focus(&self.actions[1])
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_condition_creation(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.creation.draft.as_ref())
                    .is_some_and(|draft| draft.inputs.iter().all(|input| input.read(cx).committed_value().is_some()))
                {
                    view.cancel_condition_creation(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    fn field(&self, index: usize) -> gpui::Stateful<Div>
    {
        div().id(("solver-create-field-anchor", index)).anchor_scroll(Some(self.anchors[index].clone()))
            .flex_1().min_w(px(190.)).child(self.inputs[index].clone())
    }

    /// @brief 명시한 숫자만 적용하고 GHz를 원래 해석 계약의 Hz로 환산한다.
    fn values<'a>(&self, cx: &'a Context<Workspace>) -> Result<(&'a str, Value)>
    {
        let [Some(name), Some(start), Some(stop), Some(count), Some(grid), Some(air), Some(curve), Some(steps), Some(energy)] =
            self.inputs.each_ref().map(|input| input.read(cx).committed_value()) else
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        };
        let number = |input: &str, index: usize| output_number(input, FIELDS[index].2);
        let hz = |input: &str, index: usize| {
            number(input, index)?.as_f64().and_then(|ghz| Number::from_f64(ghz * 1e9))
                .ok_or_else(|| Error::FieldContext { cause: Box::new(Error::Unit("주파수는 Hz로 표현할 수 있는 유한한 수여야 합니다.")),
                    path: FIELDS[index].2 })
        };
        let integer = |input: &str, index: usize| input.trim().parse::<u64>()
            .map_err(|_| Error::FieldContext { cause: Box::new(Error::Unit("정수를 입력하십시오.")), path: FIELDS[index].2 });
        Ok((name, json!({"frequency_hz":{"start":hz(start, 1)?,"stop":hz(stop, 2)?,"count":integer(count, 3)?},
            "grid_mm":number(grid, 4)?,"air_padding_mm":number(air, 5)?,"curve_tolerance_mm":number(curve, 6)?,
            "max_timesteps":integer(steps, 7)?,"end_criterion":number(energy, 8)?})))
    }

    fn show_error(&mut self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let mut message = error.to_string();
        if let Error::FieldContext { path, .. } = error
        {
            if let Some(index) = FIELDS.iter().position(|(_, _, key)| key == path)
            {
                self.inputs[index].read(cx).focus.clone().focus(window, cx);
            }
            else if *path == "settings.frequency_hz"
            {
                self.inputs[2].read(cx).focus.clone().focus(window, cx);
            }
            message.push_str(&format!(" · {path}"));
        }
        self.error = Some(message);
    }
}

impl Workspace
{
    fn open_condition_creation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(revision) = view.revision().filter(|revision| *revision == self.project.head()) else
        {
            return;
        };
        if view.creation.draft.is_some() || view.historical.is_open() || view.target_comparison.is_open()
        {
            return;
        }
        let draft = ConditionDraft::new(revision, &self.scroll, window, cx);
        self.scroll.set_offset(Default::default());
        draft.inputs[0].read(cx).focus.clone().focus(window, cx);
        view.creation.draft = Some(draft);
        cx.notify();
    }

    fn apply_condition_creation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.creation.draft else
        {
            return;
        };
        let outcome = draft.values(cx).and_then(|(name, settings)| {
            self.project.create_desktop_solver_condition(draft.revision, draft.command, name, &settings)
        });
        match outcome
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.creation.draft = None;
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) => draft.show_error(&error, window, cx),
        }
        cx.notify();
    }

    fn cancel_condition_creation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            view.creation.draft = None;
            view.creation.open.focus(window, cx);
            cx.notify();
        }
    }
}
