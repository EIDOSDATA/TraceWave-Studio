//! @brief 가져오기 검토표에서 현재 채널과 열을 유지하며 원문 표본 번호로 이동한다.

mod controls;

use super::{Draft, ImportView, Position, ROWS_PER_PAGE, Reader, Workspace};
use crate::note::Note;
use crate::result_view::{import::visit::Visit, sample_cursor::sample_index};
use gpui::{App, Context, Entity, FocusHandle, Window};
use std::cell::OnceCell;

/// @brief 표의 위치를 바꾸거나 같은 자료를 다시 열면 이전 입력과 오류를 만료한다.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Selection
{
    visit: Visit,
    channel: [usize; 2],
    position: Position,
}

impl Selection
{
    /// @brief 한 쪽에 모두 보이는 표와 재검토가 필요한 원본에는 별도 이동 칸을 두지 않는다.
    fn current(visit: Visit, draft: &Draft) -> Option<Self>
    {
        let position = draft.samples.position;
        let count = draft.sample_count();
        if count <= ROWS_PER_PAGE || position.row >= count
        {
            return None;
        }
        Some(Self { visit, channel: draft.channel, position })
    }
}

pub(in crate::result_view::import) struct Jump
{
    selection: Selection,
    input: OnceCell<Entity<Note>>,
    issue: Option<String>,
}

impl ImportView
{
    /// @brief 입력 중에는 같은 편집기를 유지하고 행·열·채널·방문이 달라질 때만 새 번호를 채운다.
    pub(in crate::result_view::import) fn prepare_jump(&mut self, ready: bool)
    {
        let Some(selection) = self.draft.as_ref().filter(|_| ready)
            .and_then(|draft| Selection::current(self.visit, draft)) else
        {
            self.jump = None;
            return;
        };
        if self.jump.as_ref().is_none_or(|jump| jump.selection != selection)
        {
            self.jump = Some(Jump { selection, input: OnceCell::new(), issue: None });
        }
    }

    /// @brief 표에서 누른 첫 숫자로 기존 번호를 대체하고 다음 글자부터는 입력기로 넘긴다.
    pub(super) fn begin_jump(&mut self, digit: &str, cx: &mut App) -> Option<FocusHandle>
    {
        let jump = self.jump.as_mut()?;
        let input = jump.input.get()?;
        input.read(cx).committed_value()?;
        input.update(cx, |note, cx| note.replace_value(digit, cx));
        jump.issue = None;
        Some(self.jump_focus[0].handle())
    }
}

impl Reader
{
    /// @brief 번호를 검증한 뒤에만 행과 스크롤 위치를 바꾸며 취소하면 기존 선택을 그대로 둔다.
    fn move_to_number(&mut self, text: Option<&str>, count: usize) -> Result<(), String>
    {
        if let Some(text) = text
        {
            let index = sample_index(text, count)
                .ok_or_else(|| format!("표본 번호에 1부터 {count}까지의 정수를 입력하세요."))?;
            self.select_row(index);
        }
        Ok(())
    }
}

/// @brief 버튼과 키 입력이 같은 자료와 표 위치를 대상으로 할 때만 요청을 처리한다.
fn submit(workspace: &mut Workspace, input: &Entity<Note>, cancel: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let Some(text) = input.read(cx).committed_value() else
    {
        return;
    };
    let scroll = workspace.scroll.clone();
    let focus = workspace.update_results(|view, _|
    {
        let import = &mut view.import;
        let jump = import.jump.as_mut()?;
        let draft = import.draft.as_mut()?;
        if jump.input.get()? != input || Selection::current(import.visit, draft)? != jump.selection
        {
            return None;
        }
        let count = draft.sample_count();
        if let Err(message) = draft.samples.move_to_number((!cancel).then_some(text), count)
        {
            jump.issue = Some(message);
            import.jump_focus[0].reveal_after_layout(&scroll);
            return Some(import.jump_focus[0].handle());
        }
        import.jump = None;
        import.review_focus.reveal_after_layout(&scroll);
        Some(import.review_focus.handle())
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window, cx);
        if input.read(cx).focus == focus
        {
            input.update(cx, |note, cx| note.select_for_correction(window, cx));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 끝 쪽이 한 행이어도 가운데 쪽과 첫 쪽으로 같은 열을 유지하며 돌아온다.
    #[test]
    fn absolute_sample_number_preserves_column()
    {
        let mut reader = Reader::default();
        reader.position.column = 2;
        for (text, row, page) in [("101", 100, 100), (" 051 ", 50, 48), ("5", 4, 4), ("4", 3, 0), ("1", 0, 0)]
        {
            reader.move_to_number(Some(text), 101).unwrap();
            assert_eq!(reader.position, Position { row, column: 2 });
            assert_eq!(reader.page(), page);
        }
    }

    /// @brief 입력 오류와 취소는 사용자가 선택한 칸을 바꾸지 않고 원래 총 개수를 안내한다.
    #[test]
    fn invalid_numbers_and_cancel_preserve_sample()
    {
        let mut reader = Reader::default();
        let initial = Position { row: 50, column: 7 };
        reader.position = initial;
        for text in ["0", "102", "1.1", "+2", "-3", "", "한", "1 2", "18446744073709551616"]
        {
            assert!(reader.move_to_number(Some(text), 101).unwrap_err().contains("1부터 101까지"));
            assert_eq!(reader.position, initial);
        }
        reader.move_to_number(None, 101).unwrap();
        assert_eq!(reader.position, initial);
        assert_eq!(reader.page(), 48);
    }
}
