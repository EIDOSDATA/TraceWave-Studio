//! @brief 저장한 매개변수의 수식, 평가값과 선택 목표의 제약을 조회한다.

use super::{Workspace, control, field, label, project_field, rows, section_title, source_status, text, uuid};
use super::{draft::LimitMode, parameter_check::ParameterField, parameter_draft::ParameterDraft,
    related_conductors::RelatedConductors};
use crate::{scroll_target::Target, workspace::navigation_control};
use super::super::rule_results::LinkedForm;
use gpui::{Context, Div, FocusHandle, Pixels, Role, ScrollAnchor, ScrollHandle, Subscription, Window,
    div, prelude::*, px, relative, rgb};
use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

const PAGE_SIZE: usize = 12;
pub(super) const PAIRED_WIDTH: f32 = 1150.;

pub(super) struct ParameterConstraints
{
    pub(super) report: Value,
    offset: usize,
    board: FocusHandle,
    pub(super) edit_focus: FocusHandle,
    pub(super) scroll: ScrollHandle,
    pub(super) corrections: [Target; 3],
    choices: [Target; PAGE_SIZE],
    edit: Target,
    run: Target,
    pub(super) check_focus: FocusHandle,
    pub(super) check_anchor: ScrollAnchor,
    _check_subscription: Subscription,
    pub(super) conductors: RelatedConductors,
    draft: Option<ParameterDraft>,
    from_results: bool,
    previous: FocusHandle,
    next: FocusHandle,
}

impl ParameterConstraints
{
    /// @brief 한 열로 바뀌면 검사 결과에 초점이 갈 때 보고서의 시작 지점을 노출한다.
    fn new(report: Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let check_focus = cx.focus_handle().tab_index(140).tab_stop(true);
        let check_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscription = crate::workspace::scroll_focus_if(&check_focus, &check_anchor,
            |window| window.viewport_size().width < px(PAIRED_WIDTH), window, cx);
        let edit_focus = cx.focus_handle().tab_index(94).tab_stop(true);
        let mut target = |index| Target::new(cx.focus_handle().tab_index(index).tab_stop(true), window, cx);
        Self
        {
            choices: std::array::from_fn(|i| target(75 + i as isize)),
            corrections: std::array::from_fn(|index| target(141 + index as isize)),
            run: target(95),
            edit: Target::new(edit_focus.clone(), window, cx),
            scroll: scroll.clone(),
            report,
            offset: 0,
            board: cx.focus_handle().tab_index(66).tab_stop(true),
            edit_focus,
            check_focus,
            check_anchor,
            _check_subscription: subscription,
            conductors: RelatedConductors::new(cx),
            draft: None,
            from_results: false,
            previous: cx.focus_handle().tab_index(92).tab_stop(true),
            next: cx.focus_handle().tab_index(93).tab_stop(true),
        }
    }

