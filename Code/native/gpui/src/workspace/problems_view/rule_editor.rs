//! @brief 제조 규칙과 기판 목표에서 진단이 가리킨 한계 수량을 편집한다.

use gpui::{Context, Div, Entity, FocusHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{DesktopRuleInput, Error, Result};
use uuid::Uuid;

use crate::note::Note;
use crate::workspace::{FocusTarget, TargetDeparture};
use super::{Pane, Workspace, control, label, section_title};

mod access;
mod feedback;
mod review;
use access::Session;

/// @brief 문제표와 통합 검사표에서 수량과 오류, 적용·취소를 각각 함께 표시한다.
struct ResultFocus
{
    value: FocusTarget,
    reason: FocusTarget,
    apply: FocusTarget,
    cancel: FocusTarget,
}

pub(in crate::workspace) struct RuleEditor
{
    revision: Uuid,
    session: Rc<Session>,
    controls: Uuid,
    input: DesktopRuleInput,
    title: String,
    unit: String,
    _watches: [Subscription; 2],
    initial: String,
    sources: Vec<String>,
    status: &'static str,
    rejected: bool,
    value: Entity<Note>,
    reason: Entity<Note>,
    save_focus: FocusHandle,
    result_focus: Option<Box<ResultFocus>>,
}

impl RuleEditor
{
    /// @brief 검사에서 선택한 한계 수량의 단위와 출처를 편집 시작 시 고정한다.
    pub(in crate::workspace) fn new(revision: Uuid, input: DesktopRuleInput, fields: &[Value], cx: &mut Context<Workspace>) -> Result<Self>
    {
        let lookup = |suffix: &str, property: &str|
        {
            let key = format!("{}.{suffix}", input.field());
            fields.iter().find(|field| field["key"] == key).and_then(|field| field.get(property))
        };
        let required = |suffix: &str, property: &str| lookup(suffix, property).and_then(Value::as_str)
            .ok_or(Error::Integrity("규칙 수량의 원래 입력 정보가 없습니다."));
        let initial = required("value", "value")?.to_owned();
        let unit = required("unit", "value")?.to_owned();
        let title = format!("{} ({unit})", required("value", "label")?);
        let status = match required("mode", "value")?
        {
            "missing" => "저장된 한계 미정",
            "not_applicable" => "저장된 한계 적용 안 함",
            _ => "저장된 한계 값",
        };
        let sources = lookup("source_refs", "value").and_then(Value::as_array).into_iter().flatten()
            .filter_map(Value::as_str).map(str::to_owned).collect();
        let value = cx.new(|cx| Note::new("problem-rule-value", title.clone(), cx).with_value(initial.clone()).with_tab_index(48));
        let reason = cx.new(|cx| Note::new("problem-rule-reason", "변경 사유", cx).with_tab_index(49));
        let watches = [&value, &reason].map(|input| cx.observe(input, |_, _, cx| cx.notify()));
        Ok(Self
        {
            revision, session: Session::draft(), controls: Uuid::new_v4(), input, title, initial, sources, status, value, reason,
            result_focus: None, unit, _watches: watches, rejected: false, save_focus: cx.focus_handle().tab_index(50).tab_stop(true),
        })
    }

    /// @brief 검사 결과에서 연 입력의 초점과 교정 안내에 본문 스크롤을 연결한다.
    pub(in crate::workspace) fn in_rule_results(mut self, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        self.result_focus = Some(Box::new(ResultFocus
        {
            value: FocusTarget::for_input(self.value.read(cx).focus.clone(), window, cx),
            reason: FocusTarget::for_input(self.reason.read(cx).focus.clone(), window, cx),
            apply: FocusTarget::for_input(self.save_focus.clone(), window, cx),
            cancel: FocusTarget::new(51, window, cx),
        }));
        self
    }

    /// @brief 같은 입력란에 초점을 유지해도 경고가 새로 생기면 그 영역까지 다시 측정한다.
    pub(in crate::workspace) fn reveal_result_error(&self, scroll: &gpui::ScrollHandle)
    {
        if let Some(focus) = &self.result_focus
        {
            focus.value.reveal_after_layout(scroll);
            focus.reason.reveal_after_layout(scroll);
        }
    }

    /// @brief 적용 전에는 수량란으로, 적용한 뒤에는 같은 개정의 저장 단추로 돌아온다.
    pub(in crate::workspace) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.session.applied.is_some()
        {
            self.save_focus.focus(window, cx);
        }
        else
        {
            self.value.read(cx).focus.clone().focus(window, cx);
        }
    }

    /// @brief 검사 개정, 원래 출처와 사유를 값 입력과 함께 표시한다.
    pub(in crate::workspace) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        self.form(Pane::Problems, Workspace::save_problem_rule, Workspace::cancel_problem_rule, cx)
    }

    /// @brief 검사 결과 화면과 문제 탭이 같은 수량 입력을 각자의 돌아가기 동작과 함께 사용한다.
    pub(in crate::workspace) fn render_with(&self, apply: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
        cancel: fn(&mut Workspace, &mut Window, &mut Context<Workspace>), cx: &mut Context<Workspace>) -> Div
    {
        self.form(Pane::TargetBand, apply, cancel, cx)
    }

    /// @brief 편집기와 적용 단계마다 입력과 단추의 내부 식별자 경로만 교체한다.
    fn form(&self, pane: Pane, apply: access::Action, cancel: access::Action, cx: &mut Context<Workspace>) -> Div
    {
        let applied = self.session.applied;
        let save = if applied.is_some()
        {
            "미저장 규칙 저장"
        }
        else
        {
            "적용 후 저장"
        };
        let button = control("apply-problem-rule", save, 50).track_focus(&self.save_focus);
        let actions = div().flex().flex_wrap().gap_2()
            .child(self.bind(button, pane, apply, cx))
            .when(applied.is_none(), |actions|
            {
                let button = control("cancel-problem-rule", "취소", 51)
                    .when_some(self.result_focus.as_ref(), |button, focus| button.track_focus(&focus.cancel.handle()));
                actions.child(self.bind(button, pane, cancel, cx))
            });
        let actions = match &self.result_focus
        {
            Some(focus) => focus.apply.track_input(focus.cancel.track_input(actions)),
            None => actions,
        };
        let panel = div().id(format!("{}-{}", self.session.element_id(), self.controls))
            .w_full().min_w_0().flex().flex_col().gap_2()
            .border_1().border_color(rgb(0xd0d8e3)).p_3()
            .child(section_title("검사 한계 입력"))
            .child(label("problem-rule-revision", format!("검사 개정 {} · {}", self.revision, self.status)))
            .when(applied.is_none(), |panel|
            {
                if let Some(focus) = &self.result_focus
                {
                    let field = || div().flex().flex_col().gap_2().min_w_0();
                    let value = field().child(self.value.clone()).children(self.value_alert(cx));
                    let reason = focus.reason.track_input(field().child(self.reason.clone()).children(self.reason_alert(cx)));
                    if pane == Pane::Problems
                    {
                        // 두 경고가 함께 들어오면 잘못된 수량을 고치는 동안 빈 사유도 드러낸다.
                        let fields = field().child(value).child(reason);
                        panel.child(focus.value.track_group(fields, |parts| parts.first()))
                    }
                    else
                    {
                        panel.child(focus.value.track_input(value)).child(reason)
                    }
                }
                else
                {
                    panel.child(self.value.clone()).children(self.value_alert(cx))
                        .child(self.reason.clone()).children(self.reason_alert(cx))
                }
            })
            .when_some(applied, |panel, revision| panel
                .child(label("problem-rule-applied", format!("적용 개정 {revision} · 저장 후 다시 편집할 수 있습니다.")))
                .child(label("problem-rule-value", format!("{} · {}", self.title, self.value.read(cx).value())))
                .child(label("problem-rule-reason", format!("변경 사유 · {}", self.reason.read(cx).value()))))
            .child(actions)
            .when(!self.sources.is_empty(), |panel| panel.child(section_title("저장된 출처"))
                .children(self.sources.iter().enumerate().map(|(index, source)|
                    label(format!("problem-rule-source-{index}"), source.clone()))));
        div().w_full().min_w_0().child(panel)
    }

    /// @brief 값과 변경 사유가 모두 확정됐을 때만 코어에 전달한다.
    fn changes<'a>(&'a self, cx: &'a Context<Workspace>) -> Result<(&'a str, &'a str)>
    {
        let editor_value = |note: &'a Entity<Note>| note.read(cx).committed_value()
            .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 적용하십시오."));
        let value = editor_value(&self.value)?;
        let reason = editor_value(&self.reason)?;
        self.check_quantity(value)?;
        tracewave_core::Project::check_desktop_rule_reason(reason)?;
        Ok((value, reason))
    }

    /// @brief 변경을 한 번 적용하고 저장 실패 뒤에는 같은 미저장 개정을 다시 저장한다.
    pub(in crate::workspace) fn save(&mut self, workspace: &mut Workspace, cx: &Context<Workspace>) -> Result<()>
    {
        if self.session.applied.is_none()
        {
            let (value, reason) = self.changes(cx)?;
            let receipt = workspace.project.apply_desktop_rule_value(self.revision, self.session.command, self.input, value, reason)?;
            self.session = self.session.after_apply(receipt.new_revision);
        }
        if self.session.applied != Some(workspace.project.head())
        {
            return Err(Error::Conflict("적용한 규칙과 현재 편집 개정이 다릅니다. 적용 개정과 저장 상태를 확인하십시오."));
        }
        workspace.finish_edit()
    }
}

