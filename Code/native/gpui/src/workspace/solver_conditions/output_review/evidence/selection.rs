//! @brief 설계와 고정 검증의 조회 범위를 나누고 화면 순번 대신 실제 작업 ID로 이동한다.

use crate::core_display;
use tracewave_core::{DesktopRfSource, Project};
use uuid::Uuid;

/// @brief 검증용 조회에서만 개정을 가로질러 격자와 재후처리 단계를 탐색한다.
#[derive(Clone, Copy)]
pub(super) enum Source
{
    Saved,
    Earlier,
    Rf(Option<Uuid>),
}

/// @brief 검증 목록을 다시 읽어도 선택은 사용자에게 제시한 원래 작업에 고정한다.
pub(super) struct Page
{
    pub source: DesktopRfSource,
    pub position: usize,
    pub count: usize,
    pub previous: Option<Uuid>,
    pub next: Option<Uuid>,
}

/// @brief 개정은 조건 선택값이 아니라 코어가 확인한 실행 원문을 따른다.
pub(super) struct Selection
{
    pub job: Uuid,
    pub revision: Uuid,
    pub page: Option<Page>,
}

impl Source
{
    /// @brief 조회에 실패하면 이전 성공이나 다른 개정의 사례를 대신 표시하지 않는다.
    pub(super) fn read(self, project: &Project, saved: Uuid) -> Result<Selection, String>
    {
        let error = |cause| format!("작업 출처 조회 오류 · {} · 원본과 작업 기록을 확인하세요.", core_display::error(&cause));
        let (attempt, missing) = match self
        {
            Self::Saved => (project.desktop_design_attempt(saved), "저장 개정의 설계 해석 실행이 없습니다."),
            Self::Earlier => (project.desktop_past_design_attempt(saved), "다른 입력 개정의 완료 설계 해석이 없습니다."),
            Self::Rf(target) =>
            {
                let runs = project.desktop_rf_attempts().map_err(error)?;
                let page = Page::select(runs, target)?;
                return Ok(Selection { job: page.source.job, revision: page.source.revision, page: Some(page) });
            }
        };
        let attempt = attempt.map_err(error)?.ok_or(missing)?;
        let revision = attempt.revision.ok_or("작업의 입력 개정을 확인할 수 없습니다.")?;
        Ok(Selection { job: attempt.job, revision, page: None })
    }
}

impl Page
{
    /// @brief 경계에서 반대편으로 순환하지 않고 사라진 대상은 다시 조회하도록 안내한다.
    fn select(runs: Vec<DesktopRfSource>, target: Option<Uuid>) -> Result<Self, String>
    {
        let index = match target
        {
            None if runs.is_empty() => return Err("RF 검증 해석과 재후처리 실행이 없습니다.".to_owned()),
            None => 0,
            Some(job) => runs.iter().position(|item| item.job == job)
                .ok_or("선택한 검증 작업이 없습니다. RF 검증 기록을 다시 조회하세요.")?,
        };
        Ok(Self
        {
            source: runs[index].clone(),
            position: index + 1,
            count: runs.len(),
            previous: index.checked_sub(1).map(|previous| runs[previous].job),
            next: runs.get(index + 1).map(|next| next.job),
        })
    }
}

#[cfg(test)]
mod tests;
