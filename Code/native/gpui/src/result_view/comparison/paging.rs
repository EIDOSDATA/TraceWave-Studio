//! @brief 조건과 복소 차이의 조회 단위를 분리하고 같은 비교의 마지막 성공 자료만 유지한다.

use super::ComparisonView;
use gpui::FocusHandle;
use serde_json::{Value, json};
use tracewave_core::{ComparisonPoint, ComparisonQuery, ComplexComparison, Project};
use uuid::Uuid;

/// @brief 첫 조회와 페이지 이동을 구별해 실패한 이동의 방향과 시작 번호를 함께 복원한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Request
{
    pub(super) offset: usize,
    pub(super) direction: Option<usize>,
}

impl Request
{
    pub(super) const FIRST: Self = Self { offset: 0, direction: None };
}

pub(super) struct Pages
{
    pub(super) generation: Uuid,
    pub(super) conditions: bool,
    pub(super) page: Value,
    pub(super) marker: usize,
    pub(super) trace: Vec<ComparisonPoint>,
    pub(super) failure: Option<(Request, String)>,
}

/// @brief 원본 조건은 최대 32행, 그래프와 맞물린 복소 표본은 종전처럼 8개씩 읽는다.
pub(super) fn limit(conditions: bool) -> usize
{
    if conditions
    {
        return 32;
    }
    8
}

impl Pages
{
    /// @brief 고정 원본이나 포트가 바뀌면 이전에 발급한 명령과 복구 지점을 모두 버린다.
    pub(super) fn new() -> Self
    {
        Self
        {
            generation: Uuid::new_v4(),
            conditions: false,
            page: Value::Null,
            marker: 0,
            trace: Vec::new(),
            failure: None,
        }
    }

    /// @brief 잔여 행 수와 무관하게 같은 조회 단위를 써서 바로 앞 쪽으로 돌아간다.
    pub(super) fn destinations(&self) -> [Option<usize>; 2]
    {
        let previous = self.page["offset"].as_u64().filter(|offset| *offset > 0)
            .map(|offset| (offset as usize).saturating_sub(limit(self.conditions)));
        let next = self.page["next_offset"].as_u64().map(|start| start as usize);
        [previous, next]
    }

    /// @brief 한 쪽 이동과 목적지가 겹치지 않는 경우에만 첫 쪽과 끝 쪽 명령을 더한다.
    pub(super) fn requests(&self) -> [Option<Request>; 4]
    {
        let [previous, next] = self.destinations();
        let size = limit(self.conditions);
        let first = previous.filter(|offset| *offset > 0).map(|_| 0);
        let last = self.page["total"].as_u64()
            .and_then(|total| usize::try_from(total).ok())
            .and_then(|total| total.checked_sub(1))
            .map(|index| index / size * size)
            .filter(|end| next.is_some_and(|offset| offset < *end));
        let backward = |offset| Request { offset, direction: Some(0) };
        let forward = |offset| Request { offset, direction: Some(1) };
        [previous.map(backward), next.map(forward), first.map(backward), last.map(forward)]
    }

    /// @brief 실패한 요청과 화면에 남은 성공 범위는 서로 덮어쓰지 않는다.
    pub(super) fn finish(&mut self, conditions: bool, request: Request, result: Result<(Value, Vec<ComparisonPoint>), String>)
    {
        self.generation = Uuid::new_v4();
        match result
        {
            Ok((page, trace)) =>
            {
                self.marker = 0;
                self.page = page;
                self.trace = trace;
                self.failure = None;
            }
            Err(message) =>
            {
                if self.conditions != conditions
                {
                    self.page = Value::Null;
                    self.marker = 0;
                    self.trace.clear();
                }
                self.failure = Some((request, message));
            }
        }
        self.conditions = conditions;
    }
}

impl ComparisonView
{
    /// @brief 비교 화면에서 내린 쓰기 명령은 현재 조회가 유효할 때만 받는다.
    pub(in crate::result_view) fn permits_action(&self, generation: Uuid) -> bool
    {
        self.pages.generation == generation && self.pages.failure.is_none()
    }

    /// @brief 실패 시 재시도를 먼저 제시하고 성공한 뒤에만 페이지 경계 초점을 옮긴다.
    pub(super) fn read(&mut self, project: &Project, conditions: bool, request: Request) -> FocusHandle
    {
        self.curves.inspecting = false;
        self.curves.reset_notice();
        self.adoption_error = None;
        let result = self.query(project, conditions, request.offset).map_err(|error| error.to_string());
        self.pages.finish(conditions, request, result);
        if self.pages.failure.is_none() && let Some(direction) = request.direction
            && let Some(slot) = super::controls::page_target(&self.pages.page, direction)
        {
            return self.page_focus[slot].handle();
        }
        self.output_handle()
    }

    /// @brief 일반 결과와 측정 기록에 같은 쪽 크기를 적용하되 기존 공개 요청 형식을 유지한다.
    fn query(&self, project: &Project, conditions: bool, offset: usize) -> tracewave_core::Result<(Value, Vec<ComparisonPoint>)>
    {
        let limit = limit(conditions);
        if self.has_record()
        {
            let mut input = self.measurement_specification();
            if conditions
            {
                project.compare_measurement_workbench("measurement.conditions",
                    &json!({"left":input["left"], "right":input["right"], "offset":offset, "limit":limit}))
            }
            else
            {
                input["offset"] = json!(offset);
                input["limit"] = json!(limit);
                project.compare_measurement_workbench("measurement.compare", &input)
            }
        }
        else
        {
            let [a, b] = self.original.each_ref().map(|detail| json!({"source":detail["source"],"pin":detail["pin"]}));
            if conditions
            {
                project.compare_results(&a, &b, ComparisonQuery::Conditions { offset, limit })
                    .map(|page| (page, Vec::new()))
            }
            else
            {
                project.compare_result_plot(&a, &b, ComplexComparison
                {
                    channel: self.channel, right_port_order: self.order.clone(), offset, limit,
                })
            }
        }
    }
}
