//! @brief 관심 영역의 표본 번호를 직접 입력하고 단면의 같은 좌표에서 키보드 이동을 계속한다.

mod controls;
mod index;

use super::{FieldView, FocusTarget, PlaneImage, Workspace};
use crate::note::Note;
use crate::result_view::Tab;
use gpui::{App, Context, Entity, FocusHandle, ScrollHandle, Window};
use std::cell::OnceCell;

/// @brief 단면이나 선택이 바뀌면 이전 입력에 뒤늦게 도착한 명령을 무시한다.
pub(super) struct Jump
{
    input: OnceCell<Entity<Note>>,
    entry: FocusTarget,
    apply: FocusTarget,
    scroll: ScrollHandle,
    issue: Option<String>,
}

impl Jump
{
    /// @brief 기존 표본 단추 다음에 이동할 번호와 실행 단추를 배치한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            input: OnceCell::new(),
            entry: FocusTarget::new(74, window, cx),
            apply: FocusTarget::new(75, window, cx),
            scroll: scroll.clone(),
            issue: None,
        }
    }

    /// @brief 포인터, 방향키와 직접 이동 모두 새 선택에서 같은 번호로 편집을 시작한다.
    fn reset(&mut self)
    {
        self.input.take();
        self.issue = None;
    }

    /// @brief 단면에 초점이 있을 때 첫 숫자로 새 번호 입력을 시작한다.
    pub(super) fn begin(&mut self, digit: &str, cx: &mut App) -> Option<FocusHandle>
    {
        let input = self.input.get()?;
        if input.read(cx).committed_value().is_none()
        {
            return None;
        }
        self.issue = None;
        input.update(cx, |note, cx| note.replace_value(digit, cx));
        Some(self.entry.handle())
    }
}

impl FieldView
{
    /// @brief 화면에서 커서를 바꿀 때 적용 전의 번호나 이전 단면의 오류를 남기지 않는다.
    pub(super) fn set_marker(&mut self, index: usize)
    {
        self.marker = index;
        self.jump.reset();
    }
}

impl PlaneImage
{
    /// @brief 실제 단면에서 가로축이 먼저 증가하는 전체 표본 번호를 함께 표시한다.
    pub(super) fn original_number(&self, marker: usize) -> String
    {
        match index::source_number(self.region, self.dimensions, marker)
        {
            Some(number) => format!("전체 단면 {number}번"),
            None => "전체 단면 번호 확인 불가".to_owned(),
        }
    }
}

/// @brief 조합 중인 글자는 확정하지 않는다. 범위 오류를 고칠 때까지 원래 선택과 투영을 유지한다.
fn submit(workspace: &mut Workspace, input: &Entity<Note>, cancel: bool, window: &mut Window,
    cx: &mut Context<Workspace>)
{
    let Some(text) = input.read(cx).committed_value() else
    {
        return;
    };
    let focus = workspace.update_results(|view, _|
    {
        let field = &mut view.field;
        if view.tab != Tab::Field || field.jump.input.get()? != input
        {
            return None;
        }
        let region = field.image.as_ref()?.region;
        if cancel
        {
            field.jump.reset();
        }
        else
        {
            match index::parse_number(text, region)
            {
                Ok(index) => field.set_marker(index),
                Err(message) =>
                {
                    field.jump.issue = Some(message);
                    field.jump.entry.reveal_after_layout(&field.jump.scroll);
                    return Some(field.jump.entry.handle());
                }
            }
        }
        field.chart_handle()
    });
    if let Some(focus) = focus.flatten()
    {
        focus.focus(window, cx);
        cx.notify();
    }
}
