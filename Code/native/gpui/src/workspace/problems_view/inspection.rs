//! @brief 검사 기록은 읽을 수 있게 두고 검사와 선택이 바뀔 때마다 옛 이동 명령을 만료한다.

use super::{ProblemInput, Uuid, Value};

/// @brief 같은 개정에서 재검사하거나 같은 쪽으로 돌아와도 기존 접근성 노드를 재사용하지 않는다.
pub(super) struct Inspection
{
    pub(super) report: Option<Value>,
    pub(super) inputs: Vec<Option<ProblemInput>>,
    pub(super) failure: Option<String>,
    pub(super) page: Uuid,
    pub(super) selection: Uuid,
}

impl Inspection
{
    /// @brief 검사 목적에 대응하는 새 빈 표를 만든다.
    pub(super) fn new() -> Self
    {
        Self
        {
            report: None,
            inputs: Vec::new(),
            failure: None,
            page: Uuid::new_v4(),
            selection: Uuid::new_v4(),
        }
    }

    /// @brief 검사와 입력 경로를 모두 읽은 경우에만 이전 기록과 실패 표시를 대체한다.
    pub(super) fn complete(&mut self, report: Value, inputs: Vec<Option<ProblemInput>>)
    {
        self.report = Some(report);
        self.inputs = inputs;
        self.failure = None;
        self.renew_page();
    }

    /// @brief 이전 검사와 위치는 대조용으로 남기되 기존 입력란과 이동 경로는 폐기한다.
    pub(super) fn fail(&mut self, message: String)
    {
        self.failure = Some(message);
        self.inputs.clear();
        self.renew_page();
    }

    /// @brief 다른 페이지의 같은 행 번호나 취소 후 복원한 화면에 이전 버튼을 연결하지 않는다.
    pub(super) fn renew_page(&mut self)
    {
        self.page = Uuid::new_v4();
        self.renew_selection();
    }

    /// @brief 행 자체의 키보드 초점을 유지하면서 선택한 대상의 명령만 교체한다.
    pub(super) fn renew_selection(&mut self)
    {
        self.selection = Uuid::new_v4();
    }

    /// @brief 현재 프로젝트와 독립적으로 검사한 원본의 식별자를 읽는다.
    pub(super) fn revision(&self) -> Option<Uuid>
    {
        self.report.as_ref().and_then(|report| report["revision_id"].as_str()).and_then(|id| Uuid::parse_str(id).ok())
    }

    /// @brief 개정이 같더라도 직전 검사가 실패했다면 위치와 입력을 열 수 없다.
    pub(super) fn current(&self, head: Uuid) -> bool
    {
        self.failure.is_none() && self.revision() == Some(head)
    }

    /// @brief 첫 검사 실패와 과거 검사 기록이 있는 경우를 구분한다.
    pub(super) fn warning(&self) -> Option<&'static str>
    {
        self.failure.as_ref()?;
        if self.report.is_some()
        {
            Some("재검사 실패 · 이전 검사")
        }
        else
        {
            Some("검사 실패")
        }
    }
}
