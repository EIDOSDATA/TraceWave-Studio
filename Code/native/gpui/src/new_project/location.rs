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

/// @brief 미리보기에서는 경로 이탈을 표시하지 않고 실제 명명·중복 검증은 코어에 맡긴다.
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
    if leaf.is_empty()
    {
        return "프로젝트 이름 또는 폴더 이름을 입력하세요.".to_owned();
    }
    if matches!(leaf, "." | "..") || leaf.contains(['/', '\\', ':'])
    {
        return "폴더 이름에는 드라이브나 경로를 넣을 수 없습니다. 저장할 하위 폴더 이름만 지정하세요.".to_owned();
    }
    format!("생성할 폴더 · {}", display_path(&parent.join(leaf)))
}
