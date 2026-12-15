//! @brief 부모 개정 구간을 차례로 탐색하고 한 번 선택했던 변경으로 초점을 되돌린다.

use super::*;
use super::records::CopyOutcome;
use tracewave_core::Project;

enum Action
{
    Load(Request),
    Copy(Uuid, Change),
}

impl View
{
    /// @brief 이미 오류를 알린 구간은 자동 재시도하지 않는다.
    pub(in crate::workspace::geometry_properties::source) fn open(&mut self, project: &Project,
        revision: Uuid, geometry: Uuid)
    {
        self.records.load(Request::Open, |offset|
        {
            project.desktop_geometry_history(revision, geometry, offset).map_err(|error| error.to_string())
        });
    }
}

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
        let count = rows(&history.records.page["rows"]).len();
        let focused = history.entries.iter().position(|entry| entry.handle().is_focused(window));
        let index = focused.unwrap_or(history.records.selection.index);
        let key = event.keystroke.key.as_str();
        let next = match key
        {
            "left" | "right" =>
            {
                let request = match key
                {
                    "right" => Request::Older,
                    _ => Request::Newer,
                };
                self.page_geometry_history(request, window, cx);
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
        if let Some(change) = Change::read(&history.records.page, next)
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
        if history.entries.get(change.index).is_none() || !history.records.choose(change)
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
        if history.records.selection.current(token, change, &history.records.page).is_some()
            && let Some(entry) = history.entries.get(change.index)
        {
            entry.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 다른 구간을 여는 동안에도 현재 도체와 편집 개정에 해당하는 요청만 처리한다.
    pub(super) fn page_geometry_history(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>)
    {
        self.update_history(Action::Load(request), window, cx);
    }

    /// @brief 현재 선택한 변경의 부모 원문을 확인한 뒤에만 클립보드를 갱신한다.
    pub(super) fn copy_change(&mut self, token: Uuid, change: Change, window: &mut Window, cx: &mut Context<Self>)
    {
        self.update_history(Action::Copy(token, change), window, cx);
    }

    /// @brief 구간을 바꾸거나 검증에 실패하면 이전 행의 입력을 만료시키고 설명으로 초점을 옮긴다.
    fn update_history(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>)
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
        let read = |offset|
        {
            self.project.desktop_geometry_history(view.revision, editor.geometry, offset)
                .map_err(|error| error.to_string())
        };
        let refocus = match action
        {
            Action::Load(request) =>
            {
                if !history.records.load(request, read)
                {
                    return;
                }
                true
            }
            Action::Copy(token, change) =>
            {
                match history.records.copy(token, change, read, |item| cx.write_to_clipboard(item))
                {
                    CopyOutcome::Ignored => return,
                    CopyOutcome::Copied => false,
                    CopyOutcome::Rejected => true,
                }
            }
        };
        if refocus
        {
            view.frame = Frame::new();
            history.heading.focus_after_layout(&self.scroll, window, cx);
            view.notice = None;
        }
        cx.notify();
    }
}
