//! @brief 첫 설치 환경을 요청한 화면과 이름·사유를 별도로 보존하고 저장 후 원래 도구로 돌아간다.

use super::{Action, ScenarioEditor, Workspace, creation::Checked, scroll_focus};
use crate::note::Note;
use gpui::{App, Context, Entity, FocusHandle, ScrollAnchor, ScrollHandle, Subscription, Window, prelude::*};
use tracewave_core::{Error, Result};
use uuid::Uuid;

/// @brief 설치 조건과 외부 물체에서 요청한 첫 후보는 저장해야 후속 입력을 시작할 수 있다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace) enum Origin
{
    List,
    Installation,
    Part,
}

/// @brief 작은 창에서도 키보드로 이동한 입력을 표시한다.
pub(super) struct Field
{
    pub(super) note: Entity<Note>,
    pub(super) anchor: ScrollAnchor,
    _watch: Subscription,
}

impl Field
{
    /// @brief 사용자가 입력할 때까지 빈 문자열을 유지한다.
    fn new(id: &'static str, title: &'static str, order: isize, scroll: &ScrollHandle,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let note = cx.new(|cx| Note::new(id, title, cx).with_tab_index(order));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let watch = scroll_focus(&note.read(cx).focus.clone(), &anchor, window, cx);
        Self
        {
            note,
            anchor,
            _watch: watch,
        }
    }

    /// @brief 오류나 입력 재개 시 조합하던 필드를 다시 노출한다.
    fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.note.read(cx).focus.clone().focus(window, cx);
    }
}

/// @brief 기존 후보의 전환 사유와 새 후보의 생성 사유를 공유하지 않는다.
pub(super) struct Creation
{
    pub(super) origin: Origin,
    pub(super) name: Field,
    pub(super) reason: Field,
    pub(super) checked: Option<Checked>,
    pub(super) registered: Option<Uuid>,
}

impl Creation
{
    /// @brief 조합 중인 필드를 빈 문자열이나 이전 확정값으로 처리하지 않는다.
    pub(super) fn input<'a>(&self, cx: &'a App) -> Result<(&'a str, &'a str)>
    {
        let name = self.name.note.read(cx).committed_value()
            .ok_or(Error::Conflict("시나리오 이름 조합을 먼저 확정하십시오."))?;
        let reason = self.reason.note.read(cx).committed_value()
            .ok_or(Error::Conflict("추가 사유 조합을 먼저 확정하십시오."))?;
        Ok((name, reason))
    }
}

impl ScenarioEditor
{
    /// @brief 외부 물체 화면을 닫을 때 설계에서 처음 두었던 초점으로 돌아간다.
    pub(in crate::workspace) fn set_creation_origin_focus(&mut self, focus: Option<FocusHandle>)
    {
        self.return_focus = focus;
    }

    /// @brief 검토 중이거나 조합 중인 신규 후보는 다른 설정으로 이동해도 자동 폐기하지 않는다.
    pub(super) fn unchanged(&self, cx: &App) -> bool
    {
        match &self.creation
        {
            Some(draft) => draft.checked.is_none() && draft.input(cx).ok() == Some(("", "")),
            None => self.selected.id == self.source.active && self.reason(cx).ok() == Some(""),
        }
    }

    /// @brief 활성화 초안과 새 시나리오를 한 번에 적용하지 않는다.
    pub(super) fn begin_creation(&mut self, origin: Origin, window: &mut Window, cx: &mut Context<Workspace>) -> Result<()>
    {
        if !self.unchanged(cx) || self.review.is_some() || self.applied.is_some()
        {
            return Err(Error::Conflict("전환 선택과 사유를 유지했습니다. 전환을 마치거나 취소하고 새 후보를 추가하십시오."));
        }
        let name = Field::new("scenario-new-name", "새 시나리오 이름", 19, &self.scroll, window, cx);
        let reason = Field::new("scenario-new-reason", "추가 사유", 20, &self.scroll, window, cx);
        self.scroll.set_offset(Default::default());
        name.focus(window, cx);
        self.creation = Some(Creation
        {
            origin,
            name,
            reason,
            checked: None,
            registered: None,
        });
        Ok(())
    }

