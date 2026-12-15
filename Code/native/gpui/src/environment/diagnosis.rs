//! @brief 경로 적용 여부와 후보 검사, 저장 전 재검사의 실제 시각과 양쪽 작업자 응답을 보존한다.

use std::collections::VecDeque;
use tracewave_core::{DesktopRuntimeCheck, DesktopRuntimePaths};

mod export;
mod navigation;
mod outcome;
mod panel;
#[cfg(test)]
mod tests;

pub(super) use navigation::Controls;
pub(super) use outcome::Outcome;
const RECENT: usize = 8;

#[derive(Clone, Copy)]
pub(super) enum Scope
{
    Active,
    Candidate,
    Save,
}

impl Scope
{
    /// @brief 작업자 응답의 성공·실패와 별개인 검사 범위다.
    pub(super) fn caption(self) -> &'static str
    {
        match self
        {
            Self::Active => "적용 경로 검사",
            Self::Candidate => "후보 경로 검사",
            Self::Save => "저장 전 재검사",
        }
    }

    /// @brief 기존 진단 JSON 계약의 범위 값을 사용한다.
    fn code(self) -> &'static str
    {
        match self
        {
            Self::Active => "active",
            Self::Candidate => "candidate",
            Self::Save => "candidate_save_check",
        }
    }
}

#[derive(Clone)]
pub(super) struct Record
{
    pub(super) paths: DesktopRuntimePaths,
    pub(super) check: DesktopRuntimeCheck,
    outcome: Outcome,
}

impl Record
{
    /// @brief 실제로 응답에 실패한 첫 작업자를 우선한다.
    fn preferred_worker(&self) -> usize
    {
        usize::from(self.check.cad.is_ok() && self.check.openems.is_err())
    }

    /// @brief 선택한 시점의 저장 상태만 설명한다. 이후 바뀐 현재 적용값으로 과거 기록을 덮어쓰지 않는다.
    fn effect(&self) -> &'static str
    {
        match self.outcome
        {
            Outcome::Active => "검사 당시 적용 경로 · 설정 변경 없음",
            Outcome::Candidate => "저장하지 않은 후보 검사 · 설정 변경 없음",
            Outcome::Saved => "재검사 후 경로 설정 저장 완료",
            Outcome::Rejected(_) => "재검사 후 경로 설정 미저장",
        }
    }

    /// @brief 검사 시각과 응답 상태를 구별해 같은 경로를 다시 검사한 시도도 따로 둔다.
    fn title(&self, selected: bool) -> String
    {
        let status = if self.check.cad.is_ok() && self.check.openems.is_ok()
        {
            "응답 확인"
        }
        else
        {
            "확인 필요"
        };
        let marker = if selected
        {
            "선택 · "
        }
        else
        {
            ""
        };
        format!("{marker}{} · {status}{} · {}", self.outcome.scope().caption(), self.outcome.marker(),
            self.check.checked_at)
    }

    /// @brief 같은 경로를 여러 번 검사해도 저장할 한 건의 시각과 검사 범위를 읽을 수 있도록 한다.
    fn save_label(&self) -> String
    {
        format!("선택한 기록 저장 · {} · {} · CAD와 openEMS 응답", self.outcome.scope().caption(), self.check.checked_at)
    }
}

#[derive(Default)]
pub(super) struct View
{
    records: VecDeque<Record>,
    selected: usize,
    worker: usize,
    pub(super) saving: bool,
    notice: Option<export::ExportNotice>,
}

impl View
{
    /// @brief 경로 검사의 직전 응답은 이력에서 선택한 기록과 분리한다.
    pub(super) fn latest(&self) -> Option<&Record>
    {
        self.records.front()
    }

    /// @brief 저장 명령에는 목록의 첫 기록 대신 지금 보고 있는 한 건만 전달한다.
    fn current(&self) -> Option<&Record>
    {
        self.records.get(self.selected)
    }

    /// @brief 저장 중 선택이 바뀌거나 유효 범위를 벗어나지 않게 한다.
    fn select(&mut self, index: usize) -> bool
    {
        if self.saving
        {
            return false;
        }
        let Some(record) = self.records.get(index) else
        {
            return false;
        };
        self.worker = record.preferred_worker();
        self.selected = index;
        self.notice = None;
        true
    }

    /// @brief 기록은 이 창에서 가장 최근의 여덟 건만 유지한다.
    pub(super) fn add(&mut self, paths: DesktopRuntimePaths, check: DesktopRuntimeCheck, outcome: Outcome)
    {
        self.records.push_front(Record { paths, check, outcome });
        self.records.truncate(RECENT);
        self.select(0);
    }
}
