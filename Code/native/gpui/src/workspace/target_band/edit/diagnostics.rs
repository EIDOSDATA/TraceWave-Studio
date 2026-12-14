//! @brief 검증 실패 후 코어가 알려 준 필드의 입력과 초점을 유지한다.

use super::{BandDraft, BandFields, Error, FREQUENCIES, Workspace};
use gpui::{Context, Div, FocusHandle, Role, Stateful, div, prelude::*, rgb};

/// @brief 코어가 붙인 진단 번호만 분리하고 사용자가 입력한 일반 문장은 그대로 둔다.
pub(in crate::workspace::target_band) fn input_detail(error: &str) -> &str
{
    error.split_once(' ').filter(|(code, _)|
    {
        code.starts_with("E_") && code.bytes().all(|c| c.is_ascii_uppercase() || c == b'_' || c.is_ascii_digit())
    }).map_or(error, |(_, detail)| detail)
}

/// @brief 입력 오류는 해결 문구를 먼저 표시하고 원본 진단은 접근성 이름과 도구 설명에 유지한다.
pub(super) fn alert(error: &str) -> Stateful<Div>
{
    let message = input_detail(error);
    let text = format!("적용할 수 없습니다. {message}");
    let banner = div().id("target-band-draft-error").accessibility_id("target-band-draft-error")
        .role(Role::Alert).aria_label(format!("적용할 수 없습니다. {error}"))
        .p_2().border_l_2().border_color(rgb(0x912622)).bg(rgb(0xffeeee))
        .text_color(rgb(0x912622)).child(text);
    crate::tool_icons::hint(banner, "목표 입력 진단", error, None)
}

impl BandDraft
{
    /// @brief 진단에 없는 수치나 초안을 새로 만들지 않고 표시 중인 입력만 선택한다.
    pub(super) fn diagnostic_focus(&self, error: &Error, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        let path = match error
        {
            Error::FieldContext { path, .. } => *path,
            Error::Diagnostic { details, .. } => details["field_path"].as_str()?,
            _ => return None,
        };
        if path == "reason"
        {
            return Some(self.reason.read(cx).focus.clone());
        }
        match &self.fields
        {
            BandFields::Criteria(criteria) => criteria.diagnostic_focus(path, cx),
            BandFields::Samples(samples) | BandFields::NewTarget { samples, .. } if path.starts_with("sampling.") =>
            {
                samples.diagnostic_focus(path, cx)
            }
            BandFields::Frequencies(inputs) | BandFields::NewTarget { frequencies: inputs, .. } =>
            {
                let index = frequency_index(path)?;
                Some(inputs[index].input.read(cx).focus.clone())
            }
            _ => None,
        }
    }
}

/// @brief 전체 구간 오류는 종료 값, 개별 오류는 해당 수치로 연결한다.
fn frequency_index(path: &str) -> Option<usize>
{
    if path == "band"
    {
        return Some(1);
    }
    FREQUENCIES.iter().position(|(key, _)|
    {
        path == *key || path.strip_prefix(*key).is_some_and(|suffix| suffix.starts_with('.'))
    })
}

#[cfg(test)]
mod tests
{
    use super::frequency_index;

    /// @brief 분리할 진단 번호가 없는 경우에는 원문을 보존한다.
    #[test]
    fn only_strips_a_diagnostic_prefix()
    {
        assert_eq!(super::input_detail("E_UNIT 유한한 숫자를 입력하십시오."), "유한한 숫자를 입력하십시오.");
        assert_eq!(super::input_detail("E_단위 확인"), "E_단위 확인");
        assert_eq!(super::input_detail("이름을 입력하십시오."), "이름을 입력하십시오.");
    }

    /// @brief 별도 입력인 표본 개수나 관측 주파수를 대역 주파수로 처리하지 않는다.
    #[test]
    fn target_band_path_points_to_its_own_field()
    {
        assert_eq!(frequency_index("band.start.value"), Some(0));
        assert_eq!(frequency_index("band.end"), Some(1));
        assert_eq!(frequency_index("band.reference.value"), Some(2));
        assert_eq!(frequency_index("observation.frequency"), None);
        assert_eq!(frequency_index("sampling.count"), None);
    }
}
