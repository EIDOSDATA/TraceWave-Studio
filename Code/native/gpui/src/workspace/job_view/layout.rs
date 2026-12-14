//! @brief 작업표와 선택한 작업을 중앙에 놓고 입력 개정과 조회 근거는 오른쪽에서 보여 준다.

use super::*;
use gpui::KeyDownEvent;
use selection::Page;

impl JobView
{
    /// @brief 한 번 읽은 작업 순서를 사용해 현재 페이지와 선택한 작업의 상태를 결정한다.
    pub(super) fn render_jobs(&self, project: &Project, cx: &mut Context<Workspace>) -> (Div, Div)
    {
        let jobs = project.desktop_job_list();
        let page = Page::read(&jobs, self.filter, self.offset, self.selected);
        let mut body = div().w_full().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c))
            .child(section_title("작업과 취소"))
            .child(self.filters(cx));
        if let Some(job) = page.selected && let Some(id) = self.cancel_notice.filter(|id| Some(*id) == self.selected)
        {
            let notice = format!("{} · 작업 {id}", state(&job["state"]));
            body = body.child(div().id("job-cancel-notice").accessibility_id("job-cancel-notice")
                .role(Role::Status).aria_label(notice.clone()).bg(rgb(0xfff6e8)).p_2().child(notice));
        }
        if page.count == 0
        {
            body = body.child(label("job-list-empty", "이 범위에 접수된 작업이 없습니다.".to_owned()));
        }
        else
        {
            let range = format!("{}~{}번 · 총 {}건", page.offset + 1, page.offset + page.rows.len(), page.count);
            body = body.child(div().flex().flex_wrap().gap_2().items_center()
                .child(label("job-list-range", range))
                .when_some(page.adjacent(false), |line, offset| line.child(self.page_button(false, offset, cx)))
                .when_some(page.adjacent(true), |line, offset| line.child(self.page_button(true, offset, cx))))
                .child(self.table(&page, cx));
        }
        let Some(row) = page.selected else
        {
            let hint = div().p_3().flex().flex_col().gap_2()
                .child(section_title("작업 문맥").text_sm())
                .child(label("job-context-empty", "작업을 선택하면 원래 입력과 현재 편집 개정을 비교합니다.".to_owned()));
            return (body, hint);
        };
        if page.selected_row.is_none()
        {
            body = body.child(label("job-detail-outside-filter",
                "선택한 작업의 상태가 바뀌었습니다. 목록으로 돌아가면 전체에서 같은 작업을 찾습니다.".to_owned()));
        }
        let (detail, inspector) = self.render_detail(project, row, cx);
        (body.child(detail), inspector)
    }

    /// @brief 각 필터와 로그 버튼은 키보드 및 접근성 명령으로 같은 경로를 실행한다.
    fn filters(&self, cx: &mut Context<Workspace>) -> Div
    {
        let tabs = div().id("job-filters").accessibility_id("job-filters").role(Role::TabList)
            .aria_label("작업 상태 필터").flex().flex_wrap().gap_1()
            .children(Filter::CHOICES.into_iter().enumerate().map(|(index, (filter, id, title))|
            {
                let selected = filter == self.filter;
                let button = control(id, title, 28 + index as isize).role(Role::Tab).aria_selected(selected)
                    .rounded(px(0.)).border_b_2().border_color(rgb(0xffffff)).bg(rgb(0xffffff))
                    .when(selected, |button| button.border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
                    .focus(|button| button.bg(rgb(0xe7f1ff)).border_color(rgb(0x1157b3)));
                self.filters[index].track(command(button, None, cx, move |workspace, window, cx|
                {
                    if let Some(view) = workspace.jobs.as_mut()
                    {
                        if view.filter != filter
                        {
                            view.filter = filter;
                            view.offset = 0;
                            view.select(None);
                        }
                        workspace.error = None;
                        view.filters[index].focus(window, cx);
                        cx.notify();
                    }
                }))
            }));
        let logs = command(control("jobs-open-events", "로그와 진단", 31), None, cx,
            |workspace, window, cx| workspace.open_job_events(window, cx));
        div().flex().flex_wrap().items_center().gap_2()
            .border_b_1().border_color(rgb(0xd5deea))
            .child(tabs).child(self.events_focus.track(logs))
    }

    /// @brief 같은 순서와 폭의 다섯 열을 표시하고 접근성 이름에는 전체 입력 개정을 담는다.
    fn table(&self, page: &Page<'_>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let symbols = !crate::preferences::current(cx).hide_status_symbols;
        div().id("job-list").accessibility_id("job-list").role(Role::Group).aria_label("접수된 작업")
            .w_full().min_w_0().flex().flex_col().border_1().border_color(rgb(0xd5deea))
            .on_key_down(cx.listener(move_job_focus))
            .child(div().id("job-list-columns").accessibility_id("job-list-columns").role(Role::Group)
                .aria_label("작업, 입력 개정, 현재 단계, 상태, 동작").px_2().py_1().bg(rgb(0xe8eff7))
                .child(columns(["작업", "입력 개정", "현재 단계", "상태", "동작"])))
            .children(page.rows.iter().enumerate().filter_map(|(index, row)|
            {
                let id = identity(&row["id"])?;
                let title = reference::title(row);
                let revision = text(&row["revision"]);
                let short = revision.split('-').next().unwrap_or(revision);
                let phase = state(&row["phase"]);
                let status = state(&row["state"]);
                let visible = if symbols
                {
                    format!("{} {status}", job_state_symbol(row["state"].as_str()))
                }
                else
                {
                    status.to_owned()
                };
                let action = row_action(row);
                let selected = page.selected_row == Some(index);
                let name = format!("{title} · 입력 개정 {revision} · 현재 단계 {phase} · 상태 {status} · {action} · 접수 {}",
                    text(&row["accepted_utc"]));
                let button = named_control_frame(format!("job-row-{id}"), name.clone(), 32 + index as isize)
                    .w_full().min_w_0().rounded(px(0.)).border_color(rgb(0xffffff))
                    .bg(rgb(if index % 2 == 0 { 0xffffff } else { 0xf7f9fc }))
                    .when(selected, |button| button.aria_label(format!("{name} · 선택됨")).bg(rgb(0xe7f1ff)))
                    .focus(|button| button.border_color(rgb(0x1464ce)))
                    .child(columns([&title, short, phase, &visible, action]));
                Some(self.rows[index].track(command(button, None, cx, move |workspace, window, cx|
                {
                    workspace.select_job(id, window, cx);
                })))
            }))
    }

    /// @brief 페이지 경계를 다시 확인하고 새 페이지가 나타나면 첫 행으로 이동한다.
    fn page_button(&self, next: bool, offset: usize, cx: &mut Context<Workspace>) -> Div
    {
        let (id, title, order) = if next
        {
            ("jobs-next", "다음 작업", 45)
        }
        else
        {
            ("jobs-previous", "이전 작업", 44)
        };
        let button = command(control(id, title, order), None, cx, move |workspace, window, cx|
        {
            if let Some(view) = workspace.jobs.as_mut()
            {
                let jobs = workspace.project.desktop_job_list();
                let page = Page::read(&jobs, view.filter, view.offset, view.selected);
                if page.adjacent(next) == Some(offset)
                {
                    view.offset = offset;
                    view.select(None);
                    workspace.error = None;
                    view.rows[0].focus(window, cx);
                    cx.notify();
                }
            }
        });
        self.pages[next as usize].track(button)
    }
}

