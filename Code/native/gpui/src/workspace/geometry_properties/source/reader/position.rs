//! @brief 대조가 끝난 문서가 같은 원문인지 확인하고 Gerber 줄 위치를 관리한다.

use super::{Document, PathBuf, Value, rows, text};

const PAGE: usize = 12;

/// @brief 첫 줄은 0부터 세며 끝은 포함하지 않는다.
#[derive(Clone, Copy)]
pub(super) struct Lines
{
    pub(super) first: usize,
    pub(super) end: usize,
    pub(super) total: usize,
}

impl Lines
{
    /// @brief 표시용 줄 번호는 기록한 인용과 마찬가지로 1부터 센다.
    pub(super) fn label(self) -> String
    {
        format!("원문 {}~{}줄 · 총 {}줄", self.first + 1, self.end, self.total)
    }

    /// @brief 인용에서 출발한 경우에도 이전 구간이 첫 줄보다 앞서지 않게 한다.
    pub(super) fn previous(self) -> usize
    {
        self.first.saturating_sub(PAGE)
    }
}

impl Document
{
    /// @brief 같은 보존 기록과 원문 파일을 다시 대조했을 때만 기존 위치를 복구한다.
    pub(super) fn checked(previous: Option<&Self>, path: PathBuf, role: &'static str, review: Value) -> Self
    {
        let mut next = Self { path, role, review, first: 0, saved: None };
        if let Some(old) = previous
            && old.path == next.path && old.role == role
            && ["record_hash", "sha256"].iter().all(|key|
            {
                old.review[*key].as_str().is_some_and(|hash| !hash.is_empty() && next.review[*key] == hash)
            })
        {
            next.seek(old.first);
        }
        next
    }

    /// @brief PDF나 범위를 벗어난 이동 요청은 기존 위치를 바꾸지 않는다.
    pub(super) fn seek(&mut self, first: usize) -> bool
    {
        if self.review["gerber"].as_str().is_some_and(|source| source.lines().nth(first).is_some())
        {
            self.first = first;
            return true;
        }
        false
    }

    /// @brief 제목과 본문은 같은 구간을 사용하고 빈 원문에는 이동 명령을 만들지 않는다.
    pub(super) fn lines(&self) -> Option<Lines>
    {
        let total = self.review["gerber"].as_str()?.lines().count();
        if self.first >= total
        {
            return None;
        }
        Some(Lines { first: self.first, end: self.first.saturating_add(PAGE).min(total), total })
    }

    /// @brief 대조 중인 역할과 파일을 함께 읽고 같은 번호의 다른 인용과 구분한다.
    pub(super) fn title(&self) -> String
    {
        let role = super::documents::ROLES.iter().find(|entry| entry.0 == self.role)
            .map_or("원문 PDF", |entry| entry.2);
        format!("{role} · {}", text(&self.review["file_name"]))
    }

    /// @brief 코어가 바이트와 대조한 현재 역할의 인용만 조회한다.
    pub(super) fn citations<'a>(&self, evidence: &'a Value) -> &'a [Value]
    {
        rows(&evidence["members"]).iter().find(|entry| entry["role"] == self.role)
            .map_or(&[], |member| rows(&member["spans"]))
    }
}
