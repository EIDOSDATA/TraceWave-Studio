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
mod recovery;
mod review;
mod samples;
mod values;

#[cfg(test)]
mod tests;

use values::{criterion_table, decision, estimated_span, frequency_band, frequency_unit, metric, number, quantity,
    recorded, sample_cells, text, verification};

/// @brief 원문과 표본 페이지의 요청을 각각 갱신하고 평가를 다시 열 때는 두 쪽을 함께 교체한다.
struct PageControls
{
    original: Uuid,
    samples: Uuid,
}

impl PageControls
{
    fn new() -> Self
    {
        Self { original: Uuid::new_v4(), samples: Uuid::new_v4() }
    }

    fn replace_original(&mut self)
    {
        self.original = Uuid::new_v4();
    }

    fn replace_samples(&mut self)
    {
        self.samples = Uuid::new_v4();
    }
}

pub(super) struct TargetAssessmentView
{
    controls: PageControls,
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
    pending: Option<std::rc::Rc<recovery::Pending>>,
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
            controls: PageControls::new(),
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
            pending: None,
            original: None,
            draft: None,
            notice: None,
            error: None,
        }
    }

    /// @brief 평가를 작성 중이면 편집기 안의 초점을 유지한다.
    pub(super) fn entry_handle(&self) -> Option<FocusHandle>
    {
        if self.pending.is_some()
        {
            return Some(self.failure.handle());
        }
        self.draft.is_none().then(|| self.entry.handle())
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some()
    }

    /// @brief 결과가 바뀌면 이전 판정과 원문 표시를 함께 해제한다.
    pub(super) fn reset(&mut self)
    {
        self.controls = PageControls::new();
        self.selected = None;
        self.pending = None;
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
            Err(error) => self.reject(id, recovery::Request::Summary, error.to_string()),
        }
    }

    /// @brief 평가 화면에 남아 있는 현재 페이지의 요청만 처리한다.
    fn readable(&self, tab: super::Tab) -> bool
    {
        tab == super::Tab::Targets && self.summary.is_object() && self.draft.is_none()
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
