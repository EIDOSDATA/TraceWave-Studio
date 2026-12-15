//! @brief 재료 후보 검토에서 입력 오류를 실제로 편집할 탭과 수치 또는 근거 칸에 연결한다.

use super::{FIELDS, Mode, UNSPECIFIED_BAND_REASON};
use serde_json::{Value, json};

/// @brief 관측값과 미정값에는 숨겨 둔 사용자 입력 규칙을 적용하지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field
{
    Name,
    Value(usize),
    Reason(usize),
    Minimum,
    Maximum,
    BandReason,
}

#[derive(Debug)]
pub(super) struct Problem
{
    pub(super) field: Field,
    pub(super) message: String,
}

impl Field
{
    /// @brief 이름은 모든 탭에 공통이므로 현재 탭을 유지한다.
    pub(super) fn tab(self, current: usize) -> usize
    {
        match self
        {
            Self::Name => current,
            Self::Value(index) | Self::Reason(index) => index,
            Self::Minimum | Self::Maximum | Self::BandReason => FIELDS.len() + 1,
        }
    }

    /// @brief 진단 메시지를 해석하지 않고 입력 위치를 함께 전달한다.
    fn problem(self, message: impl Into<String>) -> Problem
    {
        Problem { field: self, message: message.into() }
    }
}

/// @brief 코어에서 허용하는 문자 수와 같은 단위로 검사한다. 사용자가 쓴 문자열은 자르지 않는다.
fn checked_text<'a>(field: Field, name: &str, text: &'a str, limit: usize) -> Result<&'a str, Problem>
{
    let text = text.trim();
    if text.is_empty()
    {
        let message = match field
        {
            Field::Name => "새 재료의 이름을 입력하세요.".to_owned(),
            _ => format!("{name}를 작성하세요."),
        };
        return Err(field.problem(message));
    }
    if text.contains('\0') || text.chars().count() > limit
    {
        return Err(field.problem(format!("{name} · 널 문자 없이 {limit}자까지 입력할 수 있습니다.")));
    }
    Ok(text)
}

/// @brief 재료 이름은 공백을 제외하고 한 글자 이상이어야 한다.
pub(super) fn material_name(raw: &str) -> Result<&str, Problem>
{
    checked_text(Field::Name, "재료 이름", raw, 256)
}

/// @brief 상대 유전율은 양수, 손실 탄젠트와 전도도는 0 이상이다. 미정과 수치 0은 구분한다.
pub(super) fn property(index: usize, mode: Mode, raw: &str, reason: &str) -> Result<Value, Problem>
{
    let (key, short, _, _, title) = FIELDS[index];
    match mode
    {
        Mode::Missing => Ok(json!({"mode":"missing","reason":format!("{short} 값을 미정으로 유지함")})),
        Mode::Catalog => Ok(json!({"mode":"catalog","reason":format!("선택한 원문 관측의 {short} 값을 채택함")})),
        Mode::User =>
        {
            let positive = key == "epsilon_r";
            let value = raw.trim().parse::<f64>().ok()
                .filter(|n| n.is_finite() && *n >= 0.0 && (!positive || *n > 0.0))
                .ok_or_else(||
                {
                    let range = if positive
                    {
                        "0보다 큰"
                    }
                    else
                    {
                        "0 이상의"
                    };
                    Field::Value(index).problem(format!("{title} · {range} 유한한 수치를 입력하세요."))
                })?;
            let reason = checked_text(Field::Reason(index), &format!("{short} 직접 입력 근거"), reason, 512)?;
            Ok(json!({"mode":"user","value":value,"reason":reason}))
        }
    }
}

/// @brief 지정하지 않은 경계는 비워 두고 지정한 주파수에만 양수 조건을 적용한다.
fn boundary(field: Field, name: &str, raw: &str) -> Result<Option<f64>, Problem>
{
    let text = raw.trim();
    if text.is_empty()
    {
        return Ok(None);
    }
    text.parse::<f64>().ok().filter(|number| number.is_finite() && *number > 0.0)
        .map(Some).ok_or_else(|| field.problem(format!("적용 대역 {name} · 0보다 큰 유한한 주파수를 Hz로 입력하세요.")))
}

