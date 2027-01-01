//! @brief 목표와 과거 대역을 채택할 때 이름 입력과 한글 조합을 함께 보호한다.

use super::{AdoptionDraft, Section, Workspace};
use gpui::{Context, Window};

pub(super) const COMPOSING: &str = "이름에 입력 중인 문자를 확정하거나 조합을 취소한 뒤 다시 시도하십시오.";

/// @brief 공백만 입력했더라도 사용자가 지우기 전에는 미적용 값으로 취급한다.
fn departure_warning(name: Option<&str>) -> Option<&'static str>
{
    match name
    {
        Some("") => None,
        Some(_) => Some("입력한 이름을 유지했습니다. 새 해석 조건을 적용하거나 채택을 취소한 뒤 이동하십시오."),
        None => Some(COMPOSING),
    }
}

/// @brief 거절된 이름을 직접 고쳤을 때만 이전 안내를 해제한다.
pub(super) fn name_changed(previous: Option<&str>, current: Option<&str>) -> bool
{
    current.is_some() && current != previous
}

impl AdoptionDraft
{
    /// @brief 입력란과 비교 원문을 그대로 두고 같은 양식에서 이탈 사유를 알린다.
    pub(super) fn warn(&mut self, message: &str, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.rejected_name = self.name.read(cx).committed_value().map(str::to_owned);
        self.error = Some(message.to_owned());
        self.focus(window, cx);
        cx.notify();
    }
}

impl Workspace
{
    /// @brief 조건이나 출처를 교체하기 전에 호출한다. 빈 초안만 확인 없이 닫을 수 있다.
    pub(in crate::workspace) fn can_leave_band_adoption(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(view) = self.conditions.as_mut() else
        {
            return true;
        };
        for slot in [&mut view.target_comparison.draft, &mut view.historical.draft]
        {
            let Some(draft) = slot.as_mut() else
            {
                continue;
            };
            if let Some(message) = departure_warning(draft.name.read(cx).committed_value())
            {
                view.section = Section::Frequency;
                draft.warn(message, window, cx);
                return false;
            }
            *slot = None;
        }
        true
    }
}

#[cfg(test)]
mod tests
{
    use super::{COMPOSING, departure_warning};

    /// @brief 같은 이름의 재입력과 조합 중인 이름은 교정으로 처리하지 않는다.
    #[test]
    fn name_correction_is_committed_and_different()
    {
        use super::name_changed;
        let rejected = Some("검수 직접 25점");
        assert!(!name_changed(rejected, None));
        assert!(!name_changed(rejected, rejected));
        assert!(name_changed(rejected, Some("목표 등간격 21점")));
    }

    /// @brief 이름이 비어 있을 때만 초안을 닫고 확정 전 조합은 별도로 안내한다.
    #[test]
    fn only_empty_committed_name_allows_departure()
    {
        assert_eq!(departure_warning(Some("")), None);
        assert_eq!(departure_warning(None), Some(COMPOSING));
        assert!(departure_warning(Some("새 대역")).is_some());
        assert!(departure_warning(Some("  ")).is_some());
    }
}
