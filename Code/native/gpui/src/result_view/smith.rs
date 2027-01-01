//! @brief 봉인한 대각 S 채널에서 격자와 포트를 바꿔도 같은 기록의 구동점을 조회한다.

mod chart;
mod layout;
mod marker;
#[cfg(test)]
mod tests;

use gpui::{Bounds, Context, FocusHandle, Pixels, ScrollHandle, Window};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::{PinnedResultQuery, Project};

use super::array;
use super::sample_cursor::{PAGE_SIZE, SampleCursor, page_position};
use crate::workspace::{FocusTarget, Workspace};

/// @brief 현재 원본의 포트와 격자, 페이지 내 마커 및 각 조작의 독립 초점을 보관한다.
pub(super) struct SmithView
{
    page: Value,
    port: usize,
    admittance: bool,
    marker: usize,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    viewport: ScrollHandle,
    retry: uuid::Uuid,
    chart_focus: FocusTarget,
    port_focus: FocusTarget,
    grid_focus: FocusTarget,
    previous_page: FocusTarget,
    next_page: FocusTarget,
    previous_sample: FocusTarget,
    next_sample: FocusTarget,
    marker_focus: FocusTarget,
    error: Option<(usize, String)>,
}

impl SmithView
{
    /// @brief 공통 작업면에서 실제로 초점을 받은 차트와 조작만 보이게 한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: Value::Null,
            port: 0,
            admittance: false,
            marker: 0,
            bounds: Rc::default(),
            viewport: scroll.clone(),
            retry: uuid::Uuid::new_v4(),
            chart_focus: FocusTarget::new(75, window, cx),
            port_focus: FocusTarget::new(76, window, cx),
            grid_focus: FocusTarget::new(77, window, cx),
            previous_page: FocusTarget::new(78, window, cx),
            next_page: FocusTarget::new(79, window, cx),
            previous_sample: FocusTarget::new(80, window, cx),
            next_sample: FocusTarget::new(81, window, cx),
            marker_focus: FocusTarget::new(82, window, cx),
            error: None,
        }
    }

    /// @brief 결과 선택 직후 실제로 차트가 나타날 때만 작업면 초점을 전달한다.
    pub(super) fn chart_handle(&self) -> Option<FocusHandle>
    {
        array(&self.page["points"]).get(self.marker).map(|_| self.chart_focus.handle())
    }

    /// @brief 다른 결과를 선택하면 이전 포트와 표본을 해제한다.
    pub(super) fn reset(&mut self)
    {
        self.page = Value::Null;
        self.port = 0;
        self.marker = 0;
        self.bounds.set(None);
        self.error = None;
    }

    /// @brief 같은 원본의 탭으로 돌아올 때 선택한 표본을 유지한다.
    pub(super) fn open(&mut self, project: &Project, detail: &Value)
    {
        if detail["available_views"]["smith"] == true && self.page.is_null()
        {
            let index = self.error.as_ref().map_or(0, |(index, _)| *index);
            self.read(project, detail, index);
        }
    }

    /// @brief 선택 순번의 페이지를 읽고 봉인 자료와 대각 채널이 일치할 때에만 표를 교체한다.
    fn read(&mut self, project: &Project, detail: &Value, index: usize)
    {
        let chart = if self.admittance
        {
            "admittance"
        }
        else
        {
            "impedance"
        };
        let (offset, marker) = page_position(index);
        let query = PinnedResultQuery::Smith { port: self.port, chart, offset, limit: PAGE_SIZE };
        self.bounds.set(None);
        let failure = match project.read_pinned_result(&detail["source"], &detail["pin"], query)
        {
            Ok(response) if corresponds(&response, detail, self.port, chart, index) =>
            {
                self.marker = marker;
                self.page = response;
                if self.error.take().is_some()
                {
                    self.chart_focus.reveal_after_layout(&self.viewport);
                }
                return;
            }
            Ok(_) => "선택한 원본과 포트 또는 표본이 다릅니다. 결과를 다시 선택하십시오.".to_owned(),
            Err(error) => error.to_string(),
        };
        self.page = Value::Null;
        self.retry = uuid::Uuid::new_v4();
        self.error = Some((index, failure));
        self.chart_focus.reveal_after_layout(&self.viewport);
    }

    /// @brief 선택된 대각 표본의 전체 순번과 페이지 위치를 함께 확인한다.
    fn cursor(&self) -> Option<SampleCursor>
    {
        SampleCursor::new(&self.page, &self.page["points"][self.marker], self.marker)
    }

    /// @brief 기록 단추는 자료 전체의 양 끝에서만 순환하고 항상 봉인한 표본을 다시 읽는다.
    fn step(&mut self, project: &Project, detail: &Value, forward: bool)
    {
        if let Some(cursor) = self.cursor()
        {
            self.read(project, detail, cursor.adjacent(forward));
        }
    }

    /// @brief 방향키와 현재 페이지의 양 끝으로 이동하고 나머지 키는 상위 화면에 전달한다.
    fn move_marker(&mut self, project: &Project, detail: &Value, key: &str) -> bool
    {
        let Some(index) = self.cursor().and_then(|cursor| cursor.key(key)) else
        {
            return false;
        };
        self.read(project, detail, index);
        true
    }
}

/// @brief 다른 표본이나 재시도 뒤의 새 오류에 앞선 요청을 적용하지 않는다.
fn current_retry(previous: uuid::Uuid, active: uuid::Uuid, expected: usize, error: Option<&(usize, String)>) -> bool
{
    previous == active && error.is_some_and(|(index, _)| *index == expected)
}

/// @brief 표시할 표본이 같은 출처의 요청한 포트와 정규화 격자에 속하는지 확인한다.
fn corresponds(page: &Value, detail: &Value, port: usize, chart: &str, index: usize) -> bool
{
    let (offset, marker) = page_position(index);
    !detail["pin"].is_null() && !detail["source"].is_null()
        && page["pin"] == detail["pin"] && page["source"] == detail["source"]
        && page["channel"]["row"] == port && page["channel"]["column"] == port
        && page["chart"] == chart && page["offset"] == offset
        && page["points"][marker]["index"] == index && page["total"].as_u64().is_some_and(|total| total > index as u64)
}

/// @brief 공개 복소 표본의 두 성분이 모두 기록된 경우에만 사용한다.
fn pair(value: &Value) -> Option<[f64; 2]>
{
    Some([value[0].as_f64()?, value[1].as_f64()?])
}
