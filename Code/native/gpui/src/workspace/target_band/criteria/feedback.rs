//! @brief 성능 기준의 직접 입력 한계를 한 번에 검사하고 교정한 항목의 안내만 해제한다.

use super::{CriteriaDraft, METRICS, Mode, Workspace};
use crate::workspace::input_review::input_detail;
use gpui::{Context, Div, FocusHandle, Role, Stateful, div, prelude::*, rgb};
use tracewave_core::{Error, Project};

pub(super) struct Issues([Option<Error>; METRICS.len()]);

impl Issues
{
    /// @brief 첫 적용 뒤에는 화면 순서대로 다시 검사하되, 숨긴 값과 조합 중인 원문은 검사하지 않는다.
    fn inspect(checked: bool, entries: [(Mode, Option<&str>); METRICS.len()]) -> Self
    {
        Self(std::array::from_fn(|index|
        {
            let (Mode::Value, Some(text)) = entries[index] else
            {
                return None;
            };
            if !checked
            {
                return None;
            }
            Project::check_desktop_criterion_value(METRICS[index].0, text).err()
        }))
    }

    /// @brief 저장 순서나 마지막 조작에 관계없이 처음 남은 오류로 복귀한다.
    fn first(&self) -> Option<usize>
    {
        self.0.iter().position(Option::is_some)
    }

    /// @brief 범위는 단위와 함께 안내하고 접근성 이름과 도움말에는 원래 오류 번호와 내용을 보존한다.
    pub(super) fn alert(&self, index: usize, has_banner: bool, unit: &str) -> Option<Stateful<Div>>
    {
        let error = self.0[index].as_ref()?;
        let (metric, title) = METRICS[index];
        let id = if !has_banner && self.first() == Some(index)
        {
            "target-band-draft-error".to_owned()
        }
        else
        {
            format!("target-criteria-error-{metric}")
        };
        let message = error.to_string();
        let advice = match (error, Project::desktop_criterion_limits(metric))
        {
            (Error::Diagnostic { code: "E_SCHEMA", .. }, Some((None, upper))) =>
                format!("{upper} {unit} 이하로 입력하십시오."),
            (Error::Diagnostic { code: "E_SCHEMA", .. }, Some((Some(lower), upper))) =>
                format!("{lower} 이상 {upper} 이하의 비율을 입력하십시오."),
            _ => input_detail(&message).to_owned(),
        };
        let detail = format!("{title} 한계 · {message}");
        let alert = div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(detail.clone())
            .w_full().text_sm().text_color(rgb(0x912622)).bg(rgb(0xffeeee)).border_l_2()
            .border_color(rgb(0x912622)).px_2().py_1().child(advice);
        Some(crate::tool_icons::hint(alert, "성능 기준 입력 진단", &detail, None))
    }
}

impl CriteriaDraft
{
    /// @brief 렌더링과 초점 계산 모두 같은 시점의 입력 원문과 지정 방식을 사용한다.
    pub(super) fn issues(&self, cx: &Context<Workspace>) -> Issues
    {
        Issues::inspect(self.checked, self.metrics.each_ref().map(|draft|
        {
            (draft.mode, draft.input.read(cx).committed_value())
        }))
    }

    /// @brief 적용을 거절한 뒤에도 현재 오류가 남은 첫 입력란만 선택한다.
    pub(super) fn invalid_focus(&self, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        let index = self.issues(cx).first()?;
        Some(self.metrics[index].input.read(cx).focus.clone())
    }

    /// @brief 이탈 확인창도 현재 편집 초점과 같은 순서의 첫 진단을 사용한다.
    pub(in crate::workspace::target_band) fn first_error(&self, cx: &Context<Workspace>) -> Option<Error>
    {
        self.issues(cx).0.into_iter().flatten().next()
    }

    /// @brief 한계와 변경 사유의 조합 완료가 확인된 뒤, 저장 요청 전에 직접 입력을 검사한다.
    pub(in crate::workspace::target_band) fn check_limits(&mut self, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        self.checked = true;
        self.rejected_metric = None;
        self.invalid_focus(cx)
    }
}

#[cfg(test)]
mod tests
{
    use super::{Issues, Mode};

    /// @brief 첫 적용 뒤 두 오류를 같이 표시하고 교정한 칸을 건너뛰어 다음 오류를 선택한다.
    #[test]
    fn correction_moves_focus_to_the_next_invalid_limit()
    {
        let mut entries = [
            (Mode::Value, Some("0.125")), (Mode::Missing, None),
            (Mode::Absent, None), (Mode::Value, Some("2.01")),
        ];
        assert_eq!(Issues::inspect(false, entries).first(), None);
        let both = Issues::inspect(true, entries);
        assert_eq!(both.first(), Some(0));
        assert_eq!(both.0.each_ref().map(Option::is_some), [true, false, false, true]);
        entries[0].1 = Some(" -13.625 ");
        assert_eq!(Issues::inspect(true, entries).first(), Some(3));
        entries[3].1 = Some("1.75");
        assert_eq!(Issues::inspect(true, entries).first(), None);
    }

    /// @brief 미정·제외로 숨긴 한계와 조합 중인 원문은 건너뛰고 직접 입력 복귀 시 같은 값을 다시 검사한다.
    #[test]
    fn hidden_and_composing_limits_are_rechecked_when_committed()
    {
        let mut entries = [
            (Mode::Value, None), (Mode::Missing, Some("1.5")),
            (Mode::Absent, Some("-1")), (Mode::Value, Some("0")),
        ];
        assert_eq!(Issues::inspect(true, entries).first(), None);
        entries[1].0 = Mode::Value;
        entries[2].0 = Mode::Value;
        assert_eq!(Issues::inspect(true, entries).first(), Some(1));
        entries[1].0 = Mode::Missing;
        assert_eq!(Issues::inspect(true, entries).first(), Some(2));
        entries[0].1 = Some(" ");
        assert_eq!(Issues::inspect(true, entries).first(), Some(0));
    }
}