    pub(super) fn conductor_items(&self) -> &Value
    {
        &self.report["selection"]["related_conductors"]
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    pub(super) fn refresh_saved(&mut self, project: &Project, saved: Uuid, target: Uuid) -> Result<()>
    {
        let selection = uuid(&self.report["selection"]["id"]);
        self.report = project.desktop_saved_target_parameter_constraints(saved, target, selection)?;
        self.conductors.reset();
        Ok(())
    }

    /// @brief 왼쪽 저장값과 오른쪽 검사 당시의 판정을 독립적으로 읽고 작은 창은 한 열로 배치한다.
    pub(super) fn render(&self, back: &FocusHandle, error: Option<&str>, pending: Option<Uuid>,
        inspection: Option<Div>, width: Pixels, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.draft
        {
            return draft.render(super::draft_context::parameter(&self.report), error, cx);
        }
        let revision = text(&self.report["revision_id"]);
        let target = text(&self.report["target_name"]);
        let panel = div().w_full().flex().flex_col().gap_2().child(section_title("매개변수 제약"))
            .child(div().flex().flex_wrap().gap_2()
                .when(!self.from_results, |row| row.child(control("target-constraints-back", "성능 기준으로 돌아가기", 65).track_focus(back)
                    .on_click(cx.listener(|view, _, window, cx| view.close_target_constraints(window, cx)))))
                .child(control("target-parameters-board",
                    if self.from_results { "검사 결과로 돌아가기" } else { "기판 제약으로 돌아가기" }, 66).track_focus(&self.board)
                    .on_click(cx.listener(|view, _, window, cx| view.close_target_parameter_constraints(window, cx)))))
            .child(label("target-parameters-target", format!("목표 · {target} · {}", text(&self.report["target_id"]))))
            .child(label("target-parameters-revision", format!("저장 개정 {revision}")))
            .when_some(pending, |panel, pending| panel.child(label("target-parameter-rule-pending", format!("적용한 미저장 개정 {pending}"))))
            .when_some(error, |panel, error| panel.child(div().id("target-parameters-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())));
        let items = rows(&self.report["items"]);
        if items.is_empty()
        {
            return panel.child(label("target-parameters-empty", "저장 개정에 매개변수가 없습니다.".to_owned()))
                .when_some(inspection, |panel, history| panel.child(history));
        }
        let selected = uuid(&self.report["selection"]["id"]);
        let end = (self.offset + PAGE_SIZE).min(items.len());
        let inputs = div().min_w_0().flex().flex_col().gap_2()
            .child(label("target-parameters-count", format!("매개변수 {}~{end}번 · 총 {}개", self.offset + 1, items.len())))
            .child(div().id("target-parameters-list").accessibility_id("target-parameters-list").role(Role::Group).aria_label("저장 매개변수")
                .flex().flex_wrap().gap_2().children(items[self.offset..end].iter().enumerate().filter_map(|(index, item)|
                {
                    let id = uuid(&item["id"])?;
                    let name = item["name"].as_str()?.to_owned();
                    let active = selected == Some(id);
                    let target = self.choices.get(index)?;
                    let choice = navigation_control(format!("target-parameter-option-{id}"), &name, 75 + index as isize, active)
                        .track_focus(&target.focus)
                        .on_click(cx.listener(move |view, _, _, cx| view.select_target_parameter(id, cx)));
                    Some(target.track(&self.scroll, choice))
                })))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.offset > 0, |panel| panel.child(control("target-parameters-prev", "이전 매개변수", 92).track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.page_target_parameters(true, window, cx)))))
                .when(end < items.len(), |panel| panel.child(control("target-parameters-next", "다음 매개변수", 93).track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.page_target_parameters(false, window, cx))))))
            .when(pending.is_none() && selected.is_some(), |panel| panel.child(div().flex().flex_wrap().gap_2()
                .child(self.edit.track(&self.scroll, control("target-parameter-edit", "매개변수 한계 편집", 94)
                    .track_focus(&self.edit_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_parameter_constraint_at(None, window, cx)))))
                .child(self.run.track(&self.scroll, control("target-parameter-check-run", "매개변수 제약 검사", 95)
                    .track_focus(&self.run.focus)
                    .on_click(cx.listener(|view, _, window, cx| view.run_target_constraint_check(window, cx)))))));
        match inspection
        {
            Some(result) if width >= px(PAIRED_WIDTH) => panel.child(div().w_full().flex().items_start().gap_3()
                .child(inputs.w(relative(0.36)).child(self.render_selected())).child(result.flex_1().min_w_0())),
            Some(result) => panel.child(inputs).child(result).child(self.render_selected()),
            None => panel.child(inputs).child(self.render_selected()),
        }
    }

    fn render_selected(&self) -> gpui::Stateful<Div>
    {
        let selection = &self.report["selection"];
        let name = text(&selection["name"]);
        let stored = &selection["evaluated"];
        let value = stored["value"].as_str().filter(|value| !value.is_empty());
        let display = super::draft_context::parameter_value(value.unwrap_or_default(), text(&stored["unit"]));
        let input = if let Some(formula) = selection["expression"].as_str()
        {
            format!("표현식 · {formula}")
        }
        else if value.is_some()
        {
            "입력 방식 · 직접 입력".to_owned()
        }
        else
        {
            "입력 방식 · 미정".to_owned()
        };
        let bindings = rows(&selection["bindings"]);
        let fields = &selection["fields"];
        let bounds = div().id("target-parameter-bounds").accessibility_id("target-parameter-bounds")
            .role(Role::Group).aria_label("선택 목표의 매개변수 제약").flex().flex_col().gap_2()
            .child(section_title("현재 저장 개정의 제약")).children(["minimum", "maximum"].into_iter().map(|key|
            {
                let description = format!("{key}.value");
                let name = text(&project_field(fields, &description)["label"]);
                let value = match text(field(fields, &format!("{key}.mode")))
                {
                    "value" => super::draft_context::parameter_value(
                        text(field(fields, &description)), text(field(fields, &format!("{key}.unit")))),
                    "missing" => "한계 미정".to_owned(),
                    _ => "적용 안 함".to_owned(),
                };
                div().flex().flex_col().gap_1()
                    .child(label(format!("target-parameter-bound-{key}"), format!("{name} · {value}")))
                    .children(rows(field(fields, &format!("{key}.source_refs"))).iter().enumerate().filter_map(|(index, source)| {
                        Some(label(format!("target-parameter-bound-{key}-source-{index}"), source.as_str()?.to_owned()))
                    }))
            }))
            .child(label("target-parameter-integer", format!("정수 제약 · {}",
                if field(fields, "integer") == &Value::Bool(true) { "사용" } else { "적용 안 함" })))
            .children(rows(field(fields, "source_refs")).iter().enumerate().filter_map(|(index, source)| {
                Some(label(format!("target-parameter-bound-source-{index}"), source.as_str()?.to_owned()))
            }));
        div().id("target-parameter-selection").accessibility_id("target-parameter-selection").role(Role::Group)
            .aria_label(name.to_owned()).flex().flex_col().gap_2()
            .child(section_title(name))
            .child(label("target-parameter-value", format!("현재 평가값 · {display}")))
            .child(label("target-parameter-expression", input))
            .child(label("target-parameter-value-status", source_status(text(&stored["status"])).to_owned()))
            .when_some(stored["display_note"].as_str().filter(|value| !value.is_empty()), |panel, note| {
                panel.child(label("target-parameter-value-note", note.to_owned()))
            })
            .children(bindings.iter().enumerate().map(|(index, binding)| {
                label(format!("target-parameter-binding-{index}"), format!("변수 {} · {}", text(&binding["symbol"]), text(&binding["name"])))
            }))
            .children(rows(&stored["sources"]).iter().enumerate().filter_map(|(index, source)| {
                Some(label(format!("target-parameter-value-source-{index}"), source.as_str()?.to_owned()))
            }))
            .child(div().p_2().border_1().border_color(rgb(0xd0d8e3)).child(bounds))
    }

    fn page(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let last = rows(&self.report["items"]).len().saturating_sub(1) / PAGE_SIZE * PAGE_SIZE;
        self.offset = if backwards { self.offset.saturating_sub(PAGE_SIZE) } else { (self.offset + PAGE_SIZE).min(last) };
        if self.offset == 0
        {
            self.next.focus(window, cx);
        }
        else if self.offset == last
        {
            self.previous.focus(window, cx);
        }
    }
}

