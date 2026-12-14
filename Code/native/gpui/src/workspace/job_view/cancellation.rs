//! @brief 작업표에 표시한 취소 단추를 당시 선택과 실행 단계에만 연결한다.

use super::{Uuid, Value, identity, selection};

#[cfg(test)]
mod tests;

/// @brief 작업을 다시 선택하거나 상태가 바뀌면 기존 단추는 더 이상 같은 요청을 가리키지 않는다.
pub(super) struct Request
{
    generation: Uuid,
    pub(super) job: Uuid,
    run: Uuid,
    state: String,
}

impl Request
{
    /// @brief 작업과 실행 식별자가 확정된 취소 가능 행에서만 요청을 만든다.
    pub(super) fn capture(generation: Uuid, row: &Value) -> Option<Self>
    {
        if !selection::can_cancel(row)
        {
            return None;
        }
        Some(Self
        {
            generation,
            job: identity(&row["id"])?,
            run: identity(&row["run_id"])?,
            state: row["state"].as_str()?.to_owned(),
        })
    }

    /// @brief 외부 자동화 이름은 유지하고 AccessKit 내부 노드만 선택과 실행 상태에 따라 바꾼다.
    pub(super) fn element_id(&self) -> String
    {
        format!("job-request-cancel-{}-{}-{}-{}", self.generation, self.job, self.run, self.state)
    }

    /// @brief 로그에서 돌아오거나 같은 행을 다시 선택하면 이전 요청으로 초점도 바꾸지 않는다.
    pub(super) fn owns(&self, generation: Uuid, selected: Option<Uuid>) -> bool
    {
        self.generation == generation && selected == Some(self.job)
    }

    /// @brief 현재 단계 역시 취소할 수 있더라도 이전 단계의 요청은 받지 않는다.
    pub(super) fn matches(&self, row: &Value, detail: &Value) -> bool
    {
        selection::can_cancel(row) && identity(&row["id"]) == Some(self.job)
            && identity(&row["run_id"]) == Some(self.run) && row["state"] == self.state
            && selection::matches_detail(row, detail)
    }
}
