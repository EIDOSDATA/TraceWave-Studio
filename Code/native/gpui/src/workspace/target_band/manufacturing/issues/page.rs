//! @brief 검사 원문에서 고른 한계의 위반과 미평가를 중복 없이 한 페이지로 구성한다.

use super::{PAGE, Uuid, Value, rows, uuid};
use std::collections::BTreeSet;

/// @brief 원문 행을 복사하지 않고 현재 보이는 행만 참조한다.
pub(super) struct ProblemPage<'a>
{
    pub(super) count: usize,
    pub(super) start: usize,
    pub(super) rows: Vec<&'a Value>,
    pub(super) selected: &'a Value,
}

impl<'a> ProblemPage<'a>
{
    /// @brief 문제 목록의 위반을 먼저 보여 주고 검사 표에만 남은 행도 포함한다.
    pub(super) fn read(report: &'a Value, key: &str, offset: usize, selected: Option<&str>) -> Option<Self>
    {
        let mut seen = BTreeSet::new();
        let mut issues: Vec<_> = rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter(|row|
        {
            row["rule"] == key && matches!(row["status"].as_str(), Some("failed" | "not_evaluated"))
                && row["id"].as_str().is_some_and(|id| seen.insert(id))
        }).collect();
        issues.sort_by_key(|row| row["status"] != "failed");
        let count = issues.len();
        let start = offset.min(count.checked_sub(1)?) / PAGE * PAGE;
        let rows = issues.into_iter().skip(start).take(PAGE).collect::<Vec<_>>();
        let selected = rows.iter().find(|row| row["id"].as_str() == selected).copied().unwrap_or(rows[0]);
        Some(Self { count, start, rows, selected })
    }

    /// @brief 선택한 문제의 도체·개정·범위가 바뀌면 지연된 이동을 무시한다.
    pub(super) fn matches(&self, issue: &str, id: Uuid) -> bool
    {
        self.selected["id"] == issue && rows(&self.selected["object_ids"]).iter().any(|raw| uuid(raw) == Some(id))
    }
}

#[cfg(test)]
mod tests;