/// @brief 상수 모델의 적용 대역과 그 근거를 각 물성의 측정 주파수와 구별한다.
pub(super) fn band(lower: &str, upper: &str, basis: &str) -> Result<Value, Problem>
{
    let min = boundary(Field::Minimum, "하한", lower)?;
    let max = boundary(Field::Maximum, "상한", upper)?;
    if let (Some(low), Some(high)) = (min, max) && low > high
    {
        return Err(Field::Maximum.problem("적용 대역 상한이 하한보다 작습니다. 상한을 하한 이상으로 입력하세요."));
    }
    let reason = if min.is_none() && max.is_none() && basis.trim().is_empty()
    {
        UNSPECIFIED_BAND_REASON
    }
    else
    {
        checked_text(Field::BandReason, "적용 대역 근거", basis, 512)?
    };
    Ok(json!({"min":min,"max":max,"reason":reason}))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 숫자 형식과 부호가 맞지 않으면 근거보다 수치를 먼저 수정한다.
    #[test]
    fn property_rules_follow_the_selected_quantity()
    {
        for index in 0..FIELDS.len()
        {
            for raw in ["", "NaN", "-0.01", "1e999", "0 mm"]
            {
                let issue = property(index, Mode::User, raw, "").unwrap_err();
                assert_eq!(issue.field, Field::Value(index));
                assert_eq!(issue.field.tab(4), index);
                assert!(issue.message.contains(FIELDS[index].4));
            }
        }
        assert_eq!(property(0, Mode::User, "0", "근거").unwrap_err().field, Field::Value(0));
        for index in [1, 2]
        {
            let value = property(index, Mode::User, "0.0000", "사용자 근거").unwrap();
            assert_eq!(value["value"], 0.0);
            assert_eq!(value["reason"], "사용자 근거");
        }
    }

    /// @brief 직접 입력에만 근거가 필요하며 다른 모드에서는 숨은 숫자를 명세에 넣지 않는다.
    #[test]
    fn only_active_user_values_require_evidence()
    {
        let issue = property(2, Mode::User, "0", "  ").unwrap_err();
        assert_eq!(issue.field, Field::Reason(2));
        assert!(issue.message.contains("전도도"));
        for mode in [Mode::Missing, Mode::Catalog]
        {
            let choice = property(0, mode, "-5", "보류 근거").unwrap();
            assert!(choice.get("value").is_none());
            assert_ne!(choice["reason"], "보류 근거");
        }
    }

    /// @brief 빈 경계, 한쪽 경계와 단일 주파수는 상하한 역전과 구분한다.
    #[test]
    fn band_error_selects_the_editable_edge_or_basis()
    {
        assert_eq!(band("", "", "").unwrap()["reason"], UNSPECIFIED_BAND_REASON);
        assert_eq!(band("0", "3", "근거").unwrap_err().field, Field::Minimum);
        assert_eq!(band("", "inf", "근거").unwrap_err().field, Field::Maximum);
        assert_eq!(band("4", "3", "근거").unwrap_err().field, Field::Maximum);
        assert_eq!(band("2", "", "").unwrap_err().field, Field::BandReason);
        assert_eq!(Field::BandReason.tab(1), 4);
        assert_eq!(band("2", "2", "근거").unwrap()["min"], 2.0);
        assert!(band("", "2", "근거").unwrap()["min"].is_null());
    }

    /// @brief 한글 문자 길이의 경계와 공통 이름 칸의 탭 유지를 확인한다.
    #[test]
    fn text_limits_use_characters_and_keep_the_context()
    {
        assert!(material_name(&"가".repeat(256)).is_ok());
        assert_eq!(material_name(&"가".repeat(257)).unwrap_err().field, Field::Name);
        assert_eq!(material_name(" ").unwrap_err().field.tab(3), 3);
        assert!(property(1, Mode::User, "0.01", &"가".repeat(512)).is_ok());
        assert_eq!(property(1, Mode::User, "0.01", &"가".repeat(513)).unwrap_err().field, Field::Reason(1));
    }
}
