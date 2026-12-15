//! @brief 이름 입력에서 실제로 저장된 같은 종류의 이름만 비교한다.

use super::Value;
use std::collections::BTreeSet;

/// @brief 편집을 연 개정의 이름만 보관하고 키 입력마다 설계 원문을 다시 읽지 않는다.
pub struct DesktopNameCheck
{
    original: Option<String>,
    occupied: BTreeSet<String>,
}

impl DesktopNameCheck
{
    /// @brief 임시 표시는 이름을 명시적으로 저장할 때까지 중복 검사에서 제외한다.
    pub(super) fn new(target: &Value, others: Vec<Value>) -> Self
    {
        let original = target["name"].as_str().map(str::to_owned);
        let occupied = others.into_iter()
            .filter(|item| item["kind"] == target["kind"])
            .filter_map(|item| item["name"].as_str().map(str::to_owned))
            .collect();
        Self { original, occupied }
    }

    /// @brief 공용 속성 적용과 이름 입력에서 원문을 잘라내지 않고 같은 문자 조건을 검사한다.
    pub(in crate::project::editor_read) fn format_issue(name: &str) -> Option<&'static str>
    {
        if name.trim().is_empty()
        {
            return Some("이름을 입력하십시오.");
        }
        if name.trim() != name
        {
            return Some("이름 앞뒤의 공백을 지우십시오.");
        }
        if name.chars().any(char::is_control)
        {
            return Some("이름에서 줄바꿈과 제어 문자를 지우십시오.");
        }
        if name.chars().count() > 256
        {
            return Some("이름을 256자 이내로 줄이십시오.");
        }
        None
    }

    /// @brief 입력란의 안내에만 사용한다. 실제 변경은 기존 개정과 명령의 검증을 거친다.
    pub fn issue(&self, name: &str) -> Option<&'static str>
    {
        if let Some(message) = Self::format_issue(name)
        {
            return Some(message);
        }
        if self.original.as_deref() == Some(name)
        {
            return Some("현재 이름과 다르게 입력하거나 취소하십시오.");
        }
        if self.occupied.contains(name)
        {
            return Some("같은 목록에 이미 있는 이름입니다. 다른 이름을 입력하십시오.");
        }
        None
    }
}
