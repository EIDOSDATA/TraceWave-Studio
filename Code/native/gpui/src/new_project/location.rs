//! @brief 사용자 입력을 바꾸지 않고 저장될 하위 폴더를 미리 표시한다.

use crate::recent_projects::display_path;
use std::path::Path;

/// @brief 사용자가 고칠 수 있는 입력 문제를 먼저 안내하고 코어 오류 코드는 뒤에 남긴다.
pub(super) fn creation_error(error: &tracewave_core::Error) -> String
{
    use tracewave_core::Error;
    match error
    {
        Error::Conflict("기존 프로젝트 경로를 덮어쓸 수 없습니다.") =>
            "이미 있는 폴더입니다. 다른 폴더 이름을 입력하거나 저장 위치를 바꾸세요. (E_CONFLICT)".to_owned(),
        Error::Schema("새 프로젝트 폴더 이름을 확인하십시오.") =>
            "폴더 이름만 입력하세요. 상위 폴더로 이동하거나 경로를 직접 넣을 수 없습니다. (E_SCHEMA)".to_owned(),
        _ => crate::core_display::error(error),
    }
}

/// @brief 명시적으로 비운 경우만 프로젝트 표시 이름을 폴더 이름으로 쓴다.
pub(super) fn folder_name<'a>(name: &'a str, folder: &'a str) -> &'a str
{
    if folder.is_empty()
    {
        name
    }
    else
    {
        folder
    }
}

/// @brief 저장과 같은 코어 검사에 실패했을 때만 입력값에 맞는 수정 방법을 표시한다.
pub(super) fn folder_issue(leaf: &str) -> Option<&'static str>
{
    if tracewave_core::Project::validate_desktop_folder_name(leaf).is_ok()
    {
        return None;
    }
    Some(if leaf.is_empty()
    {
        "프로젝트 이름 또는 폴더 이름을 입력하세요."
    }
    else if leaf.chars().count() > 255
    {
        "프로젝트 이름은 유지하고 폴더 이름을 255자 이내로 지정하세요."
    }
    else if matches!(leaf, "." | "..") || leaf.contains(['/', '\\', ':'])
    {
        "경로 대신 상위 폴더 안에 만들 폴더 이름만 입력하세요."
    }
    else if leaf.ends_with(['.', ' '])
    {
        "폴더 이름 끝의 마침표나 공백을 지우세요."
    }
    else if leaf.chars().any(|ch| ch < ' ' || "<>\"|?*".contains(ch))
    {
        "폴더 이름에서 제어 문자와 < > \" | ? * 문자를 빼세요."
    }
    else
    {
        "Windows 예약 이름입니다. 다른 폴더 이름을 지정하세요."
    })
}

/// @brief 오류를 낸 값만 추적한다. 직접 지정한 폴더는 프로젝트 표시 이름과 독립적이다.
pub(super) enum Rejected
{
    Name(String),
    Folder(String),
    Composing,
}

impl Rejected
{
    /// @brief 선택 이동이나 조합 중인 글자로는 오류를 해제하지 않는다.
    pub(super) fn changed(&self, name: Option<&str>, folder: Option<&str>) -> bool
    {
        match self
        {
            Self::Name(value) => name.is_some_and(|now| now != value),
            Self::Folder(value) => name.zip(folder).is_some_and(|(name, folder)| folder_name(name, folder) != value),
            Self::Composing => name.is_some() && folder.is_some(),
        }
    }
}

/// @brief 폴더 이름이 유효할 때만 결과 경로를 표시하고 실제 중복 검사는 게시 시점에 수행한다.
pub(super) fn preview(parent: Option<&Path>, name: Option<&str>, folder: Option<&str>) -> String
{
    let Some(parent) = parent else
    {
        return "저장할 상위 폴더를 선택하세요.".to_owned();
    };
    let (Some(name), Some(folder)) = (name, folder) else
    {
        return "입력 조합을 마치면 저장할 경로를 표시합니다.".to_owned();
    };
    let leaf = folder_name(name, folder);
    if let Some(issue) = folder_issue(leaf)
    {
        return issue.to_owned();
    }
    format!("생성할 폴더 · {}", display_path(&parent.join(leaf)))
}
