//! @brief 방사 기록의 선행 조건과 수정 가능한 잔차 오류를 서로 다른 위치에 표시한다.

use super::{Context, Error, FocusHandle, LOSS, LossDraft, RESIDUAL, Window, Workspace};
use super::super::input_notice;
use crate::workspace::input_review::input_detail;
use gpui::{Div, Stateful};

/// @brief 오류가 있는 항목과 직접 해결할 수 없는 공통 오류를 구별한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Location
{
    Name,
    Recording,
    Residual,
    General,
}

/// @brief 직접 포트 표본 여부는 저장 조건을 검증한 코어의 진단 경로로만 판단한다.
fn feedback(error: &str, has_radiation: bool) -> (Location, String)
{
    let Some((message, path)) = error.rsplit_once(" · ") else
    {
        return (Location::General, error.to_owned());
    };
    match path
    {
        "condition.name" => (Location::Name, format!("새 조건 이름 · {}", input_detail(message))),
        RESIDUAL => (Location::Residual, format!("최대 상대 잔차 · {}", input_detail(message))),
        LOSS if !has_radiation => (Location::Recording,
            "NF2FF 방사 기록이 없습니다. 방사 기록 조건을 먼저 저장하고 기준 조건으로 선택하세요.".to_owned()),
        LOSS => (Location::Residual, "최대 상대 잔차 · 0.0001~0.1 사이의 비율을 입력하세요.".to_owned()),
        "settings.radiation.frequency_hz" => (Location::Recording,
            "직접 포트 표본에 없는 주파수가 있습니다. 방사 기록의 주파수를 직접 표본으로 바꿔 저장하고 그 조건을 선택하세요.".to_owned()),
        _ => (Location::General, error.to_owned()),
    }
}

impl LossDraft
{
    /// @brief 확인창에서도 편집기와 같은 수정 방법을 사용한다.
    pub(in crate::workspace::solver_conditions) fn guidance(&self, error: &str) -> String
    {
        feedback(error, self.radiation_hz.is_some()).1
    }

    /// @brief 진단 하나를 해당 입력에만 배치하고 원래 경로와 내용을 유지한다.
    pub(super) fn notice(&self, location: Location, error: Option<&str>) -> Option<Stateful<Div>>
    {
        let raw = error?;
        let (target, message) = feedback(raw, self.radiation_hz.is_some());
        (target == location).then(|| input_notice::notice("solver-loss-edit-error", "독립 손실 입력 확인", raw, message))
    }

    /// @brief 기준 조건을 다시 선택해야 할 경우 잔차 값을 편집하도록 유도하지 않는다.
    pub(super) fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>)
        -> (String, Option<FocusHandle>)
    {
        let Error::FieldContext { path, .. } = error else
        {
            return (error.to_string(), None);
        };
        let raw = format!("{error} · {path}");
        let focus = match feedback(&raw, self.radiation_hz.is_some()).0
        {
            Location::Name => &self.name_focus,
            Location::Recording => &self.options[usize::from(self.enabled)],
            Location::Residual => &self.residual_focus,
            Location::General => return (raw, None),
        };
        focus.focus(window, cx);
        (raw, Some(focus.handle()))
    }
}

/// @brief 같은 전력 수지 경로라도 빠진 방사 설정과 허용 범위 밖의 잔차를 구분한다.
#[test]
fn loss_guidance_depends_on_the_selected_condition()
{
    let error = format!("E_SCHEMA 검증 실패 · {LOSS}");
    let missing = feedback(&error, false);
    assert_eq!(missing.0, Location::Recording);
    assert!(missing.1.contains("방사 기록이 없습니다"));
    let range = feedback(&error, true);
    assert_eq!(range.0, Location::Residual);
    assert!(range.1.contains("0.0001~0.1"));
    let sampled = feedback("E_SCHEMA 검증 실패 · settings.radiation.frequency_hz", true);
    assert_eq!(sampled.0, Location::Recording);
    assert!(sampled.1.contains("직접 포트 표본"));
}

/// @brief 개별 수치와 이름 진단은 코어 원문에서 오류 코드만 분리한다.
#[test]
fn loss_numeric_and_name_feedback_remain_distinct()
{
    let residual = format!("E_UNIT 유한한 수를 입력하십시오. · {RESIDUAL}");
    assert_eq!(feedback(&residual, false), (Location::Residual, "최대 상대 잔차 · 유한한 수를 입력하십시오.".to_owned()));
    assert_eq!(feedback("E_SCHEMA 입력 필요 · condition.name", true), (Location::Name, "새 조건 이름 · 입력 필요".to_owned()));
    assert_eq!(feedback("확인 중", false), (Location::General, "확인 중".to_owned()));
}
