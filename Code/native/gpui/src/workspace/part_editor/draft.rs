//! @brief 배치 수량의 초점, 미정 표시와 한글 변경 사유의 조합 상태를 관리한다.

use super::model::{Fields, POSE};
use super::Workspace;
use crate::note::Note;
use crate::scroll_target::Target;
use gpui::{App, Context, Div, Entity, FocusHandle, ScrollHandle, Subscription, Window, div, prelude::*};
use tracewave_core::{Error, Result};

/// @brief 입력과 탭 이동 시 사용할 스크롤 위치를 함께 보관한다.
pub(super) struct Input
{
    key: &'static str,
    note: Entity<Note>,
    target: Target,
    scroll: ScrollHandle,
}

/// @brief 사용자가 변경한 값은 검토·적용 전까지 프로젝트와 독립적으로 유지한다.
pub(super) struct Draft
{
    pub pose: [Input; 4],
    pub flags: [bool; 3],
    pub reason: Input,
    pub switches: [Target; 3],
    resume: FocusHandle,
    _watches: Vec<Subscription>,
}

impl Input
{
    /// @brief 화면에 표시한 단위와 입력의 접근성 이름을 일치시킨다.
    pub(super) fn new(key: &'static str, title: &'static str, value: String, order: isize,
        scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let note = cx.new(|cx| Note::new(format!("part-{key}"), title, cx)
            .with_value(value).select_initial_value().with_tab_index(order));
        Self
        {
            key,
            target: Target::new(note.read(cx).focus.clone(), window, cx),
            scroll: scroll.clone(),
            note,
        }
    }

    /// @brief 조합 중의 글자는 완성된 명령으로 읽지 않는다.
    pub(super) fn value(&self, cx: &App) -> Result<String>
    {
        self.note.read(cx).committed_value().map(str::to_owned)
            .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 검토하십시오."))
    }

    /// @brief 원본 검사가 끝나면 새 물체 이름으로 초점을 옮긴다.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.target.focus.focus(window, cx);
    }

    /// @brief 좁은 화면에서도 초점을 따라 입력을 노출한다.
    pub(super) fn row(&self) -> Div
    {
        let row = div().id(format!("part-{}-row", self.key)).min_w_0().w_full().child(self.note.clone());
        self.target.track(&self.scroll, row).w_full()
    }
}

impl Draft
{
    /// @brief 물체를 다시 선택하거나 입력을 초기화하면 전용 사유 칸도 새로 만들어진다.
    pub(super) fn id(&self) -> gpui::EntityId
    {
        self.reason.note.entity_id()
    }

    /// @brief 기록한 수량 표시값은 반올림하거나 재계산하지 않는다.
    pub(super) fn new(fields: &Fields, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let pose = std::array::from_fn(|index|
        {
            let (key, title) = POSE[index];
            Input::new(key, title, fields.pose[index].clone(), 20 + index as isize, scroll, window, cx)
        });
        let reason = Input::new("reason", "외부 물체 변경 사유", String::new(), 27, scroll, window, cx);
        let switches = std::array::from_fn(|index|
        {
            let handle = cx.focus_handle().tab_index(24 + index as isize).tab_stop(true);
            Target::new(handle, window, cx)
        });
        let watches = pose.iter().map(|input| &input.target).chain(&switches).chain([&reason.target])
            .map(|target|
            {
                let handle = target.focus.clone();
                cx.on_focus(&target.focus, window, move |workspace, _, _|
                {
                    if let Some(editor) = &mut workspace.part_editor
                    {
                        editor.draft.resume = handle.clone();
                    }
                })
            }).collect();
        Self
        {
            resume: pose[0].target.focus.clone(),
            pose,
            flags: fields.flags,
            reason,
            switches,
            _watches: watches,
        }
    }

    /// @brief 검토, 적용과 이탈 확인에 같은 입력을 사용한다.
    pub(super) fn current(&self, cx: &App) -> Result<Fields>
    {
        let mut pose = [String::new(), String::new(), String::new(), String::new()];
        for (value, input) in pose.iter_mut().zip(&self.pose)
        {
            *value = input.value(cx)?;
        }
        Ok(Fields
        {
            pose,
            flags: self.flags,
            reason: self.reason.value(cx)?,
        })
    }

    /// @brief 목록이나 이탈 단추를 눌러도 이 물체에서 마지막으로 편집한 위치를 유지한다.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.resume.focus(window, cx);
    }
}