impl Workspace
{
    pub(super) fn open_target_parameter_constraints(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let (Some(revision), Some(target)) = (uuid(&rules.report["revision_id"]), uuid(&rules.report["target_id"]))
            {
                match self.project.desktop_saved_target_parameter_constraints(revision, target, None)
                {
                    Ok(report) =>
                    {
                        let parameters = ParameterConstraints::new(report, &self.scroll, window, cx);
                        parameters.board.focus(window, cx);
                        self.scroll.set_offset(Default::default());
                        rules.parameters = Some(parameters);
                        rules.error = None;
                    }
                    Err(error) => rules.error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }

    /// @brief 검사에 기록된 매개변수의 한계 또는 정수 조건에 기존 편집 초점을 둔다.
    pub(in crate::workspace::target_band) fn open_parameter_from_rule_results(
        &mut self, revision: Uuid, target: Uuid, parameter: Uuid, field: ParameterField, window: &mut Window, cx: &mut Context<Self>,
    ) -> Result<()>
    {
        let report = self.project.desktop_saved_target_parameter_constraints(revision, target, Some(parameter))?;
        if uuid(&report["selection"]["id"]) != Some(parameter)
        {
            return Err(Error::Conflict("검사에 기록된 매개변수가 저장 개정에 없습니다."));
        }
        let band = self.target_band.as_ref().ok_or(Error::Conflict("검사 목표가 선택되지 않았습니다."))?;
        if band.selected() != Some(target)
        {
            return Err(Error::Conflict("검사에 기록된 목표를 선택하십시오."));
        }
        if band.constraints.is_none()
        {
            self.open_target_constraints(window, cx);
        }
        let rules = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            .ok_or(Error::Conflict("검사 목표의 제약을 열 수 없습니다."))?;
        let mut parameters = ParameterConstraints::new(report, &self.scroll, window, cx);
        parameters.from_results = true;
        if let Some(index) = rows(&parameters.report["items"]).iter().position(|item| uuid(&item["id"]) == Some(parameter))
        {
            parameters.offset = (index / PAGE_SIZE) * PAGE_SIZE;
        }
        rules.parameters = Some(parameters);
        self.begin_target_parameter_constraint_at(Some(field), window, cx);
        Ok(())
    }

    fn close_target_parameter_constraints(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.return_to_rule_results(LinkedForm::Parameter, window, cx)
        {
            if let Some(band) = &mut self.target_band
            {
                if let Some(rules) = &mut band.constraints
                {
                    rules.parameters = None;
                    rules.error = None;
                }
            }
            return;
        }
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            rules.parameters = None;
            rules.error = None;
            self.scroll.set_offset(Default::default());
            rules.parameters_focus.focus(window, cx);
            cx.notify();
        }
    }

    fn select_target_parameter(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(parameters) = &mut rules.parameters
            {
                if let (Some(revision), Some(target)) = (uuid(&rules.report["revision_id"]), uuid(&rules.report["target_id"]))
                {
                    match self.project.desktop_saved_target_parameter_constraints(revision, target, Some(id))
                    {
                        Ok(report) =>
                        {
                            parameters.report = report;
                            parameters.conductors.reset();
                            rules.error = None;
                        }
                        Err(error) => rules.error = Some(error.to_string()),
                    }
                    cx.notify();
                }
            }
        }
    }

