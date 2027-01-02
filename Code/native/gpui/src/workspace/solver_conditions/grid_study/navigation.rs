//! @brief 연구 탭과 저장된 연구 진행 사이에서 초안과 키보드 초점을 보존한다.

use super::{GridStudy, PlanStatus, StudyPage, Workspace, uuid};
use super::super::section_tab::SectionTab;
use crate::workspace::FocusTarget;
use gpui::{AccessibleAction, Context, Div, Role, Stateful, Window, div, prelude::*};

pub(super) struct StudyNavigation
{
    tabs: [(StudyPage, SectionTab); 3],
    progress: SectionTab,
    pub(super) heading: FocusTarget,
    pub(super) saved_action: FocusTarget,
}

impl StudyNavigation
{
    /// @brief 좁은 창에서 줄이 바뀌어도 탭, 본문, 저장 명령 순으로 이동한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            tabs: [
                (StudyPage::Setup, SectionTab::new("grid-study-tab-setup", "격자와 해석 조건", 36, window, cx)),
                (StudyPage::Recording, SectionTab::new("grid-study-tab-recording", "방사와 독립 손실", 37, window, cx)),
                (StudyPage::Criteria, SectionTab::new("grid-study-tab-criteria", "초기 판정 기준", 38, window, cx)),
            ],
            progress: SectionTab::new("grid-study-tab-progress", "진행 상황과 전력 수지", 39, window, cx),
            heading: FocusTarget::new(40, window, cx),
            saved_action: FocusTarget::new(62, window, cx),
        }
    }

    /// @brief 진행 탭에서는 저장 연구만 조회하며 편집 중인 값을 저장하거나 실행하지 않는다.
    pub(super) fn tabs(&self, active: StudyPage, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let tabs = div().id("grid-study-tabs").accessibility_id("grid-study-tabs")
            .role(Role::TabList).aria_label("프로젝트 연구 탭").flex().flex_wrap().gap_2()
            .children(self.tabs.iter().map(|(page, tab)|
            {
                let target = *page;
                tab.render(active == target, cx, move |view, window, cx|
                {
                    view.select_study_page(target, window, cx);
                })
            }));
        tabs.child(self.progress.render(false, cx, |view, window, cx|
        {
            if view.grid_study.as_ref().is_some_and(|study| !study.composing(cx))
            {
                view.open_study_progress(None, window, cx);
            }
        }))
    }
}

impl GridStudy
{
    /// @brief 직접 탭을 바꾸거나 오류가 있는 탭으로 복귀할 때만 보이지 않던 기록 열의 요청을 새로 만든다.
    pub(super) fn select_page(&mut self, page: StudyPage)
    {
        if page == StudyPage::Recording && self.page != page
        {
            self.recording.reopen();
        }
        self.page = page;
    }

    /// @brief 조합 중인 한글이 있는 탭은 다른 탭으로 넘기거나 Esc로 닫지 않는다.
    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.fields.iter().chain(&self.levels).any(|field| field.entered(cx).is_err())
            || self.recording.composing(cx) || self.criteria.composing(cx)
    }

    /// @brief 계획표가 펼쳐진 후에도 확인 단추에 초점이 남아 있을 때만 명령 행을 다시 드러낸다.
    pub(super) fn reveal_checked_action(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let check = self.actions[1].clone();
        if !check.is_focused(window)
        {
            return;
        }
        let anchor = self.actions_anchor.clone();
        let review = self.review_focus.clone();
        cx.on_next_frame(window, move |_, window, cx|
        {
            if check.is_focused(window)
            {
                review.request(&anchor, window, cx);
                window.on_next_frame(|window, _| window.refresh());
            }
        });
    }

    /// @brief 저장 직후와 진행 화면에서 복귀할 때 현재 보이는 항목에만 초점을 준다.
    pub(super) fn restore_focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        match &self.status
        {
            PlanStatus::Saved(receipt) if uuid(&receipt["study_id"]).is_some() =>
            {
                self.navigation.saved_action.focus(window, cx);
            }
            PlanStatus::Saved(_) =>
            {
                self.actions[0].focus(window, cx);
            }
            _ =>
            {
                match self.page
                {
                    StudyPage::Setup =>
                    {
                        self.fields[0].focus(window, cx);
                    }
                    StudyPage::Recording | StudyPage::Criteria =>
                    {
                        self.navigation.heading.focus(window, cx);
                    }
                }
            }
        }
    }
}

impl Workspace
{
    /// @brief 탭에 단순히 초점을 둘 때는 선택을 바꾸지 않는다.
    fn select_study_page(&mut self, page: StudyPage, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(study) = self.grid_study.as_mut() else
        {
            return;
        };
        if matches!(study.status, PlanStatus::Saved(_)) || study.composing(cx)
        {
            return;
        }
        study.select_page(page);
        self.scroll.set_offset(Default::default());
        study.restore_focus(window, cx);
        cx.notify();
    }
}

/// @brief 스크롤 밖의 버튼도 접근성 호출과 포인터 입력이 같은 명령을 실행한다.
pub(super) fn command(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    invoke: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Copy + 'static,
) -> Stateful<Div>
{
    let accessible = cx.listener(move |view, _: &(), window, cx| invoke(view, window, cx));
    button.on_click(cx.listener(move |view, _, window, cx| invoke(view, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| accessible(&(), window, cx))
}
