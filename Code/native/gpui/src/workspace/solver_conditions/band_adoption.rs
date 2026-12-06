//! @brief 대역 출처를 고정한 뒤 새 해석 조건의 이름을 입력받고 저장 대기 개정을 만든다.

use super::{Workspace, control};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use tracewave_core::Error;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) enum AdoptionKind
{
    Target,
    Executed,
}

struct Controls
{
    form: &'static str,
    name: &'static str,
    error: &'static str,
    apply: &'static str,
    cancel: &'static str,
    title: &'static str,
    tab: isize,
}

impl AdoptionKind
{
    fn controls(self) -> Controls
    {
        match self
        {
            Self::Target => Controls {
                form:"solver-target-adoption", name:"solver-target-adoption-name", error:"solver-target-adoption-error",
                apply:"solver-target-adoption-apply", cancel:"solver-target-adoption-cancel", title:"목표 대역 적용", tab:81,
            },
            Self::Executed => Controls {
                form:"solver-executed-adoption", name:"solver-executed-adoption-name", error:"solver-executed-adoption-error",
                apply:"solver-executed-adoption-apply", cancel:"solver-executed-adoption-cancel", title:"과거 대역 적용", tab:57,
            },
        }
    }
}

pub(super) struct AdoptionDraft
{
    revision: Uuid,
    condition: Uuid,
    source: Uuid,
    kind: AdoptionKind,
    command: Uuid,
    name: Entity<Note>,
    anchor: ScrollAnchor,
    _scroll: Subscription,
    error: Option<String>,
}

impl AdoptionDraft
{
    pub(super) fn new(revision: Uuid, condition: Uuid, source: Uuid, kind: AdoptionKind, scroll: &ScrollHandle,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let controls = kind.controls();
        let name = cx.new(|cx| Note::new(controls.name, "새 해석 조건 이름", cx).with_tab_index(controls.tab));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let focus = name.read(cx).focus.clone();
        let reveal = scroll_focus(&focus, &anchor, window, cx);
        Self { revision, condition, source, kind, command: Uuid::new_v4(), name, anchor, _scroll: reveal, error: None }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.name.read(cx).focus.clone().focus(window, cx);
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let controls = self.kind.controls();
        let kind = self.kind;
        div().id(controls.form).anchor_scroll(Some(self.anchor.clone())).flex().flex_col().gap_2()
            .child(self.name.clone())
            .when_some(self.error.as_ref(), |pane, error| pane.child(div().id(controls.error)
                .accessibility_id(controls.error).role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control(controls.apply, controls.title, controls.tab + 1)
                    .on_click(cx.listener(move |view, _, window, cx| view.apply_solver_band_adoption(kind, window, cx))))
                .child(control(controls.cancel, "채택 취소", controls.tab + 2)
                    .on_click(cx.listener(move |view, _, window, cx| view.cancel_solver_band_adoption(kind, window, cx)))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                let draft = view.conditions.as_ref().and_then(|view| match kind
                {
                    AdoptionKind::Target => view.target_comparison.draft.as_ref(),
                    AdoptionKind::Executed => view.historical.draft.as_ref(),
                });
                if event.keystroke.key == "escape" && draft.is_some_and(|draft| draft.name.read(cx).committed_value().is_some())
                {
                    view.cancel_solver_band_adoption(kind, window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    fn apply_solver_band_adoption(&mut self, kind: AdoptionKind, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let draft = match kind
        {
            AdoptionKind::Target => &mut view.target_comparison.draft,
            AdoptionKind::Executed => &mut view.historical.draft,
        };
        let Some(draft) = draft else
        {
            return;
        };
        let Some(name) = draft.name.read(cx).committed_value() else
        {
            return;
        };
        let outcome = match kind
        {
            AdoptionKind::Target => self.project.apply_desktop_solver_target_band(draft.revision, draft.condition, draft.source, draft.command, name),
            AdoptionKind::Executed => self.project.apply_desktop_solver_executed_band(draft.revision, draft.condition, draft.source, draft.command, name),
        };
        match outcome
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.target_comparison.clear();
                view.historical.clear();
                self.scroll.set_offset(Default::default());
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                draft.error = Some(error.to_string());
                if let Error::FieldContext { path: "condition.name", .. } = error
                {
                    draft.focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn cancel_solver_band_adoption(&mut self, kind: AdoptionKind, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            let (draft, focus) = match kind
            {
                AdoptionKind::Target => (&mut view.target_comparison.draft, &view.target_comparison.adopt),
                AdoptionKind::Executed => (&mut view.historical.draft, &view.historical.adopt),
            };
            *draft = None;
            focus.focus(window, cx);
            cx.notify();
        }
    }
}
