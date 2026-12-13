//! @brief 가져오기 검토와 파일 교체를 구분하고 기존 사용자 대응의 복구 경로를 관리한다.

use super::{Draft, ImportFormat, ImportView, Project, Rc, SelectedNetworkFile, Uuid, Value};
use serde_json::json;

/// @brief 버튼과 오른쪽 속성이 같은 등록 가능 조건을 사용한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReviewState
{
    Empty,
    Pending,
    Mapping,
    Editing,
    Rejected,
    Retained,
    Conflict,
    Stale,
    Ready,
    Registered,
}

impl ReviewState
{
    /// @brief 파일 검사와 개정 게시, 프로젝트 저장을 각각 구분한다.
    pub(super) fn label(self) -> &'static str
    {
        match self
        {
            Self::Empty => "원본 파일을 선택하세요.",
            Self::Pending => "파일 선택 중",
            Self::Mapping => "CSV 열과 포트 대응이 필요합니다.",
            Self::Editing => "CSV 열 대응 편집 중 · 아직 반영되지 않음",
            Self::Rejected => "검토 오류 · 형식과 원문 확인 필요",
            Self::Retained => "교체 실패 · 이전 검토를 보존했습니다.",
            Self::Conflict => "원본 또는 열 대응이 바뀌었습니다. 해당 파일을 다시 선택하세요.",
            Self::Stale => "편집 개정이 바뀌었습니다. 같은 원문과 대응을 다시 검토하세요.",
            Self::Ready => "검토 완료 · 등록 전",
            Self::Registered => "편집 개정에 등록됨",
        }
    }
}

/// @brief 검토가 다른 프로젝트이거나 변경된 원본이면 개정 재검토만으로 통과시키지 않는다.
pub(super) fn reviewed(review: &Value, invalidated: bool, project: Uuid, head: Uuid) -> ReviewState
{
    if review["can_apply"] != true
    {
        return ReviewState::Rejected;
    }
    if invalidated || review["project_id"] != json!(project)
    {
        return ReviewState::Conflict;
    }
    if review["revision_id"] != json!(head)
    {
        return ReviewState::Stale;
    }
    ReviewState::Ready
}

impl ImportView
{
    /// @brief 편집·대기 중에는 그 아래에 보존된 이전 검토의 등록을 허용하지 않는다.
    pub(super) fn state(&self, project: &Project) -> ReviewState
    {
        if self.pending.is_some()
        {
            return ReviewState::Pending;
        }
        if self.csv_editor.is_some()
        {
            return ReviewState::Editing;
        }
        if self.rejected.is_some()
        {
            return ReviewState::Retained;
        }
        if let Some(draft) = &self.draft
        {
            return reviewed(&draft.review, draft.invalidated, project.id(), project.head());
        }
        if self.csv_file.is_some()
        {
            return ReviewState::Mapping;
        }
        if self.registered.is_some()
        {
            return ReviewState::Registered;
        }
        ReviewState::Empty
    }

    /// @brief 같은 CSV를 다시 열 때만 사용자가 편집한 대응을 재사용한다.
    pub(super) fn select_csv(&mut self, project: &Project, file: Rc<SelectedNetworkFile>)
    {
        if let Some(draft) = &self.draft
            && matches!(draft.format, ImportFormat::Csv(_))
            && draft.file.name() == file.name() && draft.file.source() == file.source()
        {
            let format = draft.format.clone();
            self.inspect(project, file, format);
            return;
        }
        self.draft = None;
        self.registered = None;
        self.rejected = None;
        self.csv_file = Some(file);
    }

    /// @brief 잘못 고른 파일로 교체하지 않고 이전 검토를 명시적으로 복원할 때까지 등록을 막는다.
    pub(super) fn reject(&mut self, issues: Option<Value>, error: String)
    {
        if self.draft.is_some()
        {
            self.rejected = Some(issues.unwrap_or(Value::Null));
        }
        self.notice = Some((error, true));
    }

    /// @brief 새 원문과 열 대응의 검토를 마친 뒤에만 기존 검토와 교체한다.
    pub(super) fn inspect(&mut self, project: &Project, file: Rc<SelectedNetworkFile>, format: ImportFormat)
    {
        match project.preview_selected_network_file_with_interpretation(&file, format.core())
        {
            Ok((review, _)) if review["can_apply"] != true && self.draft.is_some() =>
            {
                self.reject(Some(review), format!("{} · 새 자료의 검토에 실패했습니다.", file.name()));
            }
            Ok((review, interpretation)) =>
            {
                self.registered = None;
                self.rejected = None;
                self.notice = None;
                self.csv_file = matches!(format, ImportFormat::Csv(_)).then(|| file.clone());
                self.draft = Some(Draft
                {
                    file,
                    format,
                    review,
                    interpretation,
                    command: Uuid::new_v4(),
                    offset: 0,
                    mapping_offset: 0,
                    invalidated: false,
                });
            }
            Err(error) => self.reject(None, error.to_string()),
        }
    }

    /// @brief 보존한 초안 복원에는 기존 명령을, 개정 변경 뒤 새 검토에는 새 명령을 쓴다.
    pub(super) fn recover(&mut self, project: &Project)
    {
        match self.state(project)
        {
            ReviewState::Retained =>
            {
                self.rejected = None;
                self.notice = Some(("이전 검토로 돌아왔습니다.".to_owned(), false));
            }
            ReviewState::Stale =>
            {
                if let Some(draft) = &self.draft
                {
                    self.inspect(project, draft.file.clone(), draft.format.clone());
                }
            }
            _ => {}
        }
    }
}
