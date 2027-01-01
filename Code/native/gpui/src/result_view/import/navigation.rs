//! @brief 가져오기 화면의 조작과 표 이동에서 키보드와 접근성 초점을 함께 유지한다.

use super::{FocusHandle, FocusTarget, ImportFormat, ROWS_PER_PAGE, Tab, Window, Workspace, array, control};
use crate::result_view::workbench::command;
use gpui::{AccessibleAction, Context, Div, Stateful, div, prelude::*};
use std::rc::Rc;

/// @brief 파일 선택·직접 편집·등록에서 마우스와 화면 읽기 프로그램의 경로를 일치시킨다.
pub(super) fn invoke(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    handler: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let action = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        handler(workspace, window, cx);
    }));
    let click = action.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| action(&(), window, cx))
}

/// @brief 마지막 페이지에서 사라진 다음 버튼 대신 이전 버튼에 초점을 돌려준다.
pub(super) fn destination(offset: usize, total: usize, limit: usize, forward: bool) -> Option<(usize, bool)>
{
    if offset >= total || limit == 0
    {
        return None;
    }
    let new_offset = if forward
    {
        offset.saturating_add(limit)
    }
    else
    {
        offset.saturating_sub(limit)
    };
    if new_offset == offset || new_offset >= total
    {
        return None;
    }
    Some((new_offset, new_offset == 0 || (forward && new_offset.saturating_add(limit) < total)))
}

/// @brief 표마다 독립적으로 이전·다음 단추에 초점을 연결한다.
pub(super) struct Pager
{
    first: isize,
    previous: FocusTarget,
    next: FocusTarget,
}

impl Pager
{
    /// @brief 표 바로 뒤의 두 순번을 사용한다.
    pub(super) fn new(first: isize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            first,
            previous: FocusTarget::new(first, window, cx),
            next: FocusTarget::new(first + 1, window, cx),
        }
    }

    /// @brief 선택할 방향에 대응하는 단추를 찾는다.
    fn target(&self, next: bool) -> &FocusTarget
    {
        if next
        {
            &self.next
        }
        else
        {
            &self.previous
        }
    }

    /// @brief 가능한 이동만 허용하며 재배치 뒤에도 조작 가능한 방향을 고른다.
    pub(super) fn shift(&self, offset: &mut usize, total: usize, limit: usize, next: bool) -> Option<FocusHandle>
    {
        let (position, direction) = destination(*offset, total, limit, next)?;
        *offset = position;
        Some(self.target(direction).handle())
    }

    /// @brief 페이지마다 실제로 표시되는 단추만 탭 순서에 올린다.
    pub(super) fn buttons(
        &self, table: Page, offset: usize, total: usize, limit: usize, cx: &mut Context<Workspace>,
    ) -> Div
    {
        div().flex().flex_wrap().gap_2().children([false, true].into_iter().filter_map(|next|
        {
            destination(offset, total, limit, next)?;
            let (id, label) = table.button(next);
            let button = control(id, label, self.first + next as isize);
            Some(self.target(next).track(command(button, cx, move |view, _|
            {
                if view.tab != Tab::Import
                {
                    return None;
                }
                let import = &mut view.import;
                match table
                {
                    Page::Header | Page::Pair => import.csv_editor.as_mut()?.move_page(table, next),
                    Page::Sample(..) | Page::Mapping =>
                    {
                        if import.csv_editor.is_some() || import.port_editor.is_some()
                        {
                            return None;
                        }
                        let draft = import.draft.as_mut()?;
                        if let Page::Sample(command, channel) = table
                        {
                            if draft.command != command || draft.channel != channel || draft.samples.page() != offset
                            {
                                return None;
                            }
                            let count = draft.sample_count();
                            let (offset, direction) = destination(offset, count, ROWS_PER_PAGE, next)?;
                            draft.samples.select_row(offset);
                            // 마지막 한 행에서 네 행으로 돌아오면 같은 단추도 도크 아래로 밀릴 수 있다.
                            let target = import.samples.target(direction);
                            target.reveal_after_layout(&import.viewport);
                            Some(target.handle())
                        }
                        else if let ImportFormat::Csv(columns) = &draft.format
                        {
                            let count = array(&columns.description().1["pairs"]).len();
                            import.mappings.shift(&mut draft.mapping_offset, count, ROWS_PER_PAGE, next)
                        }
                        else
                        {
                            None
                        }
                    }
                }
            })))
        }))
    }
}

/// @brief 검토와 직접 편집의 네 가지 페이지 대상을 구별한다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page
{
    Mapping,
    Sample(uuid::Uuid, [usize; 2]),
    Header,
    Pair,
}

impl Page
{
    /// @brief 표가 바뀌어도 기존 접근성 식별자와 단추 이름을 유지한다.
    fn button(self, next: bool) -> (&'static str, &'static str)
    {
        match (self, next)
        {
            (Self::Sample(..), false) => ("touchstone-preview-prev", "이전 검토 표본"),
            (Self::Sample(..), true) => ("touchstone-preview-next", "다음 검토 표본"),
            (Self::Mapping, false) => ("csv-mapping-prev", "이전 열 대응"),
            (Self::Mapping, true) => ("csv-mapping-next", "다음 열 대응"),
            (Self::Pair, false) => ("csv-edit-prev", "이전 복소 열 쌍"),
            (Self::Pair, true) => ("csv-edit-next", "다음 복소 열 쌍"),
            (Self::Header, false) => ("csv-header-prev", "이전 열 이름"),
            (Self::Header, true) => ("csv-header-next", "다음 열 이름"),
        }
    }
}
