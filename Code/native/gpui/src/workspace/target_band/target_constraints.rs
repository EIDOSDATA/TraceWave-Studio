//! @brief 선택한 목표의 저장 제약을 검토하고 이전 목표 초안으로 돌아간다.

use super::{Pane, TargetBandView, Workspace, control, field, label, project_choices, project_field, rows, section_title, source_status, text, uuid};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

mod check;
mod draft;
mod draft_context;
mod parameter_check;
mod related_conductors;
mod parameter_draft;
mod parameters;
pub(super) use check::number;
pub(super) use parameter_check::ParameterField;
use draft::ConstraintDraft;
use super::history::CheckHistory;
pub(super) use draft::{LimitDraft, LimitMode};
use parameters::ParameterConstraints;

const BOARD_LIMITS: [&str; 4] = [
    "board_width_max",
    "board_height_max",
    "board_diameter_max",
    "board_thickness_max",
];

pub(super) struct TargetConstraints
{
    report: Value,
    return_focus: FocusHandle,
    edit_focus: FocusHandle,
    check_focus: [crate::workspace::FocusTarget; BOARD_LIMITS.len()],
    parameters_focus: FocusHandle,
    parameters: Option<ParameterConstraints>,
    connections_focus: FocusHandle,
    manufacturing_focus: FocusHandle,
    pub(super) results_focus: FocusHandle,
    previous_check_focus: crate::workspace::FocusTarget,
    next_check_focus: crate::workspace::FocusTarget,
    input_focus: crate::workspace::FocusTarget,
    history: CheckHistory,
    selected_check: Option<String>,
    draft: Option<ConstraintDraft>,
    error: Option<String>,
}

impl TargetConstraints
{
    pub(super) fn connections_focus(&self) -> &FocusHandle
    {
        &self.connections_focus
    }

    pub(super) fn manufacturing_focus(&self) -> &FocusHandle
    {
        &self.manufacturing_focus
    }

    pub(super) fn linked_manufacturing(&self) -> Option<Uuid>
    {
        uuid(field(&self.report["fields"], "manufacturing_profile_id"))
    }

    pub(super) fn set_error(&mut self, error: String)
    {
        self.error = Some(error);
    }

