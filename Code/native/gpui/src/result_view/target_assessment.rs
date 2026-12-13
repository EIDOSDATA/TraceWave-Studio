//! @brief 선택한 결과에 봉인된 목표 판정과 표본을 원본 해시로 조회한다.

use gpui::{Context, Div, FocusHandle, ScrollHandle, Window};
use serde_json::Value;
use tracewave_core::{Project, TargetAssessmentQuery};
use uuid::Uuid;

use super::network::{impedance, scalar};
use super::{array, status, table_with_spans, workbench::command};
use crate::workspace::{FocusTarget, Workspace, control, named_control, section_title};

const PAGE_SIZE: usize = 201;

mod layout;
mod original;
mod review;
mod samples;
mod values;

#[cfg(test)]
mod tests;

use values::{criterion_table, decision, estimated_span, frequency_band, frequency_unit, metric, number, quantity,
    recorded, sample_cells, text, verification};

pub(super) struct TargetAssessmentView
{
    selected: Option<Uuid>,
    summary: Value,
    page: Value,
    criterion: usize,
    entry: FocusTarget,
    original_button: FocusTarget,
    original_body: FocusTarget,
    original_pages: [FocusTarget; 2],
    launch: FocusTarget,
    reevaluate: FocusTarget,
    sample_range: FocusTarget,
    all_samples: FocusTarget,
    previous: FocusTarget,
    next: FocusTarget,
    failure: FocusTarget,
    original: Option<Value>,
    draft: Option<review::Draft>,
    notice: Option<String>,
    error: Option<String>,
}

impl TargetAssessmentView
{
    /// @brief 최초 배치와 재평가 후 복귀 시 실제로 보이는 컨트롤을 기준으로 이동한다.
    pub(super) fn new(_scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            selected: None,
            summary: Value::Null,
            page: Value::Null,
            criterion: 0,
            entry: FocusTarget::new(36, window, cx),
            original_button: FocusTarget::new(67, window, cx),
            original_body: FocusTarget::new(68, window, cx),
            original_pages: std::array::from_fn(|index| FocusTarget::new(69 + index as isize, window, cx)),
            launch: FocusTarget::new(71, window, cx),
            reevaluate: FocusTarget::new(72, window, cx),
            sample_range: FocusTarget::new(82, window, cx),
            all_samples: FocusTarget::new(83, window, cx),
            previous: FocusTarget::new(84, window, cx),
            next: FocusTarget::new(85, window, cx),
            failure: FocusTarget::new(35, window, cx),
            original: None,
            draft: None,
            notice: None,
            error: None,
        }
    }

    /// @brief 평가를 작성 중이면 편집기 안의 초점을 유지한다.
    pub(super) fn entry_handle(&self) -> Option<FocusHandle>
    {
        self.draft.is_none().then(|| self.entry.handle())
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    /// @brief 결과가 바뀌면 이전 판정과 원문 표시를 함께 해제한다.
    pub(super) fn reset(&mut self)
    {
        self.selected = None;
        self.summary = Value::Null;
        self.page = Value::Null;
        self.criterion = 0;
        self.notice = None;
        self.error = None;
        self.original = None;
    }

    /// @brief 선택 원본과 평가의 봉인을 코어에서 대조한 뒤 요약을 읽는다.
    fn open(&mut self, project: &Project, source: &Value, id: Uuid)
    {
        self.reset();
        self.selected = Some(id);
        match project.read_pinned_target_assessment(&source["source"],&source["pin"],id,TargetAssessmentQuery::Summary)
        {
            Ok(summary) => self.summary = summary,
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// @brief 현재 기준의 실제 표본만 페이지 단위로 다시 읽는다.
    fn samples(&mut self, project: &Project, source: &Value, offset: usize)
    {
        let Some(id) = self.selected else
        {
            return;
        };
        let query = TargetAssessmentQuery::Points {criterion:self.criterion,offset,limit:PAGE_SIZE};
        match project.read_pinned_target_assessment(&source["source"],&source["pin"],id,query)
        {
            Ok(page) =>
            {
                self.page = page;
                self.error = None;
            }
            Err(error) =>
            {
                self.page = Value::Null;
                self.error = Some(error.to_string());
            }
        }
    }

    /// @brief 판정 기록을 읽을 수 없으면 이전 표본을 표시하지 않고 오류 안내로 이동한다.
    fn focus_after_read(&self) -> FocusHandle
    {
        if self.error.is_some()
        {
            return self.failure.handle();
        }
        self.entry.handle()
    }
}