impl Workspace
{
    /// @brief 검사 개정과 같은 수량을 열고 사용자의 값과 사유를 기다린다.
    pub(super) fn open_rule_input_from_problem(&mut self, revision: Uuid, input: DesktopRuleInput,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.problems.as_mut().filter(|view| view.rule_editor.is_none()) else
        {
            return;
        };
        let editor = self.project.desktop_rule_quantity_fields(revision, input)
            .and_then(|fields| RuleEditor::new(revision, input, &fields, cx));
        match editor
        {
            Ok(editor) =>
            {
                let editor = editor.in_rule_results(window, cx);
                editor.focus(window, cx);
                self.scroll.set_offset(Default::default());
                view.rule_editor = Some(editor);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 단일 규칙을 개정한 뒤 저장하고, 오류가 발생하면 입력과 명령을 보관한다.
    fn save_problem_rule(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.problems.as_mut().and_then(|view| view.rule_editor.take()) else
        {
            return;
        };
        match editor.save(self, cx)
        {
            Ok(()) => self.open_problems(window, cx),
            Err(error) =>
            {
                self.error = editor.focus_error(&error, window, cx);
                editor.reveal_result_error(&self.scroll);
                if let Some(view) = &mut self.problems
                {
                    view.rule_editor = Some(editor);
                }
                cx.notify();
            }
        }
    }

    /// @brief 기존 값 그대로면 즉시 복귀하고 바뀐 수량이나 사유가 있으면 먼저 확인한다.
    fn cancel_problem_rule(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.close_problem_rule(window, cx);
        }
    }

    /// @brief 값을 적용하기 전에 닫으면 검사 개정과 선택을 그대로 복원한다.
    fn close_problem_rule(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.problems
            && view.rule_editor.as_ref().is_some_and(|editor| editor.session.applied.is_none())
        {
            view.rule_editor = None;
            self.open_problems(window, cx);
        }
    }
}
