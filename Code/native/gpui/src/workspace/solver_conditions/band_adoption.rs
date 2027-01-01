//! @brief 대역 출처를 고정한 뒤 새 해석 조건의 이름을 입력받고 저장 대기 개정을 만든다.

use super::{ConditionsView, Section, Workspace, control};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use tracewave_core::Project;
use uuid::Uuid;

mod protection;

pub(super) const SAVE_FIRST: &str = "프로젝트의 변경을 저장한 뒤 대역을 새 해석 조건으로 채택하십시오.";

impl ConditionsView
{
    /// @brief 저장본과 작업 개정이 같은 경우에만 비교한 조건에서 새 조건을 만든다.
    pub(super) fn can_adopt_band(&self, project: &Project) -> bool
    {
        self.pending.is_none() && self.selected.is_some()
            && self.revision() == Some(project.saved_revision())
            && project.head() == project.saved_revision()
    }
}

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
    _watch: Subscription,
    error: Option<String>,
    rejected_name: Option<String>,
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
        let command = Uuid::new_v4();
        let watch = cx.observe(&name, move |workspace, name, cx|
        {
            let Some(view) = &mut workspace.conditions else { return };
            let slot = match kind
            {
                AdoptionKind::Target => &mut view.target_comparison.draft,
                AdoptionKind::Executed => &mut view.historical.draft,
            };
            if let Some(draft) = slot.as_mut().filter(|draft| draft.command == command)
                && draft.error.is_some()
                && protection::name_changed(draft.rejected_name.as_deref(), name.read(cx).committed_value())
            {
                draft.error = None;
                draft.rejected_name = None;
                cx.notify();
            }
        });
        Self { revision, condition, source, kind, command, name, anchor, _scroll: reveal,
            _watch: watch, error: None, rejected_name: None }
    }

    /// @brief 안내 문구로 배치가 바뀌거나 이미 이름을 편집 중이어도 입력 위치를 다시 표시한다.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let handle = self.name.read(cx).focus.clone();
        let anchor = self.anchor.clone();
        handle.focus(window, cx);
        cx.on_next_frame(window, move |_, window, cx|
        {
            if handle.is_focused(window)
            {
                anchor.scroll_to(window, cx);
                window.on_next_frame(|window, _| window.refresh());
            }
        });
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let controls = self.kind.controls();
        let kind = self.kind;
        let command = self.command;
        // 이전 채택의 접근성 명령이 새 이름이나 다른 대역에 전달되지 않게 한다.
        div().id(format!("{}-{command}", controls.form))
            .anchor_scroll(Some(self.anchor.clone())).flex().flex_col().gap_2()
            .child(self.name.clone())
            .when_some(self.error.as_ref(), |pane, error| pane.child(div().id(controls.error)
                .accessibility_id(controls.error).role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control(controls.apply, controls.title, controls.tab + 1)
                    .on_click(cx.listener(move |view, _, window, cx| view.apply_solver_band_adoption(kind, command, window, cx))))
                .child(control(controls.cancel, "채택 취소", controls.tab + 2)
                    .on_click(cx.listener(move |view, _, window, cx| view.cancel_solver_band_adoption(kind, command, window, cx)))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                let draft = view.conditions.as_ref().and_then(|view| match kind
                {
                    AdoptionKind::Target => view.target_comparison.draft.as_ref(),
                    AdoptionKind::Executed => view.historical.draft.as_ref(),
                });
                if event.keystroke.key == "escape"
                    && draft.is_some_and(|draft| draft.command == command && draft.name.read(cx).committed_value().is_some())
                {
                    view.cancel_solver_band_adoption(kind, command, window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    /// @brief 이전 초안에서 늦게 전달된 명령과 다른 저장 개정으로의 적용을 막는다.
    fn apply_solver_band_adoption(&mut self, kind: AdoptionKind, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let ready = view.can_adopt_band(&self.project);
        let revision = view.revision();
        let slot = match kind
        {
            AdoptionKind::Target => &mut view.target_comparison.draft,
            AdoptionKind::Executed => &mut view.historical.draft,
        };
        let Some(draft) = slot.as_mut().filter(|draft| draft.command == command) else
        {
            return;
        };
        if !ready || revision != Some(draft.revision) || view.selected != Some(draft.condition)
        {
            draft.warn("비교한 개정 또는 조건이 바뀌었습니다. 이름을 확인하고 채택을 취소한 뒤 다시 비교하십시오.", window, cx);
            return;
        }
        let Some(name) = draft.name.read(cx).committed_value() else
        {
            draft.warn(protection::COMPOSING, window, cx);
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
                *slot = None;
                view.pending = Some((command, receipt.new_revision));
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
                draft.warn(&error.to_string(), window, cx);
                return;
            }
        }
        cx.notify();
    }

    /// @brief 해당 채택만 취소하고 비교 대상과 원래 채택 단추는 유지한다.
    fn cancel_solver_band_adoption(&mut self, kind: AdoptionKind, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            let (draft, focus) = match kind
            {
                AdoptionKind::Target => (&mut view.target_comparison.draft, &view.target_comparison.adopt),
                AdoptionKind::Executed => (&mut view.historical.draft, &view.historical.adopt),
            };
            let Some(active) = draft.as_mut().filter(|draft| draft.command == command) else
            {
                return;
            };
            if active.name.read(cx).committed_value().is_none()
            {
                active.warn(protection::COMPOSING, window, cx);
                return;
            }
            *draft = None;
            focus.focus(window, cx);
            cx.notify();
        }
    }
}