    /// @brief 검토·적용·저장 단계를 분리하고 적용 후 화면 갱신이 실패해도 이중 추가를 막는다.
    pub(super) fn edit_creation(&mut self, action: Action, workspace: &mut Workspace, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<()>
    {
        let Some(draft) = &mut self.creation else
        {
            return Ok(());
        };
        match action
        {
            Action::Preview if draft.checked.is_none() && self.applied.is_none() =>
            {
                let (name, reason) = draft.input(cx)?;
                let checked = Checked::preview(&self.source, &workspace.project, name, reason);
                if checked.is_err()
                {
                    if name.trim().is_empty() || name.chars().count() > 128
                    {
                        draft.name.focus(window, cx);
                    }
                    else if reason.trim().is_empty() || reason.chars().count() > 512
                    {
                        draft.reason.focus(window, cx);
                    }
                    else
                    {
                        self.action_focus.focus(window, cx);
                    }
                }
                draft.checked = Some(checked?);
                self.scroll.set_offset(Default::default());
                self.action_focus.focus(window, cx);
            }
            Action::Edit if self.applied.is_none() =>
            {
                draft.checked = None;
                draft.name.focus(window, cx);
            }
            Action::Apply if self.applied.is_none() =>
            {
                let checked = draft.checked.as_ref().ok_or(Error::Conflict("새 시나리오를 먼저 검토하십시오."))?;
                let (name, reason) = draft.input(cx)?;
                let receipt = checked.apply(&mut workspace.project, name, reason)?;
                self.applied = Some(receipt.new_revision);
                self.scroll.set_offset(Default::default());
                self.action_focus.focus(window, cx);
                let registered = checked.registered(&workspace.project, &receipt, self.source.active);
                workspace.sync_design(false)?;
                draft.registered = Some(registered?);
            }
            Action::Stay =>
            {
                self.closing = None;
                if draft.checked.is_some()
                {
                    self.action_focus.focus(window, cx);
                }
                else if draft.reason.note.read(cx).committed_value().is_none()
                {
                    draft.reason.focus(window, cx);
                }
                else
                {
                    draft.name.focus(window, cx);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Workspace
{
    /// @brief 시나리오가 없는 저장본에서만 설치 조건 또는 STEP 검토 대신 첫 후보를 제안한다.
    pub(in crate::workspace) fn open_first_scenario(&mut self, origin: Origin,
        window: &mut Window, cx: &mut Context<Self>) -> Result<()>
    {
        let mut editor = ScenarioEditor::open(self, window, cx)?;
        if editor.source.choices.iter().any(|choice| choice.id.is_some())
        {
            return Err(Error::Conflict("저장한 시나리오가 있습니다. 설치 환경을 다시 확인하십시오."));
        }
        editor.begin_creation(origin, window, cx)?;
        self.cancel_board_drag(cx);
        self.scenario_editor = Some(editor);
        self.error = None;
        cx.notify();
        Ok(())
    }

    /// @brief 호출 초점을 복구한 다음 새로 저장된 개정에서 해당 설정을 다시 연다.
    pub(super) fn resume_after_creation(&mut self, editor: ScenarioEditor,
        window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(focus) = editor.return_focus
        {
            focus.focus(window, cx);
        }
        else
        {
            self.focus_saved_design(window, cx);
        }
        let Some(draft) = editor.creation else
        {
            return;
        };
        match draft.origin
        {
            Origin::List => self.open_scenario_editor(window, cx),
            Origin::Installation if editor.applied.is_some() => self.open_installation_editor(window, cx),
            Origin::Part => self.open_part_editor(window, cx),
            Origin::Installation => {}
        }
    }
}
