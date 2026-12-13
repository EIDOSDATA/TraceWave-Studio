//! @brief 명령 찾기와 최근 프로젝트에서 검색 결과의 표시 순서로 이동한다.

/// @brief 빈 검색에는 선택을 만들지 않고 처음과 끝에서 목록 밖으로 벗어나지 않는다.
pub(crate) fn next_index(index: usize, count: usize, key: &str) -> Option<usize>
{
    let last = count.checked_sub(1)?;
    match key
    {
        "up" => Some(index.saturating_sub(1)),
        "down" => Some(index.saturating_add(1).min(last)),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}
