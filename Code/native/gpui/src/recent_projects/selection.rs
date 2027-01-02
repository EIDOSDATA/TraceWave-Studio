//! @brief 최근 목록의 저장 순서는 유지하고 필터링해서 보이는 행으로만 선택과 초점을 옮긴다.

use super::*;
use gpui::{ScrollHandle, Stateful};
use crate::list_navigation::next_index;

/// @brief 코어가 허용하는 최대 12개에 배정한 초점은 검색 결과 순서와 무관하게 행 번호로 찾는다.
const MAX_RECENT: usize = 12;

/// @brief 같은 번호의 행이나 같은 상세 단추가 다른 경로의 요청을 받지 않도록 구분한다.
#[derive(Default)]
pub(super) struct Listing
{
    pub(super) query: String,
    pub(super) visible: Vec<usize>,
    pub(super) selected: Option<usize>,
    pub(super) rows_id: usize,
    pub(super) action_id: usize,
}

impl Listing
{
    /// @brief 조합 중에는 직전 검색을 유지하고, 확정한 원문이 바뀌면 같은 행의 이전 요청도 만료한다.
    pub(super) fn commit_query(&mut self, query: Option<&str>)
    {
        if let Some(query) = query && self.query != query
        {
            query.clone_into(&mut self.query);
            self.expire_rows();
        }
    }

    fn expire_rows(&mut self)
    {
        self.rows_id += 1;
        self.action_id += 1;
    }

    /// @brief 검색 결과가 달라졌을 때만 현재 선택을 드러낼 표시 순번을 돌려준다.
    pub(super) fn update(&mut self, visible: Vec<usize>, preferred: Option<usize>) -> Option<usize>
    {
        let selected = preferred.filter(|index| visible.contains(index)).or_else(|| visible.first().copied());
        let mut reveal = None;
        if self.visible != visible
        {
            reveal = selected.and_then(|index| visible.iter().position(|row| *row == index));
            self.visible = visible;
            self.expire_rows();
        }
        else if self.selected != selected
        {
            self.action_id += 1;
        }
        self.selected = selected;
        reveal
    }
}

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

/// @brief 공백과 경로 구분자는 검색에서만 맞춘다. 이름의 끝과 경로의 시작은 이어 붙이지 않는다.
pub(super) fn matches(name: &str, path: &str, query: &str) -> bool
{
    if query.trim().is_empty()
    {
        return true;
    }
    let compact = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
    let name = compact(name);
    let path = compact(path).replace('\\', "/");
    query.split_whitespace().all(|word|
    {
        let term = word.to_lowercase();
        name.contains(&term) || path.contains(&term.replace('\\', "/"))
    })
}

impl RecentProjects
{
    /// @brief 새로 읽거나 다른 화면으로 나갈 때 경로 선택은 남기고 이전 요청을 만료시킨다.
    pub(crate) fn hide_listing(&mut self)
    {
        self.focus.previous = None;
        let _ = self.view.update(Vec::new(), None);
    }

    /// @brief 검색으로 기존 선택이 가려지면 첫 표시 행에만 상세 명령을 연결한다.
    pub(crate) fn sync_focus(&mut self, window: &Window)
    {
        if self.loading
        {
            return;
        }
        let visible = self.visible();
        let focused = self.focus.handles.iter().position(|handle| handle.is_focused(window));
        let mut focused_position = None;
        if self.focus.previous != focused
        {
            self.focus.previous = focused;
            if let Some(index) = focused
                && let Some(position) = visible.iter().position(|row| *row == index)
            {
                self.selected = Some(self.projects[index].path.clone());
                focused_position = Some(position);
            }
        }
        let selected = self.projects.iter().position(|item| self.selected.as_ref() == Some(&item.path));
        if let Some(position) = self.view.update(visible, selected).or(focused_position)
        {
            self.focus.scroll.scroll_to_item(position);
        }
    }

    /// @brief 필터로 제외된 행은 건너뛰고 실제 프로젝트 번호로 초점과 상세를 연결한다.
    fn navigate(&self, index: usize, key: &str, window: &mut Window, cx: &mut Context<Studio>)
    {
        let visible = &self.view.visible;
        if let Some(position) = visible.iter().position(|row| *row == index)
            && let Some(next) = next_index(position, visible.len(), key)
            && let Some(handle) = self.focus.handles.get(visible[next])
        {
            cx.stop_propagation();
            handle.focus(window, cx);
        }
    }

    /// @brief 조합이 끝나기 전에는 부분 음절로 항목을 제거하지 않는다.
    fn visible(&self) -> Vec<usize>
    {
        self.projects.iter().enumerate().filter_map(|(index, project)|
        {
            matches(&project.name, &display_path(&project.path), &self.view.query).then_some(index)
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
        let rows_id = self.view.rows_id;
        let missing = matches!(project.status, DesktopRecentStatus::Missing);
        named_control_frame(format!("recent-project-{index}"), name, 7 + index as isize)
            .w_full().flex_none().rounded(px(0.)).py_2().border_color(rgb(0xd5deea))
            .when_some(self.focus.handles.get(index), |row, focus| row.track_focus(focus))
            .aria_selected(active).bg(rgb(0xffffff))
            .when(active, |row| row.bg(rgb(layout::SELECTED_FILL)))
            .child(layout::columns(&project.name, &abbreviated_path(&project.path), &abbreviated_date(date), status, compact, active))
            .on_key_down(cx.listener(move |studio, event: &gpui::KeyDownEvent, window, cx|
            {
                if studio.recent.view.rows_id == rows_id && !studio.choosing_project && !studio.recent.loading
                    && !event.keystroke.modifiers.modified()
                {
                    studio.recent.navigate(index, &event.keystroke.key, window, cx);
                }
            }))
            .on_click(cx.listener(move |studio, event: &ClickEvent, window, cx|
            {
                if studio.recent.loading || studio.choosing_project || studio.recent.view.rows_id != rows_id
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
