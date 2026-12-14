//! @brief 고정한 두 완료 해석의 입력과 관측을 원래 비교 쪽과 별개로 탐색한다.

use super::{ComparisonView, Workspace};
use crate::workspace::{FocusTarget, control};
use gpui::{Context, Div, FocusHandle, Window};
use tracewave_core::{InstallationComparison, Project};
use uuid::Uuid;

mod conditions;
mod cuts;
mod fields;
mod history;
mod layout;
mod readings;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section
{
    Inputs,
    Coordinates,
    Observations,
    Cuts,
    Fields,
    History,
}

pub(super) struct Installation
{
    report: Option<Result<Box<InstallationComparison>, String>>,
    section: Section,
    index: usize,
    open: FocusTarget,
    back: FocusTarget,
    retry: FocusTarget,
    cuts: cuts::Cuts,
    fields: fields::Fields,
    history: history::History,
    tabs: [FocusTarget; 5],
    steps: [FocusTarget; 2],
}

impl Installation
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            report: None,
            section: Section::Inputs,
            index: 0,
            open: FocusTarget::new(101, window, cx),
            back: FocusTarget::new(41, window, cx),
            retry: FocusTarget::new(43, window, cx),
            cuts: cuts::Cuts::new(window, cx),
            fields: fields::Fields::new(window, cx),
            history: history::History::new(window, cx),
            tabs: [42, 43, 44, 45, 46].map(|index| FocusTarget::new(index, window, cx)),
            steps: [47, 48].map(|index| FocusTarget::new(index, window, cx)),
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.report = None;
        self.section = Section::Inputs;
        self.index = 0;
        self.cuts.reset();
        self.fields.reset();
        self.history.reset();
    }

    pub(super) fn entry(&self) -> Option<FocusHandle>
    {
        self.report.as_ref().map(|_| self.back.handle())
    }

    /// @brief 이동한 방향의 단추가 끝에서 사라지면 반대쪽 단추로 초점을 보낸다.
    fn destination(&self, next: bool) -> Option<usize>
    {
        let report = self.report.as_ref()?.as_ref().ok()?;
        if self.section == Section::Fields
        {
            return self.fields.destination(next);
        }
        if !matches!(self.section, Section::Observations | Section::Cuts | Section::History)
        {
            return None;
        }
        if next
        {
            return (self.index + 1 < report.common.len()).then_some(self.index + 1);
        }
        self.index.checked_sub(1)
    }
}

impl ComparisonView
{
    /// @brief 비교 탭에 고정한 두 실행만 허용한다. 왼쪽의 예비 선택은 조회에 사용하지 않는다.
    pub(super) fn installation_button(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        if self.has_record() || !self.original.iter().all(|detail| detail["source"]["kind"] == "solver")
        {
            return None;
        }
        let button = control("installation-open", "설치 비교", 101);
        Some(self.installation.open.track_section(self.page_command(button, cx, |view, project|
        {
            Some(view.comparison.read_installation(project))
        })))
    }

    /// @brief 다시 조회할 때는 두 실행을 모두 검증한다. 한쪽만 읽힌 결과는 표시하지 않는다.
    fn read_installation(&mut self, project: &Project) -> FocusHandle
    {
        self.pages.generation = Uuid::new_v4();
        self.installation.reset();
        let result = project.compare_installation(&self.original).map(Box::new)
            .map_err(|error| crate::core_display::error(&error));
        let focus = if result.is_ok()
        {
            self.installation.back.handle()
        }
        else
        {
            self.installation.retry.handle()
        };
        self.installation.report = Some(result);
        focus
    }
}