    pub(super) fn render(&self, pending: Option<Uuid>, width: gpui::Pixels, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.draft
        {
            return div().w_full().child(draft.render(self.board_context(draft.from_check), self.error.as_deref(), cx));
        }
        if let Some(parameters) = &self.parameters
        {
            let inspection = if parameters.has_draft()
            {
                None
            }
            else if let Some(report) = &self.history.report
            {
                Some(parameters.render_parameter_check(report, pending, self.render_check_history(cx), cx))
            }
            else
            {
                self.history.warning.as_ref().map(|_| self.render_check_history(cx))
            };
            return parameters.render(&self.return_focus, self.error.as_deref(), pending, inspection, width, cx);
        }
        let fields = &self.report["fields"];
        let name = text(&self.report["target_name"]);
        let target_id = text(&self.report["target_id"]);
        let revision = text(&self.report["revision_id"]);
        let selected_profile = field(fields, "manufacturing_profile_id").as_str().unwrap_or_default();
        let profile = project_choices(fields, "manufacturing_profile_id").find(|(id, _)| *id == selected_profile)
            .map_or("지정 안 함", |(_, name)| name);
        let evaluation = if self.report["evaluation_status"] == "not_evaluated"
        {
            "제약 평가 · 미평가"
        }
        else
        {
            "제약 평가 상태 · 미정"
        };
        let quantities = div().id("target-rule-limits").accessibility_id("target-rule-limits")
            .role(Role::Group).aria_label("기판 목표 한계").flex().flex_wrap().gap_2()
            .children(BOARD_LIMITS.into_iter().map(|key| {
                let number_key = format!("{key}.value");
                let title = text(&project_field(fields, &number_key)["label"]);
                let mode = text(field(fields, &format!("{key}.mode")));
                let value = match mode
                {
                    "value" => format!("{} {}", text(field(fields, &number_key)), text(field(fields, &format!("{key}.unit")))),
                    "not_applicable" => "적용 안 함".to_owned(),
                    _ => "한계 미정".to_owned(),
                };
                let status = source_status(text(field(fields, &format!("{key}.status"))));
                div().id(format!("target-rule-{key}")).accessibility_id(format!("target-rule-{key}"))
                    .role(Role::Group).aria_label(title.to_owned()).flex_1().min_w(px(210.))
                    .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("target-rule-{key}-name"), title.to_owned()))
                    .child(label(format!("target-rule-{key}-value"), value))
                    .when(mode == "value", |card| card.child(label(format!("target-rule-{key}-state"), status.to_owned())))
                    .children(rows(field(fields, &format!("{key}.source_refs"))).iter().enumerate().filter_map(|(index, source)| {
                        Some(label(format!("target-rule-{key}-source-{index}"), source.as_str()?.to_owned()))
                    }))
            }));
        let sources = rows(field(fields, "source_refs"));
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("목표 제약"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("target-constraints-back", "성능 기준으로 돌아가기", 65)
                    .track_focus(&self.return_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.close_target_constraints(window, cx))))
                .when(pending.is_none(), |row| row.child(control("target-constraints-edit", "기판 제약 편집", 66)
                    .track_focus(&self.edit_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_constraint_edit(None, window, cx)))))
                .when(pending.is_none(), |row| row.child(control("target-rule-check-run", "기판 한계 검사", 67)
                    .on_click(cx.listener(|view, _, window, cx| view.run_target_constraint_check(window, cx)))))
                .child(control("target-parameters-open", "매개변수 제약", 70).track_focus(&self.parameters_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.open_target_parameter_constraints(window, cx))))
                .child(control("target-constraints-connections-open", "기대 연결과 분리", 71).track_focus(&self.connections_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.open_connections(window, cx))))
                .child(control("target-constraints-manufacturing-open", "제조 규칙", 72).track_focus(&self.manufacturing_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.open_manufacturing_rules(window, cx))))
                .child(control("target-constraints-rule-results-open", "검사 결과", 73).track_focus(&self.results_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.open_rule_results(true, window, cx)))))
            .when_some(pending, |panel, pending| panel.child(label("target-rule-pending", format!("적용한 미저장 개정 {pending}"))))
            .when_some(self.error.as_deref(), |panel, error| panel.child(div().id("target-rule-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(label("target-constraints-target", format!("목표 · {name} · {target_id}")))
            .child(label("target-constraints-revision", format!("저장 개정 {revision}")))
            .when(self.history.report.is_none() && self.history.warning.is_none(), |panel|
            {
                panel.child(label("target-constraints-evaluation", evaluation.to_owned()))
            })
            .child(label("target-constraints-manufacturing-profile", format!("연결 제조 규칙 · {profile}")))
            .when(self.history.report.is_some(), |panel| panel.child(self.render_check(pending.is_none(), cx)))
            .when(self.history.warning.is_some(), |panel| panel.child(self.render_check_history(cx)))
            .when(self.history.report.is_some() || self.history.warning.is_some(), |panel|
            {
                panel.child(section_title("현재 저장 개정의 기판 한계"))
            })
            .child(quantities)
            .when(!sources.is_empty(), |panel| panel.child(section_title("제약 출처"))
                .children(sources.iter().enumerate().filter_map(|(index, source)| {
                    Some(label(format!("target-constraints-source-{index}"), source.as_str()?.to_owned()))
                })))
    }
}

impl TargetBandView
{
    pub(super) fn constraints_button(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        control("target-constraints-open", "목표 제약", 105).track_focus(&self.constraints_focus)
            .on_click(cx.listener(|view, _, window, cx| view.open_target_constraints(window, cx)))
    }
}

impl Workspace
{
    pub(super) fn open_target_constraints(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(target) = band.selected()
            {
                match self.project.desktop_saved_target_constraints(band.revision, target)
                {
                    Ok(report) =>
                    {
                        let return_focus = cx.focus_handle().tab_index(65).tab_stop(true);
                        self.scroll.set_offset(Default::default());
                        return_focus.focus(window, cx);
                        let edit_focus = cx.focus_handle().tab_index(66).tab_stop(true);
                        let check_focus = std::array::from_fn(|index| crate::workspace::FocusTarget::new(140 + index as isize, window, cx));
                        let mut constraints = TargetConstraints
                        {
                            report, return_focus, edit_focus, check_focus, draft: None, error: None,
                            parameters_focus: cx.focus_handle().tab_index(70).tab_stop(true), parameters: None,
                            connections_focus: cx.focus_handle().tab_index(71).tab_stop(true),
                            manufacturing_focus: cx.focus_handle().tab_index(72).tab_stop(true),
                            results_focus: cx.focus_handle().tab_index(73).tab_stop(true),
                            previous_check_focus: crate::workspace::FocusTarget::new(68, window, cx),
                            next_check_focus: crate::workspace::FocusTarget::new(69, window, cx),
                            input_focus: crate::workspace::FocusTarget::new(145, window, cx),
                            history: CheckHistory::open(&self.project, target), selected_check: None,
                        };
                        constraints.select_first_check();
                        band.constraints = Some(constraints);
                    }
                    Err(error) => band.edit_error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }

    fn close_target_constraints(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            band.constraints = None;
            self.scroll.set_offset(Default::default());
            band.constraints_focus.focus(window, cx);
            cx.notify();
        }
    }
}

impl Workspace
{
    fn begin_target_constraint_edit(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            && rules.draft.is_none() && rules.parameters.is_none()
        {
            if uuid(&rules.report["revision_id"]) == Some(self.project.head())
            {
                rules.error = None;
                self.scroll.set_offset(Default::default());
                rules.draft = Some(ConstraintDraft::new(&rules.report["fields"], index, self.scroll.clone(), window, cx));
            }
            else
            {
                rules.error = Some("먼저 미저장 개정을 저장하거나 복구에서 검토하십시오.".to_owned());
            }
            cx.notify();
        }
    }

    fn set_constraint_mode(&mut self, command: Uuid, index: usize, mode: LimitMode, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(draft) = &mut rules.draft && draft.command == command
            {
                draft.set_mode(index, mode, window, cx);
                rules.error = None;
                cx.notify();
            }
        }
    }

    fn set_constraint_manufacturing(&mut self, command: Uuid, index: usize, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(draft) = &mut rules.draft && draft.command == command
            {
                draft.set_manufacturing(index);
                rules.error = None;
                cx.notify();
            }
        }
    }

    fn apply_target_constraints(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(rules) = &mut band.constraints
                && let Some(draft) = &mut rules.draft && draft.command == command
            {
                let result = (||
                {
                    let expected = uuid(&rules.report["revision_id"]).ok_or(Error::Integrity("목표 제약의 저장 개정이 없습니다."))?;
                    let target = uuid(&rules.report["target_id"]).ok_or(Error::Integrity("제약을 작성할 목표가 없습니다."))?;
                    let (values, reason) = draft.changes(cx)?;
                    if !draft.check_inputs(window, cx)
                    {
                        return Ok(None);
                    }
                    let receipt = self.project.apply_desktop_target_constraints(expected, target, draft.command, &values, &reason)?;
                    Ok::<_, Error>(Some((target, receipt.new_revision)))
                })();
                match result
                {
                    Ok(None) => rules.error = None,
                    Ok(Some((target, revision))) =>
                    {
                        rules.draft = None;
                        rules.error = None;
                        band.pending = Some(revision);
                        band.pending_selection = Some(target);
                        band.pending_constraints = true;
                        self.scroll.set_offset(Default::default());
                        if let Some(focus) = &self.save_revision_focus
                        {
                            focus.focus(window, cx);
                        }
                    }
                    Err(error) => rules.error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }

    fn cancel_target_constraint_edit(&mut self, command: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            && let Some(draft) = rules.draft.take_if(|draft| draft.command == command)
        {
            let from_check = draft.from_check;
            rules.error = None;
            self.scroll.set_offset(Default::default());
            if from_check
            {
                rules.input_focus.focus(window, cx);
            }
            else
            {
                rules.edit_focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    pub(in crate::workspace) fn target_constraints_save_focus(&self) -> Option<FocusHandle>
    {
        let band = self.target_band.as_ref()?;
        if self.pane != Pane::TargetBand
        {
            return None;
        }
        if let Some(manufacturing) = band.manufacturing.as_ref().filter(|manufacturing| manufacturing.applied().is_some())
        {
            return Some(manufacturing.save_focus());
        }
        if let Some(connections) = band.connections.as_ref().filter(|connections| connections.applied().is_some())
        {
            return Some(connections.save_focus());
        }
        if band.pending_constraints
        {
            let focus = band.constraints.as_ref().map_or(&band.constraints_focus, |rules| {
                rules.parameters.as_ref().map_or(&rules.edit_focus, |parameters| &parameters.edit_focus)
            });
            return Some(focus.clone());
        }
        None
    }

    /// @brief 실제 저장된 제약 개정과 겹치지 않는 D10 초안의 기준을 같은 목표에서 이어 간다.
    pub(in crate::workspace) fn update_saved_target_constraints(&mut self) -> Result<()>
    {
        let saved = self.project.saved_revision();
        if let Some(band) = &mut self.target_band
        {
            if band.pending_constraints && band.pending == Some(saved)
            {
                let target = band.pending_selection.ok_or(Error::Integrity("저장한 목표 제약의 편집 대상이 없습니다."))?;
                band.refresh_rule_panels(&self.project, saved, Some(target))?;
                band.pending = None;
                band.pending_selection = None;
                band.pending_constraints = false;
            }
            if band.manufacturing.as_ref().is_some_and(|view| view.applied() == Some(saved))
            {
                band.refresh_rule_panels(&self.project, saved, band.selected())?;
                if let Some(view) = &mut band.manufacturing
                {
                    view.refresh_saved(&self.project, saved)?;
                }
            }
            if band.connections.as_ref().is_some_and(|view| view.applied() == Some(saved))
            {
                band.refresh_rule_panels(&self.project, saved, band.selected())?;
                if let Some(view) = &mut band.connections
                {
                    view.refresh_saved(&self.project, saved, None)?;
                }
            }
        }
        Ok(())
    }
}

impl TargetBandView
{
    pub(super) fn refresh_rule_panels(&mut self, project: &Project, saved: Uuid, target: Option<Uuid>) -> Result<()>
    {
        let report = project.desktop_saved_target(self.selected().or(target));
        if let Some(rules) = &mut self.constraints
        {
            let selected = uuid(&rules.report["target_id"]).ok_or(Error::Integrity("열린 목표 제약의 대상이 없습니다."))?;
            if report.as_ref().is_ok_and(|report| rows(&report["items"]).iter().any(|row| uuid(&row["id"]) == Some(selected)))
            {
                rules.report = project.desktop_saved_target_constraints(saved, selected)?;
                if let Some(parameters) = &mut rules.parameters
                {
                    parameters.refresh_saved(project, saved, selected)?;
                }
            }
            else if report.is_ok()
            {
                self.constraints = None;
            }
        }
        if let (Some(draft), Some(target)) = (&mut self.draft, target)
        {
            draft.rebase_after_constraints(self.revision, saved, target);
        }
        self.report = report;
        self.revision = saved;
        Ok(())
    }
}
