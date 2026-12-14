//! @brief 원본 재대조가 필요한 실패와 저장 위치만 바꾸면 되는 실패를 구별한다.

use super::*;
use tracewave_core::Error;

/// @brief 확인할 파일에 따라 오류 제목과 복구 방법을 정한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure
{
    Source,
    SavedPdf,
}

impl Failure
{
    /// @brief 저장한 PDF가 달라졌다는 이유만으로 원래 ZIP의 손상을 단정하지 않는다.
    pub(super) fn instructions(self) -> (&'static str, &'static str, &'static str)
    {
        match self
        {
            Self::Source => (
                "원문 대조 실패", "이전 원본 다시 대조",
                "원본을 복원한 뒤 다시 대조하거나 다른 파일을 선택하세요.",
            ),
            Self::SavedPdf => (
                "저장한 PDF 대조 실패", "원본 ZIP 다시 대조",
                "PDF를 열지 않았습니다. 원본 ZIP을 다시 대조한 뒤 새 이름으로 저장하세요.",
            ),
        }
    }
}

impl Document
{
    /// @brief 성공했을 때만 새 사본의 경로를 기록하고 저장 대상을 거절하면 기존 경로를 유지한다.
    pub(super) fn saved_copy(&mut self, target: &Path, result: tracewave_core::Result<()>)
        -> Result<(), SaveFailure>
    {
        match result
        {
            Ok(()) =>
            {
                self.saved = Some(target.to_owned());
                Ok(())
            }
            Err(Error::FieldContext { path: "target.extension", cause }) =>
            {
                let name = text(&self.review["file_name"]);
                let message = match Path::new(name).extension().and_then(|suffix| suffix.to_str())
                {
                    Some(suffix) => format!("파일 이름 끝에 .{suffix} 확장자를 사용하세요."),
                    None => "원문과 같은 확장자를 사용하세요.".to_owned(),
                };
                Err(SaveFailure::Target(target_notice(&cause, Some(message))))
            }
            Err(Error::FieldContext { path: "target", cause }) =>
            {
                Err(SaveFailure::Target(target_notice(&cause, None)))
            }
            Err(error) =>
            {
                self.saved = None;
                Err(SaveFailure::Source(crate::core_display::error(&error)))
            }
        }
    }
}

/// @brief 수정할 내용을 먼저 제시하고 기존 진단 코드는 끝에서 찾을 수 있게 한다.
fn target_notice(error: &Error, instruction: Option<String>) -> String
{
    let detail = crate::core_display::error(error);
    let Some((code, reason)) = detail.split_once(' ') else
    {
        return format!("사본 저장 실패 · {detail}");
    };
    let message = instruction.unwrap_or_else(||
    {
        if matches!(error, Error::Io(_))
        {
            return format!("쓰기 가능한 다른 폴더를 선택하세요. {reason}");
        }
        reason.to_owned()
    });
    format!("사본 저장 실패 · {message} ({code})")
}

#[derive(Debug)]
pub(super) enum SaveFailure
{
    Target(String),
    Source(String),
}

impl SourceView
{
    /// @brief 다시 시도할 명령에 초점을 두고 거절된 저장으로 직전의 성공 안내를 남기지 않는다.
    pub(in crate::workspace::geometry_properties::source) fn save_copy(
        &mut self, project: &Project, geometry: Uuid, target: &Path, window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        let Some(file) = self.reader.current.as_mut()
            .filter(|file| self.reader.failure.is_none() && file.role != "pdf") else
        {
            return;
        };
        let result = project.save_desktop_geometry_member(self.revision, geometry, &file.path, file.role, target);
        let (message, failed, focus) = match file.saved_copy(target, result)
        {
            Ok(()) =>
            {
                (format!("새 검증 사본을 저장했습니다. {}", target.display()), false, &self.reader.focus)
            }
            Err(SaveFailure::Target(message)) => (message, true, &self.reader.retry),
            Err(SaveFailure::Source(message)) =>
            {
                self.reader.failure = Some(Failure::Source);
                (message, true, &self.reader.recover)
            }
        };
        self.notice = Some((message, failed));
        focus.focus(window, cx);
    }
}
