//! @brief 제조 규칙과 기판 목표에서 진단이 가리킨 한계 수량을 편집한다.

use gpui::{Context, Div, Entity, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{DesktopRuleInput, Error, Result};
use uuid::Uuid;

use crate::note::Note;
use super::{Workspace, control, label, section_title};

pub(in crate::workspace) struct RuleEditor
{
    revision: Uuid,
    command: Uuid,
    input: DesktopRuleInput,
    initial: String,
    sources: Vec<String>,
    status: &'static str,
    value: Entity<Note>,
    reason: Entity<Note>,
    applied: bool,
}

impl RuleEditor
{
    pub(in crate::workspace) fn new(revision: Uuid, input: DesktopRuleInput, fields: &[Value], cx: &mut Context<Workspace>) -> Result<Self>
    {
        let lookup = |suffix: &str, property: &str| {
            let key = format!("{}.{suffix}", input.field());
            fields.iter().find(|field| field["key"] == key).and_then(|field| field.get(property))
        };
        let required = |suffix: &str, property: &str| lookup(suffix, property).and_then(Value::as_str)
            .ok_or(Error::Integrity("규칙 수량의 원래 입력 정보가 없습니다."));
        let initial = required("value", "value")?.to_owned();
        let title = format!("{} ({})", required("value", "label")?, required("unit", "value")?);
        let status = match required("mode", "value")?
        {
            "missing" => "저장된 한계 미정",
            "not_applicable" => "저장된 한계 적용 안 함",
            _ => "저장된 한계 값",
        };
        let sources = lookup("source_refs", "value").and_then(Value::as_array).into_iter().flatten()
            .filter_map(Value::as_str).map(str::to_owned).collect();
        let value = cx.new(|cx| Note::new("problem-rule-value", title, cx).with_value(initial.clone()).with_tab_index(48));
        let reason = cx.new(|cx| Note::new("problem-rule-reason", "변경 사유", cx).with_tab_index(49));
        Ok(Self { revision, command: Uuid::new_v4(), input, initial, sources, status, value, reason, applied: false })
    }

    /// @brief 새 한계를 입력할 수량란에 포커스를 둔다.
    pub(in crate::workspace) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.value.read(cx).focus.clone().focus(window, cx);
    }

    /// @brief 검사 개정, 원래 출처와 사유를 값 입력과 함께 표시한다.
    pub(in crate::workspace) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        self.render_with(Workspace::save_problem_rule, Workspace::close_problem_rule, cx)
    }

    /// @brief 검사 결과 화면과 문제 탭이 같은 수량 입력을 각자의 돌아가기 동작과 함께 사용한다.
    pub(in crate::workspace) fn render_with(&self, apply: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
        cancel: fn(&mut Workspace, &mut Window, &mut Context<Workspace>), cx: &mut Context<Workspace>) -> Div
    {
        let save = if self.applied { "미저장 규칙 저장" } else { "적용 후 저장" };
        div().w_full().min_w_0().flex().flex_col().gap_2().border_1().border_color(rgb(0xd0d8e3)).p_3()
            .child(section_title("검사 한계 입력"))
            .child(label("problem-rule-revision", format!("검사 개정 {} · {}", self.revision, self.status)))
            .child(self.value.clone())
            .child(self.reason.clone())
            .child(div().flex().flex_wrap().gap_2()
                .child(control("apply-problem-rule", save, 50)
                    .on_click(cx.listener(move |workspace, _, window, cx| apply(workspace, window, cx))))
                .when(!self.applied, |actions| actions.child(control("cancel-problem-rule", "취소", 51)
                    .on_click(cx.listener(move |workspace, _, window, cx| cancel(workspace, window, cx))))))
            .when(!self.sources.is_empty(), |panel| panel.child(section_title("저장된 출처"))
                .children(self.sources.iter().enumerate().map(|(index, source)|
                    label(format!("problem-rule-source-{index}"), source.clone()))))
    }

    fn changes<'a>(&'a self, cx: &'a Context<Workspace>) -> Result<(&'a str, &'a str)>
    {
        let editor_value = |note: &'a Entity<Note>| note.read(cx).committed_value()
            .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 적용하십시오."));
        let value = editor_value(&self.value)?;
        if value == self.initial
        {
            return Err(Error::Conflict("변경한 규칙 입력이 없습니다."));
        }
        let reason = editor_value(&self.reason)?;
        if reason.trim().is_empty()
        {
            return Err(Error::Schema("규칙 변경 사유를 입력하십시오."));
        }
        Ok((value, reason))
    }

    /// @brief 변경을 한 번 적용하고 저장 실패 뒤에는 같은 미저장 개정을 다시 저장한다.
    pub(in crate::workspace) fn save(&mut self, workspace: &mut Workspace, cx: &Context<Workspace>) -> Result<()>
    {
        if !self.applied
        {
            let (value, reason) = self.changes(cx)?;
            workspace.project.apply_desktop_rule_value(self.revision, self.command, self.input, value, reason)?;
            self.applied = true;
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
        let Some(view) = self.problems.as_mut() else
        {
            return;
        };
        let editor = self.project.desktop_rule_quantity_fields(revision, input)
            .and_then(|fields| RuleEditor::new(revision, input, &fields, cx));
        match editor
        {
            Ok(editor) =>
            {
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
                if let Some(view) = &mut self.problems
                {
                    view.rule_editor = Some(editor);
                }
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    /// @brief 값을 적용하기 전에 닫으면 검사 개정과 선택을 그대로 복원한다.
    fn close_problem_rule(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.problems
        {
            view.rule_editor = None;
        }
        self.open_problems(window, cx);
    }
}
