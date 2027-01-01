//! @brief 채널과 원본을 고정하고 요청한 순번의 표본만 차트와 속성에 함께 표시한다.

use super::{NetworkView, PAGE_SIZE, PinnedResultQuery, Project, Value, Workspace, alert};
use crate::result_view::sample_cursor::{SampleCursor, page_position};
use crate::result_view::workbench::command;
use crate::workspace::control;
use gpui::{Context, Div, FocusHandle, div, prelude::*};

/// @brief 고정 출처, 채널, 페이지와 실제 표본 번호가 모두 일치해야 한다.
pub(super) fn corresponds(response: &Value, detail: &Value, channel: [usize; 2], index: usize) -> bool
{
    let page = &response["page"];
    let (_, marker) = page_position(index);
    let sample = &page["samples"][marker];
    !detail["source"].is_null() && !detail["pin"].is_null()
        && response["source"] == detail["source"] && response["pin"] == detail["pin"]
        && page["channel"]["row"] == channel[0] && page["channel"]["column"] == channel[1]
        && sample["index"] == index && SampleCursor::new(page, sample, marker).is_some()
}

impl NetworkView
{
    /// @brief 같은 페이지 안에서도 봉인한 원문을 확인한 뒤 선택을 바꾼다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value, index: usize)
    {
        let (offset, marker) = page_position(index);
        let request = PinnedResultQuery::Page { channel: self.channel, offset, limit: PAGE_SIZE };
        self.bounds.set(None);
        let message = match project.read_pinned_result(&detail["source"], &detail["pin"], request)
        {
            Ok(mut response) if corresponds(&response, detail, self.channel, index) =>
            {
                self.page = response["page"].take();
                self.marker = marker;
                if self.error.take().is_some()
                {
                    self.chart_focus.reveal_after_layout(&self.viewport);
                }
                return;
            }
            Ok(_) => "선택한 원본과 채널 또는 표본이 일치하지 않습니다.".to_owned(),
            Err(error) => error.to_string(),
        };
        self.page = Value::Null;
        self.error = Some((index, message));
        self.chart_focus.reveal_after_layout(&self.viewport);
    }

    /// @brief 선택한 표본과 같은 위치에서 키보드와 단추 이동을 시작한다.
    fn cursor(&self) -> Option<SampleCursor>
    {
        SampleCursor::new(&self.page, &self.page["samples"][self.marker], self.marker)
    }

    /// @brief 다른 단축키는 상위 작업 영역으로 전달한다.
    pub(super) fn move_marker(&mut self, project: &Project, detail: &Value, key: &str) -> bool
    {
        let Some(next) = self.cursor().and_then(|cursor| cursor.key(key)) else
        {
            return false;
        };
        self.read(project, detail, next);
        true
    }

    /// @brief 성공하면 같은 단추에, 실패하면 다시 읽기 단추에 초점을 돌린다.
    pub(super) fn step(&mut self, project: &Project, detail: &Value, forward: bool) -> Option<FocusHandle>
    {
        let cursor = self.cursor()?;
        self.read(project, detail, cursor.adjacent(forward));
        Some(self.control_focus(5 + usize::from(forward)))
    }

    /// @brief 사라진 단추로 초점이 넘어가지 않도록 오류 화면의 공용 초점을 사용한다.
    pub(super) fn control_focus(&self, index: usize) -> FocusHandle
    {
        if self.error.is_some()
        {
            return self.chart_focus.handle();
        }
        self.controls[index].handle()
    }

    /// @brief 원문을 복구한 뒤 처음 요청했던 표본을 같은 채널에서 다시 읽는다.
    pub(super) fn recovery(&self, index: usize, message: &str, cx: &mut Context<Workspace>) -> Div
    {
        let retry = command(control("network-retry", "같은 표본 다시 읽기", 66), cx, move |view, project|
        {
            view.network.read(project, &view.detail, index);
            Some(view.network.chart_focus.handle())
        });
        let text = format!("{}번 표본을 읽지 못했습니다. 원본을 확인한 뒤 다시 읽으십시오. {message}", index + 1);
        let retry = retry.track_focus(&self.chart_focus.handle());
        self.chart_focus.track_input(div().flex().flex_col().gap_2().items_start()
            .child(alert("network-page-error", &text)).child(retry))
    }
}
