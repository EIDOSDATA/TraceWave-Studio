//! @brief 목표 평가 조회가 실패하면 판정과 출처를 함께 숨기고 요청했던 위치에서 다시 읽는다.

use super::{TargetAssessmentView, Workspace, command, control};
use crate::result_view::Tab;
use gpui::{Context, Div, FocusHandle, Role, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 복구 후 초점을 줄 작업과 사용자가 요청한 원문 문자 또는 표본의 시작 위치다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Request
{
    Summary,
    Samples { offset: usize, forward: bool },
    Original { offset: usize },
}

/// @brief 원문과 표를 함께 열어 둔 경우 두 위치를 보존하되 검증이 풀린 내용은 남기지 않는다.
#[derive(Clone)]
pub(super) struct Pending
{
    id: Uuid,
    pub(super) retry_id: Uuid,
    criterion: usize,
    request: Request,
    companion: Option<Request>,
}

impl Pending
{
    /// @brief 상대편이 미리보기이거나 닫혀 있으면 새로 펼치지 않는다.
    pub(super) fn new(id: Uuid, criterion: usize, request: Request, page: &Value, original: Option<&Value>) -> Self
    {
        let offset = |value: &Value| usize::try_from(value["offset"].as_u64()?).ok();
        let companion = match request
        {
            Request::Summary => None,
            Request::Samples { .. } => original.and_then(offset).map(|offset| Request::Original { offset }),
            Request::Original { .. } => offset(page).map(|offset| Request::Samples { offset, forward: true }),
        };
        Self { id, criterion, request, companion, retry_id: Uuid::new_v4() }
    }

    /// @brief 원문과 표본 위치를 보존하되 이번 조회 실패에만 응답하는 단추를 만든다.
    pub(super) fn repeated(&self) -> Self
    {
        Self { retry_id: Uuid::new_v4(), ..self.clone() }
    }

    /// @brief 요약은 항상 먼저 검사하고 마지막으로 요청한 쪽에서 초점을 받는다.
    pub(super) fn pages(&self) -> impl Iterator<Item = Request>
    {
        self.companion.into_iter().chain((self.request != Request::Summary).then_some(self.request))
    }

    /// @brief 사용자에게는 1부터 세는 표본 번호와 문자 위치를 구별해 안내한다.
    pub(super) fn description(&self) -> String
    {
        match self.request
        {
            Request::Summary => "저장된 평가를".to_owned(),
            Request::Samples { offset, .. } => format!("{}번 지표의 {}번 표본부터", self.criterion + 1, offset + 1),
            Request::Original { offset } => format!("목표 원문의 {}번째 글자부터", offset + 1),
        }
    }
}

impl TargetAssessmentView
{
    /// @brief 봉인 조회 오류만 처리하며 새 평가 입력과 검토 오류는 별도 경로에 둔다.
    pub(super) fn reject(&mut self, id: Uuid, request: Request, message: String)
    {
        let pending = Pending::new(id, self.criterion, request, &self.page, self.original.as_ref());
        self.summary = Value::Null;
        self.page = Value::Null;
        self.original = None;
        self.notice = None;
        self.error = Some(message);
        self.pending = Some(Rc::new(pending));
    }

    /// @brief 재시도 중 다른 조회가 실패해도 처음 요청한 위치를 잃지 않는다.
    fn restore(&mut self, project: &Project, source: &Value, pending: &Pending) -> FocusHandle
    {
        self.open(project, source, pending.id);
        self.criterion = pending.criterion;
        let mut focus = self.focus_after_read();
        for request in pending.pages()
        {
            if self.error.is_some()
            {
                break;
            }
            focus = match request
            {
                Request::Samples { offset, forward } => self.load_page(project, source, offset, forward),
                Request::Original { offset } => self.read_original(project, source, offset)
                    .unwrap_or_else(|| self.focus_after_read()),
                Request::Summary => self.entry.handle(),
            };
        }
        if self.error.is_some()
        {
            self.pending = Some(Rc::new(pending.repeated()));
            return self.failure.handle();
        }
        focus
    }

    /// @brief 선택이 바뀌었거나 이미 끝난 복구 요청은 늦게 도착해도 실행하지 않는다.
    pub(super) fn recovery(&self, pending: &Rc<Pending>, error: &str, cx: &mut Context<Workspace>) -> Div
    {
        let text = format!("평가 원본을 확인할 수 없어 판정을 숨겼습니다. 원본을 복원하면 {} 다시 읽습니다. {error}",
            pending.description());
        let retry_id = pending.retry_id;
        let pending = pending.clone();
        let retry = command(control("target-assessment-retry", "같은 위치 다시 읽기", 35), cx, move |view, project|
        {
            let assessment = &mut view.target_assessment;
            if view.tab != Tab::Targets || assessment.draft.is_some() || assessment.selected != Some(pending.id)
                || !assessment.pending.as_ref().is_some_and(|active| Rc::ptr_eq(active, &pending))
            {
                return None;
            }
            Some(assessment.restore(project, &view.detail, &pending))
        });
        let panel = div().flex().flex_col().gap_2().items_start()
            .child(div().id("target-assessment-error").accessibility_id("target-assessment-error")
                .role(Role::Alert).aria_label(text.clone()).bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                .p_2().child(text))
            .child(div().id(format!("target-assessment-retry-{retry_id}"))
                .child(retry.track_focus(&self.failure.handle())));
        self.failure.track_trailing_preview(panel)
    }
}
