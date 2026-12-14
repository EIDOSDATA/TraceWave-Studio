//! @brief 중앙에서 영속 이벤트를 검색하고 오른쪽 속성에서 작업의 현재 상태를 별도로 읽는다.

use super::*;

impl EventView
{
    /// @brief 검색과 복사, 진단 검토가 같은 선택을 사용한다.
    pub(in crate::workspace::job_view) fn render(
        &self, project: &Project, cx: &mut Context<Workspace>,
    ) -> (Div, Option<Div>)
    {
        if let Some(review) = &self.diagnostic
        {
            return review.render(project, self.source("job-diagnostics"), cx);
        }
        let detail = self.selected_event().and_then(|row| identity(&row["job_id"]))
            .map(|id| project.desktop_job_detail(id));
        let count = self.rows.len();
        let end = (self.offset + PAGE_SIZE).min(count);
        let status = if count == 0
        {
            "일치하는 작업 이벤트가 없습니다.".to_owned()
        }
        else
        {
            format!("{}~{end}번 · 총 {count}건", self.offset + 1)
        };
        let owner = self.owner;
        let pending = self.query.read(cx).committed_value() != Some(self.applied.as_str());
        let body = div().w_full().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c))
            .child(div().flex().flex_wrap().items_center().gap_2().child(section_title("로그와 진단"))
                .child(action(control("job-events-back", "작업 목록으로 돌아가기", 28), self.owner, cx,
                    |workspace, window, cx| workspace.open_jobs(window, cx))))
            .child(label("job-events-guide", "격자와 단계로 좁히거나 작업 번호를 입력하세요. 예시 · 2.5 mm 재후처리".to_owned()))
            .child(div().min_w_0().child(self.query.clone()).on_key_down(cx.listener(
                move |workspace, event: &KeyDownEvent, window, cx|
                {
                    if event.keystroke.key == "enter" && workspace.search_job_events(owner, window, cx)
                    {
                        cx.stop_propagation();
                    }
                })))
            .child(div().flex().flex_wrap().gap_2().items_center()
                .child(action(control("job-events-search", "저장된 이벤트 검색", 30), self.owner, cx, move |workspace, window, cx|
                {
                    workspace.search_job_events(owner, window, cx);
                }))
                .child(div().id("job-events-status").accessibility_id("job-events-status").role(Role::Status)
                    .aria_label(status.clone()).child(status))
                .when(!self.applied.is_empty(), |row| row.child(label("job-events-applied", format!("검색 조건 {}", self.applied)))))
            .when(pending, |panel| panel.child(div().id("job-events-unapplied").accessibility_id("job-events-unapplied")
                .role(Role::Status).px_2().py_1().bg(rgb(0xfff3d8)).text_color(rgb(0x763d09))
                .aria_label("검색어 변경 중입니다. Enter로 결과를 갱신하세요.")
                .child("검색어 변경 중입니다. Enter로 결과를 갱신하세요.")))
            .when(count > 0, |panel| panel.child(self.table(cx)))
            .when(self.offset > 0 || end < count, |panel| panel.child(div().flex().flex_wrap().gap_2()
                .when(self.offset > 0, |row| row.child(self.page_button(false, cx)))
                .when(end < count, |row| row.child(self.page_button(true, cx)))))
            .when_some(self.selected_event(), |panel, row| panel.child(self.actions(row, cx))
                .when_some(detail.as_ref().and_then(|result| result.as_ref().ok()), |panel, job|
                {
                    panel.when(reference::check(&self.verified, row).is_ok(), |panel|
                        panel.children(log::event_buttons(self.owner, row, job, &self.logs, cx)))
                }))
            .when(self.copied, |panel| panel.child(div().id("job-events-copied").accessibility_id("job-events-copied")
                .role(Role::Status).aria_label("선택 이벤트를 복사했습니다.").child("선택 이벤트를 복사했습니다.")))
            .child(label("job-events-privacy",
                "복사는 선택한 이벤트 한 건에만 적용됩니다. 진단 파일은 입력 원문과 로그를 제외하며 검토 후 직접 저장합니다.".to_owned()));
        (body, Some(self.context(project, detail)))
    }

    /// @brief 과거 실행은 현재 개정과 다를 수 있고 종료 확인이 없는 경우 추정하지 않는다.
    fn context(&self, project: &Project, detail: Option<tracewave_core::Result<Value>>) -> Div
    {
        let panel = div().min_w_0().flex().flex_col().gap_2().p_2()
            .child(section_title("작업 문맥").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .child(label("job-events-current", format!("현재 편집 개정 {}", project.head())));
        let Some(row) = self.selected_event() else
        {
            return panel.child(label("job-events-context-empty", "이벤트를 선택하면 입력 개정과 같은 작업의 현재 상태를 표시합니다.".to_owned()));
        };
        panel.children(self.source("job-events"))
            .child(label("job-events-selected", format!("작업 {} · 이벤트 {}", text(&row["job_id"]), row["seq"])))
            .child(label("job-events-run", format!("실행 {}", text(&row["run_id"]))))
            .child(label("job-events-revision", format!("실행 입력 개정 {}", text(&row["revision"]))))
            .child(label("job-events-relation", reference::relation(row, project.head(), project.saved_revision()).to_owned()))
            .child(label("job-events-selected-state", format!("선택 이벤트 상태 {}", state(&row["state"]))))
            .child(label("job-events-selected-utc", format!("이벤트 기록 시각 {}", text(&row["utc"]))))
            .when_some(detail, |panel, result| panel.child(context::event_authority(result)))
    }

    /// @brief 선택한 행을 식별자로 구분하고 실행 버튼에 현재 선택과 네 열의 내용을 함께 알린다.
    fn table(&self, cx: &mut Context<Workspace>) -> Div
    {
        let table = div().id("job-events-table").accessibility_id("job-events-table")
            .role(Role::Group).aria_label("저장된 작업 이벤트").min_w_0().w_full().flex().flex_col()
            .border_1().border_color(rgb(0xd5deea)).on_key_down(cx.listener(move_focus))
            .child(div().id("job-events-columns").accessibility_id("job-events-columns")
                .role(Role::Group).aria_label("UTC 시각, 범위, 단계, 설명").px_2().py_1().bg(rgb(0xe8eff7))
                .child(columns(["UTC 시각", "범위", "단계", "설명"])))
            .children(self.rows.iter().skip(self.offset).take(PAGE_SIZE).enumerate().map(|(index, row)|
            {
                let position = self.offset + index;
                let selected = self.selected == Some(position);
                let name = format!("{} · 작업 {} · 이벤트 {}", row_label(row), text(&row["job_id"]), row["seq"]);
                let button = named_control_frame(format!("job-events-row-{}-{}", text(&row["job_id"]), row["seq"]),
                    name.clone(), 32 + index as isize).w_full().min_w_0().rounded(px(0.)).border_color(rgb(0xffffff))
                    .bg(rgb(if index % 2 == 0 { 0xffffff } else { 0xf7f9fc }))
                    .when(selected, |button| button.aria_label(format!("{name} · 선택됨")).bg(rgb(0xe7f1ff)))
                    .focus(|button| button.border_color(rgb(0x1464ce)))
                    .child(columns([text(&row["utc"]), &reference::title(row), event_stage(row), &description(row)]));
                self.targets[index].track(action(button, self.owner, cx, move |workspace, window, cx|
                {
                    if let Some(events) = workspace.jobs.as_mut().and_then(|jobs| jobs.events.as_mut())
                    {
                        events.select(Some(position), &workspace.project);
                        let count = events.selected_event().and_then(|row| identity(&row["job_id"]))
                            .and_then(|id| workspace.project.desktop_job_detail(id).ok())
                            .and_then(|detail| detail["sealed_logs"].as_array().map(Vec::len)).unwrap_or(0);
                        events.logs = (0..count).map(|i| FocusTarget::new(44 + i as isize, window, cx)).collect();
                        events.targets[index].focus(window, cx);
                        workspace.error = None;
                        cx.notify();
                    }
                }))
            }));
        div().min_w_0().child(table)
    }

    /// @brief 복사와 진단 검토는 현재 선택과 일치하는 명령만 전달한다.
    fn actions(&self, row: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let Some(request) = clipboard::Request::read(self.owner, row) else
        {
            return div().child(label("job-events-invalid", "작업과 실행 번호를 확인하고 다시 검색하세요.".to_owned()));
        };
        let caption = request.caption(state(&row["state"]));
        div().flex().flex_wrap().items_center().gap_2()
            .child(label("job-events-target", caption).px_2().py_1().text_color(rgb(0x10468b)).bg(rgb(0xe7f1ff)))
            .child(self.copy.track(action(control("job-events-copy", "선택 이벤트 복사", 42), self.owner, cx,
                move |workspace, _, cx| workspace.copy_job_event(request, cx))))
            .when_some(identity(&row["job_id"]), |actions, id| actions.child(self.review.track(action(
                control("job-events-diagnostics", "진단 묶음 검토", 43), self.owner, cx,
                move |workspace, window, cx| workspace.open_job_diagnostics(id, window, cx)))))
    }

    /// @brief 페이지를 벗어난 선택과 복사 표시를 해제하고 검색 입력을 유지한다.
    fn page_button(&self, next: bool, cx: &mut Context<Workspace>) -> Div
    {
        let (button, focus) = if next
        {
            (control("job-events-next", "다음 이벤트", 41), &self.next)
        }
        else
        {
            (control("job-events-prev", "이전 이벤트", 40), &self.previous)
        };
        focus.track(action(button, self.owner, cx, move |workspace, window, cx|
        {
            if let Some(events) = workspace.jobs.as_mut().and_then(|jobs| jobs.events.as_mut())
            {
                let offset = if next
                {
                    events.offset.checked_add(PAGE_SIZE)
                }
                else
                {
                    events.offset.checked_sub(PAGE_SIZE)
                };
                if let Some(offset) = offset.filter(|offset| *offset < events.rows.len())
                {
                    events.offset = offset;
                    events.select(None, &workspace.project);
                    events.focus_query(window, cx);
                    workspace.scroll.set_offset(Default::default());
                    cx.notify();
                }
            }
        }))
    }
}