    pub(super) fn page_target_parameter_conductors(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(parameters) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            .and_then(|rules| rules.parameters.as_mut())
        {
            let count = rows(parameters.conductor_items()).len();
            parameters.conductors.page(count, backwards, window, cx);
            cx.notify();
        }
    }

    fn page_target_parameters(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(parameters) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
            .and_then(|rules| rules.parameters.as_mut())
        {
            parameters.page(backwards, window, cx);
            cx.notify();
        }
    }
}

impl Workspace
{
    pub(super) fn begin_target_parameter_constraint_at(&mut self, field: Option<ParameterField>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(parameters) = &mut rules.parameters
            {
                let selection = &parameters.report["selection"];
                if uuid(&parameters.report["revision_id"]) == Some(self.project.head()) && uuid(&selection["id"]).is_some()
                {
                    let draft = ParameterDraft::new(selection, self.scroll.clone(), window, cx);
                    draft.focus_field(field, window, cx);
                    parameters.draft = Some(draft);
                    self.scroll.set_offset(Default::default());
                    rules.error = None;
                }
                else
                {
                    rules.error = Some("선택한 매개변수와 현재 저장 개정을 확인하십시오.".to_owned());
                }
                cx.notify();
            }
        }
    }

    /// @brief 같은 위치에 다시 열린 다른 매개변수나 새 초안에 과거 클릭을 전달하지 않는다.
    pub(super) fn accepts_parameter_draft(&self, command: Uuid) -> bool
    {
        self.target_band.as_ref().and_then(|band| band.constraints.as_ref()).and_then(|rules| rules.parameters.as_ref())
            .and_then(|parameters| parameters.draft.as_ref()).is_some_and(|draft| draft.command == command)
    }

    pub(super) fn set_parameter_limit_mode(&mut self, index: usize, mode: LimitMode, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(draft) = rules.parameters.as_mut().and_then(|parameters| parameters.draft.as_mut())
            {
                draft.set_mode(index, mode, window, cx);
                rules.error = None;
                cx.notify();
            }
        }
    }

    pub(super) fn toggle_parameter_integer_constraint(&mut self, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(draft) = rules.parameters.as_mut().and_then(|parameters| parameters.draft.as_mut())
            {
                draft.toggle_integer();
                rules.error = None;
                cx.notify();
            }
        }
    }

    pub(super) fn apply_target_parameter_constraint(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(rules) = &mut band.constraints
            {
                if let Some(parameters) = &mut rules.parameters
                {
                    let result = (||
                    {
                        let draft = parameters.draft.as_mut().ok_or(Error::Conflict("열린 매개변수 제약 초안이 없습니다."))?;
                        let expected = uuid(&parameters.report["revision_id"]).ok_or(Error::Integrity("매개변수 제약의 저장 개정이 없습니다."))?;
                        let target = uuid(&parameters.report["target_id"]).ok_or(Error::Integrity("제약을 작성할 목표가 없습니다."))?;
                        let parameter = uuid(&parameters.report["selection"]["id"]).ok_or(Error::Integrity("제약을 작성할 매개변수가 없습니다."))?;
                        let (values, reason) = draft.changes(cx)?;
                        if !draft.check_inputs(window, cx)
                        {
                            return Ok(None);
                        }
                        let receipt = self.project.apply_desktop_parameter_constraint(expected, target, parameter, draft.command, &values, &reason)?;
                        Ok::<_, Error>(Some((target, receipt.new_revision)))
                    })();
                    match result
                    {
                        Ok(None) => rules.error = None,
                        Ok(Some((target, revision))) =>
                        {
                            parameters.draft = None;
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
    }

    pub(super) fn cancel_target_parameter_constraint(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.rule_results_linked_to(LinkedForm::Parameter)
        {
            self.close_target_parameter_constraints(window, cx);
            return;
        }
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            if let Some(parameters) = &mut rules.parameters
            {
                parameters.draft = None;
                rules.error = None;
                self.scroll.set_offset(Default::default());
                parameters.edit_focus.focus(window, cx);
                cx.notify();
            }
        }
    }
}
