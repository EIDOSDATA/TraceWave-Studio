//! @brief 부모 개정 구간을 차례로 탐색하고 한 번 선택했던 변경으로 초점을 되돌린다.

use super::*;

impl Workspace
{
    /// @brief 같은 속성 초안에서 연 변경 이력에만 키 입력과 단추 동작을 전달한다.
    fn active_history(&mut self) -> Option<&mut View>
    {
        let view = self.geometry_properties.as_mut()?.source.as_mut()?;
        if view.page != Page::History || view.picking.is_some() || self.project.head() != view.revision
        {
            return None;
        }
        Some(&mut view.history)
    }

    /// @brief 위아래와 처음·끝 키는 현재 구간을, 좌우 키는 인접 부모 구간을 탐색한다.
    pub(super) fn history_key(&mut self, frame: Frame, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift || !frame.accepts(self)
        {
            return;
        }
        let Some(history) = self.active_history() else
        {
            return;
        };
        let count = rows(&history.page["rows"]).len();
        let focused = history.entries.iter().position(|entry| entry.handle().is_focused(window));
        let index = focused.unwrap_or(history.selection.index);
        let key = event.keystroke.key.as_str();
        let next = match key
        {
            "left" | "right" =>
            {
                self.page_geometry_history(key == "right", window, cx);
                cx.stop_propagation();
                return;
            }
            "up" => index.saturating_sub(1),
            "down" => (index + 1).min(count.saturating_sub(1)),
            "home" => 0,
            "end" => count.saturating_sub(1),
            "enter" if focused.is_none() => index,
            _ => return,
        };
        if let Some(change) = Change::read(&history.page, next)
        {
            self.select_history(change, key == "enter", window, cx);
            cx.stop_propagation();
        }
    }

    /// @brief 방향키는 행에 머물고 실행 명령은 상세 제목으로 이동한다.
    pub(super) fn select_history(&mut self, change: Change, detail: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(history) = self.active_history() else
        {
            return;
        };
        if !history.choose(change)
        {
            return;
        }
        if detail
        {
            history.detail.focus(window, cx);
        }
        else
        {
            history.entries[change.index].focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 복귀 명령은 선택을 변경하지 않으며 현재 상세가 가리키는 행만 다시 표시한다.
    pub(super) fn return_to_change(&mut self, token: Uuid, change: Change, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(history) = self.active_history() else
        {
            return;
        };
        if history.selection.current(token, change, &history.page).is_some()
            && let Some(entry) = history.entries.get(change.index)
        {
            entry.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 화면에 표시된 변경 한 건의 원문만 복사하고 같은 행에서만 성공을 알린다.
    pub(super) fn copy_change(&mut self, token: Uuid, change: Change, cx: &mut Context<Self>)
    {
        let Some(history) = self.active_history() else
        {
            return;
        };
        if history.selection.copy(token, change, &history.page, |item| cx.write_to_clipboard(item))
        {
            cx.notify();
        }
    }

    /// @brief 다음 구간을 읽지 못하면 선택 정보와 현재 페이지를 교체하지 않는다.
    pub(super) fn page_geometry_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.geometry_properties else
        {
            return;
        };
        let Some(view) = editor.source.as_mut().filter(|view| view.page == Page::History
            && view.picking.is_none() && view.revision == self.project.head()) else
        {
            return;
        };
        let history = &mut view.history;
        let offset = if older
        {
            history.page["next_offset"].as_u64().and_then(|value| usize::try_from(value).ok())
        }
        else
        {
            history.previous.last().copied()
        };
        let Some(offset) = offset else
        {
            return;
        };
        match self.project.desktop_geometry_history(view.revision, editor.geometry, offset)
        {
            Ok(page) =>
            {
                if older
                {
                    history.previous.push(history.offset);
                }
                else
                {
                    history.previous.pop();
                }
                history.offset = offset;
                let selected = history.choices.get(&offset).and_then(|id|
                {
                    rows(&page["rows"]).iter().position(|row| row["revision_id"].as_str() == Some(id.as_str()))
                }).unwrap_or_default();
                history.page = page;
                history.selection = Selection::new(selected);
                view.frame = Frame::new();
                history.heading.focus(window, cx);
                view.notice = None;
            }
            Err(error) => view.notice = Some((error.to_string(), true)),
        }
        cx.notify();
    }
}
