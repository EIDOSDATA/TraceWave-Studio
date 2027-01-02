//! @brief 전층 제조 파일의 생성 전 검토와 과거 게시·재검수 기록을 서로 다른 근거로 표시한다.

use super::*;

mod history;
mod plan;
mod table;
#[cfg(test)]
mod tests;

/// @brief 축약 표시는 확인한 UUID에만 사용하며 전체 식별자는 교환 기준에서 제공한다.
fn short_id(value: &Value) -> Option<String>
{
    uuid(value).map(|id| format!("{:08x}",id.as_fields().0))
}

pub(super) struct Review
{
    pub(super) heading: FocusTarget,
    toggle: FocusTarget,
    specs: FocusTarget,
    open_for: Option<String>,
}

impl Review
{
    /// @brief 보존 출력에서 돌아와도 현재 검토의 제목과 파일 명세를 찾을 수 있게 한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            heading: FocusTarget::new(201,window,cx),
            toggle: FocusTarget::new(202,window,cx),
            specs: FocusTarget::new(203,window,cx),
            open_for: None,
        }
    }

    /// @brief 봉인본이나 형식이 바뀌면 이전 명세의 펼침 상태를 가져오지 않는다.
    pub(super) fn reset(&mut self)
    {
        self.open_for = None;
    }
}

/// @brief 검토한 묶음의 제목에 반환 초점을 두고 내용이 막힌 경우에도 이유를 제공한다.
pub(super) fn panel(view: &OutputView, cx: &mut Context<Workspace>) -> Div
{
    let job = &view.preview["desktop_cam"]["job"];
    let files = rows(&job["FilesAttributes"]);
    let blocked = files.is_empty() || view.preview["can_build"] != true;
    let title = if blocked { "제조 파일 묶음 · 생성 전 검토 보류".to_owned() }
        else { plan::heading("제조 파일 묶음") };
    let heading = div().id("pcb-job-heading").accessibility_id("pcb-job-heading")
        .role(Role::Group).aria_label(format!("{title} · 파일과 역할, 생성 및 검수 상태"))
        .border_1().border_color(rgb(0xd5deea)).p_2().bg(rgb(0xf4f7fb))
        .focus(|style| style.border_color(rgb(0x1464ce)))
        .child(title);
    let mut body = div().w_full().min_w_0().flex().flex_col().gap_2()
        .child(view.pcb.job.heading.track_section(heading));
    if blocked
    {
        return body.child(label("pcb-job-review-blocked",
            "이 원본의 제조 파일 목록을 확정하지 못했습니다. 검토 문제를 먼저 확인하십시오.".to_owned()));
    }
    body = body.child(label("pcb-job-planned",
        format!("생성 전 · 제조 파일 {}개와 검증·원본 자료 3개 예정", files.len() + 1)));
    if let Some(dimensions) = plan::dimensions(job)
    {
        body = body.child(label("pcb-job-board-size",dimensions));
    }
    let links = navigation::reviewed(&view.preview);
    let active = uuid(&view.preview["pcb_preview"]["view_layer_id"]);
    let selected = links.iter().find(|pair| Some(pair.layer) == active).map(|pair| pair.file_index);
    let source = selected.and_then(|_| navigation::Source::capture(view));
    if source.is_some()
    {
        body = body.child(label("pcb-file-help",
            "위아래 방향키로 층 선택 · 파일 이름 클릭 또는 Enter로 그림 보기".to_owned()));
    }
    let mut links = links.iter().peekable();
    let table = table::render_rows("pcb-job-plan", "생성 전의 제조 파일과 등록 자료", plan::entries(files),
        selected.map(|index| (index, &view.pcb.file_row)), |index, cell, description|
        {
            let Some((source, pair)) = source.as_ref().zip(links.next_if(|pair| pair.file_index == index)) else
            {
                return div().min_w_0().child(cell);
            };
            let current = selected == Some(index);
            let state = if current { "현재 표시 층 · " } else { "" };
            let button = cell.role(Role::Button).cursor_pointer()
                .aria_label(format!("{description} · {state}Gerber 그림 보기"))
                .border_l_2().pl_1().text_color(rgb(0x105598))
                .border_color(rgb(if current { 0x1464ce } else { 0xd5deea }))
                .hover(|style| style.bg(rgb(0xdbeafb)))
                .focus(|style| crate::preferences::CommandFocus::new(None).apply(style));
            view.file_action(button, pair, source, cx)
        });
    let files_table = div().id(format!("pcb-job-files-{}", view.visit.id())).min_w_0().w_full().child(table);
    body.child(files_table).child(plan::limits(files))
        .child(view.job_specs(job, cx))
}

impl OutputView
{
    /// @brief 검토 해시가 같은 경우에만 실제 적층 원문을 펼치고 닫을 때 명세 단추로 돌아간다.
    fn job_specs(&self, job: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let token = self.preview["review_hash"].as_str().map(str::to_owned);
        let state = &self.pcb.job;
        let open = token.is_some() && state.open_for == token;
        let title = if open { "파일 명세 닫기" } else { "파일 명세 보기" };
        let visit = self.visit.id();
        let button = crate::workspace::named_control(format!("pcb-job-toggle-specs-{visit}"), title, 202)
            .accessibility_id("pcb-job-toggle-specs").aria_expanded(open);
        let action = if open { AccessibleAction::Collapse } else { AccessibleAction::Expand };
        let toggle = command_with_action(button, Some(action), cx, move |view, _, _|
        {
            if view.mode != Mode::Pcb || view.pcb.tab != Tab::Job || !view.detail.is_null()
                || view.visit.id() != visit || (view.pcb.job.open_for == token) != open
                || token.is_none() || view.preview["review_hash"].as_str() != token.as_deref()
            {
                return Ok(None);
            }
            let state = &mut view.pcb.job;
            if state.open_for == token
            {
                state.reset();
                Ok(Some(state.toggle.handle()))
            }
            else
            {
                state.open_for = token.clone();
                Ok(Some(state.specs.handle()))
            }
        });
        div().min_w_0().flex().flex_col().gap_1()
            .child(div().flex().child(state.toggle.track(toggle)))
            .when(open, |body| body.child(plan::specifications(job,state,self.snapshot.as_ref())))
    }

    /// @brief 전층 제조 탭에서 연 CAM 기록에만 해당 작업의 식별 정보와 등록 파일을 표시한다.
    fn job_record(&self) -> Option<&Value>
    {
        (self.mode == Mode::Pcb && self.pcb.tab == Tab::Job && self.detail["profile"] == "rfad.exchange.cam/0.1")
            .then_some(&self.detail)
    }

    /// @brief 개정이 같은 두 게시 작업도 해시를 확인하는 위치에서 구분한다.
    pub(in crate::output_view) fn job_record_origin(&self) -> Option<String>
    {
        history::origin(self.job_record()?)
    }

    /// @brief 과거 기록을 선택했을 때 현재 화면의 적층이나 미리보기 해시를 넣지 않는다.
    pub(in crate::output_view) fn job_artifacts(&self) -> Option<Div>
    {
        self.job_record().map(history::contents)
    }
}