/// @brief 입력 개정은 짧게 표시하며 열 사이 줄바꿈이 선택 동작을 가리지 않게 한다.
fn columns(cells: [&str; 5]) -> Div
{
    div().w_full().min_w_0().grid().grid_cols(15).gap_1().items_center().text_sm()
        .children(cells.into_iter().zip([5, 3, 2, 2, 3]).map(|(text, span)|
        {
            div().col_span(span).min_w_0().child(text.to_owned())
        }))
}

/// @brief 방향키와 Home·End는 같은 페이지 안에서 탐색하고 Enter나 Space로만 상세를 연다.
fn move_job_focus(workspace: &mut Workspace, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let modifiers = event.keystroke.modifiers;
    if modifiers.alt || modifiers.control || modifiers.platform || modifiers.shift
    {
        return;
    }
    let Some(view) = workspace.jobs.as_ref() else
    {
        return;
    };
    let Some(index) = view.rows.iter().position(|target| target.handle().is_focused(window)) else
    {
        return;
    };
    let key = event.keystroke.key.as_str();
    if !matches!(key, "up" | "down" | "home" | "end")
    {
        return;
    }
    let jobs = workspace.project.desktop_job_list();
    let page = Page::read(&jobs, view.filter, view.offset, view.selected);
    if let Some(next) = selection::destination(index, page.rows.len(), key)
    {
        view.rows[next].focus(window, cx);
    }
    cx.stop_propagation();
}
