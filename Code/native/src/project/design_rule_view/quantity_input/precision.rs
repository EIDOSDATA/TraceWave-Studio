//! @brief 검사에서 연 단일 수량의 환산 오차만 줄이고 공개 편집 서술자와 입력 원문을 보존한다.

use super::super::{Value, json, unit_scale, validation::scaled_value};

/// @brief 저장 경로에서 원래 SI 비트를 재현하는 짧은 십진 표기가 있으면 초기값으로 사용한다.
fn shorter(text: &str, saved: f64, scale: f64) -> Option<String>
{
    let value = text.parse::<f64>().ok()?;
    if !value.is_finite() || text.len() < 16
    {
        return None;
    }
    for digits in 0..=15
    {
        let candidate = format!("{value:.digits$e}").parse::<f64>().ok()?.to_string();
        if candidate.len() < text.len()
            && let Ok(si) = scaled_value(&json!(&candidate), scale, "value")
            && si.to_bits() == saved.to_bits()
        {
            return Some(candidate);
        }
    }
    None
}

/// @brief 극단값에서 SI 단위로 대체된 경우도 실제 편집란의 단위를 기준으로 대조한다.
pub(super) fn compact_initial(fields: &mut [Value], prefix: &str, quantity: &Value)
{
    let unit_key = format!("{prefix}unit");
    let value_key = format!("{prefix}value");
    if let Some(saved) = quantity["value_si"].as_f64()
        && let Some(dimension) = quantity["dimension"].as_str()
        && let Some(field) = fields.iter().find(|row| row["key"] == unit_key)
        && let Some(unit) = field["value"].as_str()
        && let Some(scale) = unit_scale(unit, dimension)
        && let Some(input) = fields.iter_mut().find(|row| row["key"] == value_key)
        && let Some(text) = input["value"].as_str()
        && let Some(compact) = shorter(text, saved, scale)
    {
        input["value"] = json!(compact);
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 바로 이웃한 SI 값까지 같은 정수로 반올림하지 않는다.
    #[test]
    fn only_exact_si_round_trips_can_drop_digits()
    {
        let saved = 0.00025_f64;
        assert_eq!(shorter("250.00000000000003", saved, 1e-6).as_deref(), Some("250"));
        assert_eq!(shorter("250.00000000000006", saved.next_up(), 1e-6), None);
        assert_eq!(shorter("0.30000000000000004", 0.30000000000000004, 1.0), None);
        for text in ["", "0.00", "8.0", "1e-30", "250"]
        {
            assert_eq!(shorter(text, saved, 1e-6), None);
        }
    }
}
