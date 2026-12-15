//! @brief 메모리에 적용한 설정, 디스크의 외부 변경, 현재 편집 중인 초안을 구분해 안내한다.

use super::{DesktopDocking, DesktopPreferences, PreferencesView, Role};
use tracewave_core::Error;

mod save;
pub(super) use save::SaveState;

type Selection = (DesktopPreferences, DesktopDocking);
const RESTART: &str = "다른 창에서 환경설정을 바꿨습니다. Studio를 다시 시작하세요.";

/// @brief 공유 모드에서 잠시 숨긴 결과 설정도 비교해 다른 창의 변경을 덮어쓰지 않는다.
pub(super) fn editable_selection(applied: Selection, read: Result<Selection, String>) -> Result<Selection, String>
{
    let disk = read?;
    if applied != disk
    {
        return Err(RESTART.to_owned());
    }
    Ok(disk)
}

/// @brief 화면용 안내는 짧게 유지하고 접근성 이름에는 진단 코드와 구체적인 원인을 함께 남긴다.
pub(super) struct Notice
{
    message: String,
    detail: String,
    alert: bool,
}

impl Notice
{
    /// @brief 기록 중과 적용 완료는 오류가 없는 안내로 전달한다.
    pub(super) fn progress(text: &str) -> Self
    {
        Self { message: text.to_owned(), detail: text.to_owned(), alert: false }
    }

    /// @brief 편집이 막힌 이유와 현재 화면에 표시하는 값의 출처를 알린다.
    pub(super) fn read_only(detail: String) -> Self
    {
        let message = if detail == RESTART
        {
            "적용값 표시 중 · 외부 변경은 Studio를 다시 시작하면 반영됩니다.".to_owned()
        }
        else
        {
            detail.strip_prefix("E_CONFLICT ").unwrap_or(&detail).to_owned()
        };
        Self { message, detail, alert: true }
    }

    /// @brief 일시적인 잠금 해제와 다른 창에서 변경한 설정의 다시 읽기를 구분한다.
    pub(super) fn failure(error: Error) -> Self
    {
        let (message, detail) = match error
        {
            Error::Io(_) =>
            {
                let hint = "파일 사용 여부와 쓰기 권한을 확인하세요.";
                (hint.to_owned(), format!("E_IO {hint}"))
            }
            Error::Conflict(reason) => (reason.to_owned(), error.to_string()),
            _ => (error.to_string(), error.to_string()),
        };
        Self
        {
            message: format!("저장 실패 · {message}"),
            detail: format!("저장 실패 · {detail}"),
            alert: true,
        }
    }
}

impl PreferencesView
{
    /// @brief 환경설정 파일 한 건에 같이 기록하는 두 부분을 모두 대조한다.
    pub(super) fn dirty(&self) -> bool
    {
        self.saved.is_some_and(|saved| saved != self.draft || self.original_layout != self.draft_layout)
    }

    /// @brief 초안만 되돌려도 다른 창에서 바꾼 설정을 다시 저장한 것으로 안내하지 않는다.
    pub(super) fn after_edit(&mut self)
    {
        self.review = None;
        self.status.edited(self.dirty());
    }

    /// @brief 보조 기술에는 원인 코드도 남기며 키 충돌과 저장 실패를 동시에 전달한다.
    pub(super) fn feedback(&self) -> (String, String, Role)
    {
        let mut notices = Vec::new();
        let mut details = Vec::new();
        let mut role = Role::Status;
        if self.review.is_some()
        {
            notices.push("닫기 보류 · 미적용 설정".to_owned());
            details.push("닫기 보류 · 미적용 환경설정".to_owned());
            role = Role::Alert;
        }
        if self.saved.is_none()
        {
            notices.push("읽기 전용".to_owned());
            details.push("읽기 전용".to_owned());
        }
        if let Some(rejection) = &self.keyboard.rejection
        {
            let (notice, detail) = rejection.notice(self.draft.shortcuts);
            notices.push(notice);
            details.push(detail);
            role = Role::Alert;
        }
        if self.status.changed_elsewhere()
        {
            let (message, context) = if self.status.notice().is_some()
            {
                ("다른 창에서 설정 변경", "외부 변경 확인")
            }
            else if self.dirty()
            {
                ("저장 실패 · 다른 창에서 설정 변경\nStudio를 다시 시작하세요.", "저장 실패")
            }
            else
            {
                ("다른 창에서 설정 변경 · 적용값 유지\nStudio를 다시 시작하세요.", "현재 적용값 표시")
            };
            notices.push(message.to_owned());
            details.push(format!("{context} · E_CONFLICT {RESTART}"));
            role = Role::Alert;
        }
        if let Some(notice) = self.status.notice()
            && (notice.alert || self.keyboard.rejection.is_none())
        {
            if notice.alert
            {
                role = Role::Alert;
            }
            notices.push(notice.message.clone());
            details.push(notice.detail.clone());
        }
        if notices.is_empty()
        {
            let text = if self.dirty() {"미적용 환경설정"} else {"저장된 환경설정"};
            notices.push(text.to_owned());
            details.push(text.to_owned());
        }
        (notices.join("\n"), details.join(" · "), role)
    }
}

/// @brief 원문 읽기 실패와 다른 창의 키·숨은 배치 변경은 편집 가능한 기준으로 사용할 수 없다.
#[test]
fn external_edits_are_not_a_new_baseline()
{
    let mut applied = (DesktopPreferences::default(), DesktopDocking::default());
    applied.1.shared = true;
    assert!(editable_selection(applied, Ok(applied)).is_ok());
    let mut changed = applied;
    changed.1.results_summary_hidden = !changed.1.results_summary_hidden;
    assert!(editable_selection(applied, Ok(changed)).is_err());
    changed = applied;
    changed.0.shortcuts.rename = 9;
    assert!(editable_selection(applied, Ok(changed)).is_err());
    assert_eq!(editable_selection(applied, Err("읽기 실패".to_owned())).err().as_deref(), Some("읽기 실패"));
}

/// @brief 일시적인 저장 거절에는 다시 시도하는 방법을 유지한다.
#[test]
fn retry_and_restart_are_distinct()
{
    assert!(Notice::failure(Error::Conflict("잠시 후 다시 시도하십시오.")).message.contains("다시 시도"));
    assert!(Notice::read_only(RESTART.to_owned()).detail.contains("다시 시작"));
    assert!(Notice::failure(Error::Io(std::io::ErrorKind::PermissionDenied.into())).message.contains("쓰기 권한"));
}
