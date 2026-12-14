//! @brief 표시 중인 로그 페이지와 봉인 출처를 공통 작업대의 본문 및 속성 영역에 나눈다.

use super::*;

impl LogView
{
    /// @brief 원문 대조가 실패하면 마지막 화면을 검증된 로그로 계속 보여 주지 않는다.
    pub(in crate::workspace::job_view) fn render(
        &self, project: &Project, view: &JobView, cx: &mut Context<Workspace>,
    ) -> (Div, Option<Div>)
    {
        let events = view.events.as_ref();
        let focus = &view.log_focus;
        let valid = !matches!(self.checked.as_ref(), Some(Err(_)));
        let back = if events.is_some()
        {
            "선택 이벤트로 돌아가기"
        }
        else
        {
            "선택 작업으로 돌아가기"
        };
        let body = div().w_full().min_w_0().flex().flex_col().gap_2().text_sm()
            .child(section_title("로그와 진단"))
            .child(div().flex().flex_wrap().gap_2()
                .child(action(control("job-log-back", back, 28).track_focus(focus),
                    self.owner, cx, event::close))
                .when(valid && self.page > 0, |row| row.child(self.page_button(false, cx)))
                .when(valid && self.page + 1 < self.pages.len(), |row| row.child(self.page_button(true, cx)))
                .child(action(control("job-log-check", "봉인 로그 다시 대조", 31), self.owner, cx, check)))
            .child(label("job-log-path", format!("원문 {}", self.path)))
            .when_some(self.checked.as_ref(), |panel, result|
            {
                let (role, message) = match result
                {
                    Ok(()) => (Role::Status, "실행 경로·길이·SHA-256이 봉인 원문과 일치합니다.".to_owned()),
                    Err(error) => (Role::Alert, error.to_string()),
                };
                panel.child(div().id("job-log-check-status").accessibility_id("job-log-check-status")
                    .role(role).aria_label(message.clone()).child(message))
            })
            .when(valid, |panel| panel.child(self.body()));
        let inspector = div().min_w_0().flex().flex_col().gap_2().p_2()
            .child(section_title("봉인 로그의 출처").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .when(valid, |panel| panel.children(match events
            {
                Some(events) => events.source("job-log"),
                None => view.reference.as_ref().ok().and_then(Option::as_ref)
                    .map(|origin| reference::summary("job-log", origin)),
            }))
            .when_some(events.and_then(EventView::selected_event), |panel, row| panel.child(
                label("job-log-selected", format!("선택 이벤트 {} · {}", row["seq"], super::super::state(&row["state"])))))
            .child(label("job-log-job", format!("작업 {}", self.job)))
            .child(label("job-log-run", format!("해석 실행 {}", self.run)))
            .child(label("job-log-input-revision", format!("실행 입력 개정 {}", self.input)))
            .child(label("job-log-current-revision", format!("현재 편집 개정 {}", project.head())))
            .child(label("job-log-recorded-path", format!("등록 경로 {}", text(&self.reference["uri"]))))
            .when(valid, |panel| panel.child(label("job-log-proof", format!("열 때 봉인 확인 · {}바이트 · SHA-256 {}",
                self.reference["bytes"], text(&self.reference["sha256"])))))
            .child(label("job-log-policy", "길이와 SHA-256은 원문 바이트 기준입니다. 표시할 때만 줄바꿈을 통일합니다.".to_owned()));
        (body, Some(inspector))
    }

    /// @brief 화면용 쪽의 위치와 인코딩 대체를 원문 검증 결과와 분리해 알린다.
    fn body(&self) -> Div
    {
        let content = self.pages.get(self.page).map_or("", |range| &self.content[range.clone()]);
        let status = format!("{}쪽 · 총 {}쪽", self.page + 1, self.pages.len());
        div().min_w_0().flex().flex_col().gap_1()
            .when(!self.original_utf8, |panel| panel.child(label("job-log-encoding",
                "원문에 UTF-8로 표시할 수 없는 바이트가 있어 대체 문자를 사용했습니다.".to_owned())))
            .child(div().id("job-log-page").accessibility_id("job-log-page").role(Role::Status)
                .aria_label(status.clone()).child(status))
            .child(label("job-log-content", content.to_owned()).font_family("Consolas").min_w_0().p_3()
                .border_1().border_color(rgb(0xd5deea)).bg(rgb(0xf8fafc)))
    }

    /// @brief 검증된 한 번의 읽기에서만 페이지를 이동하고 처음의 복귀 버튼에 초점을 둔다.
    fn page_button(&self, next: bool, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let button = if next
        {
            control("job-log-next", "다음 로그 페이지", 30)
        }
        else
        {
            control("job-log-previous", "이전 로그 페이지", 29)
        };
        action(button, self.owner, cx, move |workspace, window, cx|
        {
            let Some(view) = workspace.jobs.as_mut() else
            {
                return;
            };
            if let Some(log) = view.log.as_mut()
            {
                let page = if next
                {
                    log.page.checked_add(1)
                }
                else
                {
                    log.page.checked_sub(1)
                };
                if let Some(page) = page.filter(|page| *page < log.pages.len())
                {
                    log.page = page;
                    log.owner = Uuid::new_v4();
                    view.log_focus.focus(window, cx);
                    workspace.scroll.set_offset(Default::default());
                    cx.notify();
                }
            }
        })
    }
}

/// @brief 재대조는 파일 생성이나 실행 없이 이미 열린 한 로그의 무결성만 확인한다.
fn check(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let Some(view) = workspace.jobs.as_mut() else
    {
        return;
    };
    let Some(job) = view.log.as_ref().map(|log| log.job) else
    {
        return;
    };
    let verified = verify(view, &workspace.project, job);
    if let Some(log) = view.log.as_mut()
    {
        log.checked = Some(verified.and_then(|()| log.recheck(&workspace.project)));
        log.owner = Uuid::new_v4();
        view.log_focus.focus(window, cx);
        workspace.scroll.set_offset(Default::default());
        cx.notify();
    }
}
