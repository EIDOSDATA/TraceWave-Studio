//! @brief 보존한 해석을 직접 열 때 실제 실행 ID가 있는 목록 쪽을 함께 표시한다.

use super::super::{PAGE_SIZE, Project, ResultView, Scope, Value, array};
use gpui::FocusHandle;

/// @brief 완료 해석 목록만 코어의 계산 순번과 같은 오름차순이다.
fn page_offset(scope: Scope, detail: &Value) -> Option<usize>
{
    if scope != Scope::Solver || detail["source"]["kind"] != "solver"
    {
        return None;
    }
    let ordinal = usize::try_from(detail["calculated_ordinal"].as_u64()?).ok()?;
    Some(ordinal.checked_sub(1)? / PAGE_SIZE * PAGE_SIZE)
}

impl ResultView
{
    /// @brief 처음 직접 연 작업이 둘째 쪽 이후라면 첫 목록의 해시로 해당 쪽만 읽고 실행 ID를 재확인한다.
    pub(in crate::result_view) fn reveal_job(&mut self, project: &Project)
    {
        let Some(offset) = page_offset(self.scope, &self.detail) else
        {
            return;
        };
        if self.page["offset"].as_u64() != Some(offset as u64)
        {
            self.read_list(project, offset, self.page["catalog_hash"].clone());
        }
        if self.error.is_none() && !array(&self.page["items"]).iter().any(|item| item["source"] == self.detail["source"])
        {
            self.error = Some("선택한 실행과 완료 목록이 다릅니다. 결과 목록을 다시 확인하세요.".to_owned());
        }
    }

    /// @brief 작업에서 열면 상단 메뉴를 다시 거치지 않고 선택한 결과의 표본을 바로 탐색한다.
    pub(crate) fn opened_job_focus(&self) -> FocusHandle
    {
        self.chart_handle().unwrap_or_else(|| self.source_focus())
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 현재 개정은 역순이며 스윕의 후보 순번은 해석 목록의 순번과 다르다.
    #[test]
    fn direct_result_page_requires_ascending_solver_order()
    {
        for (ordinal, offset) in [(1, 0), (5, 0), (6, 5), (11, 10)]
        {
            let detail = json!({"source":{"kind":"solver"},"calculated_ordinal":ordinal});
            assert_eq!(page_offset(Scope::Solver, &detail), Some(offset));
            assert_eq!(page_offset(Scope::Current, &detail), None);
        }
        assert_eq!(page_offset(Scope::Solver, &json!({"source":{"kind":"sweep"},"calculated_ordinal":6})), None);
        assert_eq!(page_offset(Scope::Solver, &json!({"source":{"kind":"solver"},"calculated_ordinal":0})), None);
    }
}
