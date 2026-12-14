//! @brief 설치 비교의 입력 개정과 원문을 실행별로 고정하고 원래 비교 상태를 유지한다.

use super::{ComparisonView, FocusTarget, InstallationComparison, Project, Section, Workspace, control, readings};
use crate::result_view::{array, status};
use gpui::{Context, FocusHandle, Window};
use serde_json::Value;
use tracewave_core::PinnedResultQuery;
use uuid::Uuid;

mod layout;
mod original;
mod samples;

#[derive(Clone, Copy, Default)]
struct Selection
{
    side: usize,
    direct: Option<usize>,
    target: usize,
    page: Option<usize>,
}

struct Record
{
    point: Value,
    channel: [usize; 2],
    frequency: f64,
    count: usize,
    targets: Value,
}

pub(super) struct History
{
    selection: Selection,
    record: Option<Result<Record, String>>,
    focus: [FocusTarget; 12],
}

impl History
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            selection: Selection::default(),
            record: None,
            focus: std::array::from_fn(|index| FocusTarget::new(49 + index as isize, window, cx)),
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.selection = Selection::default();
        self.record = None;
    }
}

impl ComparisonView
{
    /// @brief 방사 표의 정확한 주파수와 사용자가 직접 고른 회로망 표본의 위치를 구분한다.
    fn load_record(&self, project: &Project, request: Selection) -> Result<Record, String>
    {
        let state = &self.installation;
        let report = state.report.as_ref().and_then(|value| value.as_ref().ok())
            .ok_or_else(|| "먼저 두 해석을 다시 선택하세요.".to_owned())?;
        let side = request.side;
        let detail = &self.original[side];
        let source = &detail["source"];
        let pin = &detail["pin"];
        if report.inputs[side]["source"] != *source || report.inputs[side]["pin"] != *pin
        {
            return Err("설치 비교를 시작한 원본이 바뀌었습니다.".to_owned());
        }
        let channel = samples::channel(self.channel, &self.order, side);
        let count = detail["descriptor"]["sample_count"].as_u64().unwrap_or_default() as usize;
        let hz = report.common.get(state.index).and_then(|indices|
            report.observations[0]["rows"][indices[0]]["frequency_hz"].as_f64());
        let query = match (request.direct, hz)
        {
            (Some(offset), _) => PinnedResultQuery::Page { channel, offset, limit: 1 },
            (None, Some(frequency_hz)) => PinnedResultQuery::Marker { channel, frequency_hz },
            _ => return Err("회로망의 실제 표본을 선택하세요.".to_owned()),
        };
        let data = project.read_pinned_result(source, pin, query)
            .map_err(|error| crate::core_display::error(&error))?;
        let (point, frequency) = samples::verified(&data, request.direct, hz)?;
        let targets = project.installation_targets(report, side)
            .map_err(|error| crate::core_display::error(&error))?;
        Ok(Record { point, channel, frequency, count, targets })
    }

    /// @brief 실패한 실행과 기록 위치를 보존하되 이전에 성공한 표본과 목표는 지운다.
    fn read_history(&mut self, project: &Project, mut request: Selection, focus: usize) -> FocusHandle
    {
        self.pages.generation = Uuid::new_v4();
        let common = self.installation.report.as_ref().and_then(|report| report.as_ref().ok())
            .is_some_and(|report| !report.common.is_empty());
        if !common && request.direct.is_none()
        {
            request.direct = Some(0);
        }
        let result = self.load_record(project, request);
        let active = if result.is_err()
        {
            11
        }
        else
        {
            focus
        };
        self.installation.section = Section::History;
        let history = &mut self.installation.history;
        history.selection = request;
        history.record = Some(result);
        history.focus[active].handle()
    }

    /// @brief 공통 주파수 이동 시 직접 고른 표본 모드를 종료하고 원래 실행을 유지한다.
    pub(super) fn read_history_frequency(&mut self, project: &Project, focus: usize) -> FocusHandle
    {
        let mut request = self.installation.history.selection;
        request.direct = None;
        request.page = None;
        let fallback = self.read_history(project, request, request.side);
        if matches!(self.installation.history.record, Some(Err(_)))
        {
            return fallback;
        }
        self.installation.steps[focus].handle()
    }
}
