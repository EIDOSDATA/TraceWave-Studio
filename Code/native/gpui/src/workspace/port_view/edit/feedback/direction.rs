//! @brief 급전 방향의 숫자 오류와 단위 벡터 오류를 서로 다른 입력에 안내한다.

use super::{Context, Error, Feedback, Uuid, Window, Workspace};
use crate::workspace::port_view::excitation_edit::AXES;

/// @brief 상대 숫자 경로와 대상 급전의 절대 경로만 허용한다.
fn rejected_axis(port: Uuid, error: &Error, first: Option<usize>) -> Option<usize>
{
    let Error::Diagnostic { code, details, .. } = error else
    {
        return None;
    };
    let path = details["field_path"].as_str()?;
    let local = path.strip_prefix(&format!("ports.{port}."));
    if local == Some("direction") && *code == "E_PORT"
    {
        return Some(first.unwrap_or(0));
    }
    let field = local.or_else(|| (*code == "E_UNIT").then_some(path))?;
    AXES.iter().position(|(key, _)| *key == field)
}

impl Feedback
{
    /// @brief 오류가 난 축과 안내를 한 행에 배치하고 거절된 입력의 자릿수를 보존한다.
    pub(in crate::workspace::port_view) fn reject_direction(
        &mut self, port: Uuid, error: &Error, first: Option<usize>, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> String
    {
        self.issue = rejected_axis(port, error, first);
        let (Some(index), Error::Diagnostic { code, message, .. }) = (self.issue, error) else
        {
            return error.to_string();
        };
        if let Some(target) = &self.fields[index]
        {
            target.focus(window, cx);
        }
        let fix = match *code
        {
            "E_UNIT" => "유한한 숫자를 입력하십시오.",
            "E_PORT" => "벡터의 길이가 1이 되도록 수정하십시오.",
            _ => *message,
        };
        format!("여기 방향 {} · {fix} ({code})", AXES[index].1)
    }
}

/// @brief 다른 급전이나 무관한 수량으로 진단 초점을 넘기지 않는다.
#[test]
fn only_the_rejected_port_or_local_number_selects_an_axis()
{
    let port = Uuid::from_u128(2);
    let group = Error::Diagnostic
    {
        code: "E_PORT", message: "단위 벡터", details: serde_json::json!({"field_path": format!("ports.{port}.direction")}),
    };
    assert_eq!(rejected_axis(port, &group, Some(2)), Some(2));
    assert_eq!(rejected_axis(port, &group, None), Some(0));
    assert_eq!(rejected_axis(Uuid::from_u128(1), &group, Some(2)), None);
    for (key, expected) in [("direction.1", Some(1)), ("direction.3", None), ("resistance.value", None)]
    {
        let value = Error::Diagnostic
        {
            code: "E_UNIT", message: "숫자", details: serde_json::json!({"field_path": key}),
        };
        assert_eq!(rejected_axis(port, &value, Some(0)), expected);
    }
}

/// @brief 비슷한 이름의 다른 필드와 잘못된 급전의 오류를 선택한 축의 오류로 표시하지 않는다.
#[test]
fn unrelated_diagnostic_does_not_reuse_a_direction()
{
    let port = Uuid::from_u128(2);
    for (code, path) in [
        ("E_UNIT", format!("ports.{}.direction.2", Uuid::from_u128(1))),
        ("E_UNIT", "direction.1.value".to_owned()),
        ("E_PORT", "direction.2".to_owned()),
        ("E_PORT", format!("ports.{port}.excitation_box")),
    ]
    {
        let error = Error::Diagnostic
        {
            code, message: "급전 입력", details: serde_json::json!({"field_path": path}),
        };
        assert_eq!(rejected_axis(port, &error, Some(2)), None);
    }
    assert_eq!(rejected_axis(port, &Error::Conflict("개정 확인"), Some(1)), None);
}
