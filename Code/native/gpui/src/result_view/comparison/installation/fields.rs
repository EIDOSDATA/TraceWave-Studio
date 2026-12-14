//! @brief 고정 실행의 공통 방사 또는 내부 필드 주파수에서만 원문 성분을 선택한다.

use super::{ComparisonView, FocusTarget, Installation, InstallationComparison, Project, Workspace, control, readings};
use crate::result_view::{array, status};
use gpui::{Context, FocusHandle, Window};
use serde_json::Value;

mod layout;
mod sample;
mod timeline;

const LABELS: [&str; 6] = ["Ex", "Ey", "Ez", "Hx", "Hy", "Hz"];

pub(super) struct Fields
{
    pair: Option<Box<[Value; 2]>>,
    frequencies: Vec<f64>,
    hz: Option<f64>,
    selected: Option<usize>,
    sample: Option<Value>,
    error: Option<String>,
    buttons: [FocusTarget; 12],
    retry: FocusTarget,
}

impl Fields
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            pair: None,
            frequencies: Vec::new(),
            hz: None,
            selected: None,
            sample: None,
            error: None,
            buttons: std::array::from_fn(|i| FocusTarget::new(49 + i as isize, window, cx)),
            retry: FocusTarget::new(49, window, cx),
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.pair = None;
        self.frequencies.clear();
        self.hz = None;
        self.selected = None;
        self.sample = None;
        self.error = None;
    }

    /// @brief 속성 패널의 상태는 방사 좌표가 아닌 현재 주파수에서의 필드 기록으로 판정한다.
    pub(super) fn summary(&self) -> (String, bool)
    {
        let (Some(pair), Some(hz)) = (&self.pair, self.hz) else
        {
            if self.error.is_some()
            {
                return ("필드 원본 확인 필요".to_owned(), false);
            }
            return ("공통 주파수 없음".to_owned(), false);
        };
        let count = pair.iter().filter(|view|
        {
            LABELS.iter().any(|label| timeline::component(view, hz, label).is_some())
        }).count();
        let state = match count
        {
            0 => "필드 미기록",
            1 => "한쪽 필드 기록",
            _ => "양쪽 필드 기록",
        };
        (format!("{}\n{state}", readings::frequency_label(hz)), count == 2)
    }

    fn index(&self) -> Option<usize>
    {
        let hz = self.hz?;
        self.frequencies.iter().position(|value| *value == hz)
    }

    pub(super) fn destination(&self, next: bool) -> Option<usize>
    {
        let index = self.index()?;
        if next
        {
            return (index + 1 < self.frequencies.len()).then_some(index + 1);
        }
        index.checked_sub(1)
    }

    /// @brief 파일 검증에 실패하면 이전 성분과 원문을 지우고 요청한 위치만 재시도용으로 남긴다.
    fn fail(&mut self, message: String) -> Option<FocusHandle>
    {
        self.pair = None;
        self.sample = None;
        self.frequencies.clear();
        self.error = Some(message);
        Some(self.retry.handle())
    }

    /// @brief 성분마다 고유한 Yee 격자의 중앙 한 점을 직접 읽고 모니터의 지문까지 다시 확인한다.
    fn read_sample(&mut self, report: &InstallationComparison, project: &Project) -> Option<FocusHandle>
    {
        self.sample = None;
        let index = self.selected?;
        let side = index / LABELS.len();
        let label = LABELS[index % LABELS.len()];
        let hz = self.hz?;
        let record = &self.pair.as_ref()?[side];
        let monitor = timeline::component(record, hz, label)?;
        match project.installation_field_sample(report, side, hz, label)
        {
            Ok(page) if page["source_ref"] == monitor["source_ref"] =>
            {
                self.sample = Some(page);
                None
            }
            Ok(_) => self.fail("선택한 성분의 원시 파일이 바뀌었습니다.".to_owned()),
            Err(error) => self.fail(crate::core_display::error(&error)),
        }
    }
}

impl Installation
{
    /// @brief 방사 주파수 표에서 넘어온 선택을 유지한다. 필드만 기록한 두 실행도 독립적으로 열 수 있다.
    pub(super) fn enter_fields(&mut self, project: &Project) -> Option<FocusHandle>
    {
        let report = self.report.as_ref()?.as_ref().ok()?;
        let fields = &mut self.fields;
        fields.hz = timeline::radiation(report, self.index).or(fields.hz);
        self.reload_fields(project)
    }

    /// @brief 필드 전용 주파수는 기존 방사 표의 인덱스를 바꾸지 않는다.
    pub(super) fn move_fields(&mut self, project: &Project, target: usize) -> Option<FocusHandle>
    {
        let hz = *self.fields.frequencies.get(target)?;
        let report = self.report.as_ref()?.as_ref().ok()?;
        if let Some(index) = (0..report.common.len()).find(|i| timeline::radiation(report, *i) == Some(hz))
        {
            self.index = index;
        }
        self.fields.hz = Some(hz);
        self.reload_fields(project)
    }

    fn reload_fields(&mut self, project: &Project) -> Option<FocusHandle>
    {
        let report = self.report.as_ref()?.as_ref().ok()?;
        let fields = &mut self.fields;
        let pair = match project.installation_fields(report)
        {
            Ok(pair) => pair,
            Err(error) => return fields.fail(crate::core_display::error(&error)),
        };
        fields.error = None;
        fields.frequencies = timeline::frequencies(report, &pair);
        if fields.hz.is_none()
        {
            fields.hz = fields.frequencies.first().copied();
        }
        if fields.hz.is_some() && fields.index().is_none()
        {
            return fields.fail("선택한 공통 주파수의 기록을 확인할 수 없습니다.".to_owned());
        }
        fields.pair = Some(Box::new(pair));
        fields.read_sample(report, project)
    }
}
