//! @brief 인계 검토의 파일 목록과 보고서에서 현재 보이는 명령만 실행한다.

use super::*;

/// @brief 동일 원본을 다시 검토해도 이전 화면의 지연 명령은 새 검토에 적용하지 않는다.
#[derive(Clone)]
pub(super) struct Location
{
    identity: Rc<()>,
    kind: Kind,
    files: usize,
    page: usize,
    open: bool,
    pub(super) source: bool,
}

impl Location
{
    /// @brief 파일·보고서 위치와 펼침 상태를 명령을 만든 시점에 고정한다.
    pub(super) fn new(form: &HandoffView, review: &Review) -> Self
    {
        Self
        {
            identity: review.identity.clone(),
            kind: form.kind,
            files: form.file_page,
            page: form.report_page,
            open: form.show_report,
            source: form.report_source,
        }
    }

    /// @brief 발행 이력, 다른 원본·권한, 다른 쪽의 명령은 초점도 바꾸지 않는다.
    pub(super) fn matches(&self, view: &OutputView) -> bool
    {
        let form = &view.handoff;
        view.require_draft(self.kind).is_ok() && form.show_report == self.open
            && form.file_page == self.files && form.report_page == self.page && form.report_source == self.source
            && form.review.as_ref().is_some_and(|review| Rc::ptr_eq(&self.identity, &review.identity))
    }

    /// @brief 키보드·포인터와 접근성 명령에 같은 확인을 적용하고 기존 오류는 그대로 유지한다.
    pub(super) fn bind(
        &self, button: Stateful<Div>, action: Action, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let location = self.clone();
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            if workspace.visible_output().is_none_or(|view| !location.matches(view))
            {
                return;
            }
            if let Some(focus) = workspace.edit_output(|view, _| action.apply(&mut view.handoff)).flatten()
            {
                focus.focus(window, cx);
            }
            cx.notify();
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

/// @brief 제목의 보기 전환과 표·원문 간의 직접 이동을 구분한다.
#[derive(Clone, Copy)]
pub(super) enum Action
{
    Files(usize),
    Report(usize),
    Toggle,
    Mode,
    Line(usize),
}

impl Action
{
    /// @brief 불변인 검토의 유효한 범위에서만 이동하고 목적지에 맞는 초점을 반환한다.
    pub(super) fn apply(self, form: &mut HandoffView) -> Option<FocusHandle>
    {
        let candidate = &form.review.as_ref()?.candidate;
        let report = candidate["report_markdown"].as_str();
        let visible = form.kind == Kind::Handoff && form.show_report && report.is_some();
        match self
        {
            Self::Files(start) if start < rows(&candidate["files"]).len() =>
            {
                form.file_page = start;
                Some(form.focus.files.handle())
            }
            Self::Report(start) if visible && start < report?.lines().count() =>
            {
                form.report_page = start;
                Some(form.focus.report.handle())
            }
            Self::Toggle if form.kind == Kind::Handoff && report.is_some() =>
            {
                form.show_report = !form.show_report;
                form.show_report.then(|| form.focus.report.handle())
            }
            Self::Mode if visible =>
            {
                form.report_source = !form.report_source;
                Some(form.focus.report.handle())
            }
            Self::Line(number) if visible && preview::evidence_lines(report?, form.report_page).contains(&number) =>
            {
                form.report_line = Some(number);
                form.report_source = !form.report_source;
                Some(navigation::target(form).handle())
            }
            _ => None,
        }
    }
}
