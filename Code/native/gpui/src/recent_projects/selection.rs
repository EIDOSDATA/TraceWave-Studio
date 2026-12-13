//! @brief 최근 목록의 저장 순서는 유지하고 필터링해서 보이는 행으로만 선택과 초점을 옮긴다.

use super::*;
use gpui::{ScrollHandle, Stateful};
use crate::list_navigation::next_index;

/// @brief 코어가 허용하는 최대 12개에 배정한 초점은 검색 결과 순서와 무관하게 행 번호로 찾는다.
const MAX_RECENT: usize = 12;

pub(super) struct Rows
{
    pub(super) scroll: ScrollHandle,
    handles: Vec<FocusHandle>,
    previous: Option<usize>,
}

impl Rows
{
    /// @brief 검색에 의해 행이 숨겨져도 원래 순서의 초점 핸들을 보존한다.
    pub(super) fn new(cx: &mut Context<Studio>) -> Self
    {
        let handles = (0..MAX_RECENT).map(|index|
        {
            cx.focus_handle().tab_index(7 + index as isize).tab_stop(true)
        }).collect();
        Self { scroll: ScrollHandle::new(), handles, previous: None }
    }
}

/// @brief 한글 이름과 폴더에 흩어진 단어를 함께 검색한다.
pub(super) fn matches(name: &str, path: &str, query: &str) -> bool
{
    let name = name.to_lowercase();
    let path = path.to_lowercase();
    query.split_whitespace().all(|word|
    {
        let term = word.to_lowercase();
        name.contains(&term) || path.contains(&term)
    })
}

impl RecentProjects
{
    /// @brief 비활성 창의 접근성 탐색에서도 행과 상세 명령이 같은 프로젝트를 가리키게 한다.
    pub(crate) fn sync_focus(&mut self, window: &Window, cx: &Context<Studio>)
    {
        let focused = self.focus.handles.iter().position(|handle| handle.is_focused(window));
        if self.focus.previous == focused
        {
            return;
        }
        self.focus.previous = focused;
        if let Some(index) = focused
            && let Some(position) = self.visible(cx).iter().position(|row| *row == index)
        {
            self.selected = Some(self.projects[index].path.clone());
            self.focus.scroll.scroll_to_item(position);
        }
    }

    /// @brief 필터로 제외된 행은 건너뛰고 실제 프로젝트 번호로 초점과 상세를 연결한다.
    fn navigate(&self, index: usize, key: &str, window: &mut Window, cx: &mut Context<Studio>)
    {
        let visible = self.visible(cx);
        if let Some(position) = visible.iter().position(|row| *row == index)
            && let Some(next) = next_index(position, visible.len(), key)
            && let Some(handle) = self.focus.handles.get(visible[next])
        {
            cx.stop_propagation();
            handle.focus(window, cx);
        }
    }

    /// @brief 조합이 끝나기 전에는 부분 음절로 항목을 제거하지 않는다.
    pub(super) fn visible(&self, cx: &Context<Studio>) -> Vec<usize>
    {
        let query = self.search.read(cx).committed_value().unwrap_or_default();
        self.projects.iter().enumerate().filter_map(|(index, project)|
        {
            matches(&project.name, &display_path(&project.path), query).then_some(index)
        }).collect()
    }

    /// @brief 한 번 누르면 상세를 보고 Enter 또는 두 번 누르면 선택한 경로를 검증한다.
    pub(super) fn row(&self, index: usize, active: bool, compact: bool, cx: &mut Context<Studio>) -> Stateful<Div>
    {
        let project = &self.projects[index];
        let date = project.revision_time.as_deref().unwrap_or("기록 없음");
        let status = project_status(project.status);
        let path = display_path(&project.path);
        let name = format!("{} · {path} · {date} · {status}", project.name);
        let target = project.path.clone();
        let missing = matches!(project.status, DesktopRecentStatus::Missing);
        named_control_frame(format!("recent-project-{index}"), name, 7 + index as isize)
            .w_full().flex_none().rounded(px(0.)).py_2().border_color(rgb(0xd5deea))
            .when_some(self.focus.handles.get(index), |row, focus| row.track_focus(focus))
            .aria_selected(active).bg(rgb(0xffffff))
            .when(active, |row| row.bg(rgb(0xe7f1ff)))
            .child(layout::columns(&project.name, &abbreviated_path(&project.path), &abbreviated_date(date), status, compact))
            .on_key_down(cx.listener(move |studio, event: &gpui::KeyDownEvent, window, cx|
            {
                if !event.keystroke.modifiers.modified() && !studio.choosing_project && !studio.recent.loading
                {
                    studio.recent.navigate(index, &event.keystroke.key, window, cx);
                }
            }))
            .on_click(cx.listener(move |studio, event: &ClickEvent, window, cx|
            {
                if studio.recent.loading || studio.choosing_project
                {
                    return;
                }
                studio.recent.selected = Some(target.clone());
                let open = match event
                {
                    ClickEvent::Keyboard(event) => event.button == KeyboardButton::Enter,
                    ClickEvent::Mouse(event) => event.up.click_count == 2,
                    _ => false,
                };
                if open && missing
                {
                    studio.choose_recent_relocation(&target, event, window, cx);
                }
                else if open
                {
                    studio.open_recent_project(&target, window, cx);
                }
                else
                {
                    studio.error = None;
                    cx.notify();
                }
            }))
    }
}
