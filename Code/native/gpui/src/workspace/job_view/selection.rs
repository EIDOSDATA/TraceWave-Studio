//! @brief 표시 순서가 바뀌어도 원래 작업을 찾고 현재 상태에 허용되는 동작만 고른다.

use super::{Filter, PAGE_SIZE, Uuid, Value, identity};

/// @brief 진행 목록에서 사라진 완료 작업은 상세에 유지하고 다른 행을 대신 선택하지 않는다.
pub(super) struct Page<'a>
{
    pub(super) rows: Vec<&'a Value>,
    pub(super) offset: usize,
    pub(super) count: usize,
    pub(super) selected: Option<&'a Value>,
    pub(super) selected_row: Option<usize>,
}

impl<'a> Page<'a>
{
    /// @brief 코어의 진행 우선 순서를 유지하고 실제 선택 식별자가 있는 페이지를 찾는다.
    pub(super) fn read(jobs: &'a [Value], filter: Filter, offset: usize, id: Option<Uuid>) -> Self
    {
        let selected = id.and_then(|id| jobs.iter().find(|row| identity(&row["id"]) == Some(id)));
        let filtered = jobs.iter().filter(|row| filter.includes(row)).collect::<Vec<_>>();
        let count = filtered.len();
        let position = id.and_then(|id| filtered.iter().position(|row| identity(&row["id"]) == Some(id)));
        let offset = position.unwrap_or(offset).min(count.saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE;
        let rows = filtered.into_iter().skip(offset).take(PAGE_SIZE).collect();
        Self { rows, offset, count, selected, selected_row: position.map(|index| index - offset) }
    }

    /// @brief 이동 시점의 실제 개수로 이전·다음 페이지의 시작 행을 검사한다.
    pub(super) fn adjacent(&self, next: bool) -> Option<usize>
    {
        let offset = if next
        {
            self.offset.checked_add(PAGE_SIZE)?
        }
        else
        {
            self.offset.checked_sub(PAGE_SIZE)?
        };
        (offset < self.count).then_some(offset)
    }
}

/// @brief 키보드로 행만 탐색할 때는 상세 선택을 바꾸거나 작업을 실행하지 않는다.
pub(super) fn destination(index: usize, count: usize, key: &str) -> Option<usize>
{
    if index >= count
    {
        return None;
    }
    match key
    {
        "up" => index.checked_sub(1),
        "down" if index + 1 < count => Some(index + 1),
        "home" => Some(0),
        "end" => count.checked_sub(1),
        _ => None,
    }
}

/// @brief 취소 가능 표식이 있어도 이미 취소 요청 중이거나 종료한 작업은 다시 접수하지 않는다.
pub(super) fn can_cancel(row: &Value) -> bool
{
    row["active"] == true && row["can_cancel"] == true
        && matches!(row["state"].as_str(), Some("queued" | "preparing" | "running" | "postprocessing"))
}

/// @brief 선택 시점 뒤에 바뀐 작업은 현재 상태와 실행 식별자를 다시 확인한 뒤에만 조작한다.
pub(super) fn matches_detail(row: &Value, detail: &Value) -> bool
{
    let Some(latest) = detail["events"].as_array().and_then(|events| events.last()) else
    {
        return false;
    };
    identity(&row["id"]).is_some() && row["id"] == detail["job_id"]
        && identity(&row["run_id"]).is_some() && latest["run_id"] == row["run_id"]
        && row["state"].is_string() && row["state"] == detail["state"] && latest["state"] == detail["state"]
}

/// @brief 강제 중단과 취소 요청, 최종 취소를 구분해 표시한다.
pub(super) fn cancel_state(row: &Value) -> &'static str
{
    match row["state"].as_str()
    {
        Some("cancel_requested") => "취소 요청 접수 · 종료 확인 대기",
        Some("cancelled") => "취소 처리 완료",
        Some("interrupted") => "중단 기록 · 취소 불가",
        Some("completed" | "failed") => "종료 상태 · 취소 불가",
        _ if can_cancel(row) => "취소 요청 가능",
        _ => "현재 단계에서 취소 불가",
    }
}

/// @brief 작업 입력은 인계 당시 개정이고 현재 편집과 마지막 저장은 별도 기준이다.
pub(super) fn revision_relation(row: &Value, head: Uuid, saved: Uuid) -> &'static str
{
    match identity(&row["revision"])
    {
        Some(input) if input == head => "현재 편집과 같은 입력",
        Some(input) if input == saved => "마지막 저장과 같은 입력 · 현재 편집 변경",
        Some(_) => "과거 개정의 입력",
        None => "작업 입력 개정 미기록",
    }
}

/// @brief 이전 실행을 열 때 사용한 작업 또는 실행의 원래 식별자다.
#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub(super) enum Source
{
    Solver(Uuid),
    Cad(Uuid),
    Output(Uuid),
}

/// @brief 완료 상태와 실행의 대응을 확인하고 종류가 모호한 경우에는 원본을 열지 않는다.
pub(super) fn source(row: &Value) -> Option<Source>
{
    let job = identity(&row["id"])?;
    if row["state"] != "completed" || row["active"] != false
    {
        return None;
    }
    match (identity(&row["solver_run"]), row["cad_ready"] == true, row["output_ready"] == true)
    {
        (Some(run), false, false) if identity(&row["run_id"]) == Some(run) => Some(Source::Solver(run)),
        (None, true, false) => Some(Source::Cad(job)),
        (None, false, true) => Some(Source::Output(job)),
        _ => None,
    }
}
