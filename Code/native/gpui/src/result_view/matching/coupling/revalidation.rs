//! @brief 결합 검토 중 원문을 잃으면 입력 근거와 계산 후보를 함께 해제하고 복원 후 다시 대조한다.

use super::{Source, array, reveal_focus};
use crate::result_view::matching::MatchingView;
use crate::workspace::Workspace;
use gpui::{Context, FocusHandle, Window};
use serde_json::Value;
use tracewave_core::{Error, Project, Result};

/// @brief 이름이나 기준면의 입력 오류와 원문 누락 및 무결성 오류를 구분한다.
fn lost_input(error: &Error) -> bool
{
    match error
    {
        Error::Integrity(_) | Error::MissingArtifact(_) => true,
        Error::FieldContext { cause, .. } => lost_input(cause),
        Error::Diagnostic { code: "E_HASH" | "E_MISSING_ARTIFACT", .. } => true,
        _ => false,
    }
}

/// @brief 복원한 파일은 초안과 같은 입력 개정, 등록 ID와 고정 해시에 연결돼야 한다.
fn same_input(previous: &Value, current: &Value) -> bool
{
    previous["source"]["dataset_id"].is_string() && previous["source"]["revision_id"].is_string()
        && previous["pin"]["dataset_sha256"].is_string()
        && previous["source"] == current["source"] && previous["pin"] == current["pin"]
}

impl MatchingView
{
    /// @brief 초안 이름과 회로를 유지하고 재검토할 단추에 초점을 돌려준다.
    pub(super) fn coupling_failure(
        &mut self, error: Error, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        if lost_input(&error)
        {
            self.coupling.clear_load();
        }
        self.notice = Some((error.to_string(), true));
        let check = &self.coupling.draft.as_ref()?.check;
        let handle = check.focus.clone();
        reveal_focus(handle.clone(), check.anchor.clone(), window, cx);
        Some(handle)
    }

    /// @brief 입력이 해제된 초안에서만 새 원문과 표본을 읽고 전체 검증을 통과한 자료만 다시 연결한다.
    pub(super) fn restore_draft_input(&mut self, project: &Project) -> Result<()>
    {
        let Some(draft) = &self.coupling.draft else
        {
            return Ok(());
        };
        if project.head() != draft.revision
        {
            self.coupling.clear_load();
            return Err(Error::Conflict("입력 개정이 바뀌었습니다. 검토를 취소하고 현재 개정에서 부하를 선택하십시오."));
        }
        if let Some(load) = &self.coupling.load
        {
            if !same_input(&draft.load, &load.details)
            {
                return Err(Error::Integrity("현재 선택한 부하가 검토하던 입력과 다릅니다."));
            }
            return Ok(());
        }
        let id = &draft.load["source"]["dataset_id"];
        let entry = array(&self.library["datasets"]).iter().find(|entry| entry["id"] == *id)
            .ok_or(Error::MissingArtifact("검토하던 부하의 등록 정보를 찾을 수 없습니다."))?;
        let load = Source::open(project, entry)?;
        if !same_input(&draft.load, &load.details)
        {
            return Err(Error::Integrity("복원한 부하가 검토하던 입력과 다릅니다."));
        }
        self.coupling.install_verified_load(project, load)
    }
}

#[cfg(test)]
mod tests
{
    use super::{Error, lost_input, same_input};
    use serde_json::json;

    /// @brief 오류 문구에 등장하는 코드나 사용자가 바꾼 이름 때문에 정상 입력을 지우지 않는다.
    #[test]
    fn only_artifact_failures_release_the_selected_load()
    {
        assert!(lost_input(&Error::Integrity("해시 불일치")));
        assert!(lost_input(&Error::MissingArtifact("파일 없음")));
        let wrapped = Error::FieldContext { path: "dataset_id", cause: Box::new(Error::Integrity("원문 변경")) };
        assert!(lost_input(&wrapped));
        let diagnostic = Error::Diagnostic { code: "E_HASH", message: "해시 불일치", details: json!({}) };
        assert!(lost_input(&diagnostic));
        assert!(!lost_input(&Error::Schema("E_HASH라는 이름")));
        assert!(!lost_input(&Error::Conflict("검토 후 이름 변경")));
        assert!(!lost_input(&Error::Reference("기준면 불일치")));
    }

    /// @brief 같은 이름으로 등록한 다른 개정이나 해시가 다른 자료는 원래 부하를 대신할 수 없다.
    #[test]
    fn retry_requires_the_same_source_revision_and_pin()
    {
        let original = json!({"source":{"revision_id":"A","dataset_id":"load"},"pin":{"dataset_sha256":"abc"}});
        assert!(same_input(&original, &original));
        for field in ["revision_id", "dataset_id"]
        {
            let mut changed = original.clone();
            changed["source"][field] = json!("다른 값");
            assert!(!same_input(&original, &changed));
        }
        let mut other = original.clone();
        other["pin"]["dataset_sha256"] = json!("def");
        assert!(!same_input(&original, &other));
        assert!(!same_input(&json!({}), &json!({})));
        let incomplete = json!({"source":{},"pin":{}});
        assert!(!same_input(&incomplete, &incomplete));
    }
}