/// @brief 같은 열 비율을 공유하되 긴 기록 시각과 설명은 셀 내부에서 줄바꿈한다.
fn columns(values: [&str; 4]) -> Div
{
    div().min_w_0().w_full().grid().grid_cols(16).gap_1().items_center().text_sm()
        .children(values.into_iter().zip([4, 5, 2, 5]).map(|(text, span)|
        {
            div().col_span(span).min_w_0().child(text.to_owned())
        }))
}

/// @brief 방향키와 Home·End는 현재 페이지의 초점만 바꾸고 선택은 실행할 때까지 유지한다.
fn move_focus(workspace: &mut Workspace, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let modifiers = event.keystroke.modifiers;
    if modifiers.alt || modifiers.control || modifiers.platform || modifiers.shift
    {
        return;
    }
    let Some(events) = workspace.jobs.as_ref().and_then(|jobs| jobs.events.as_ref()) else
    {
        return;
    };
    let Some(index) = events.targets.iter().position(|target| target.handle().is_focused(window)) else
    {
        return;
    };
    let key = event.keystroke.key.as_str();
    if matches!(key, "up" | "down" | "home" | "end")
    {
        let count = events.rows.len().saturating_sub(events.offset).min(PAGE_SIZE);
        if let Some(next) = selection::destination(index, count, key)
        {
            events.targets[next].focus(window, cx);
        }
        cx.stop_propagation();
    }
}
