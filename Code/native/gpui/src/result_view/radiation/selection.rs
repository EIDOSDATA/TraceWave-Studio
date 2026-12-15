//! @brief 원문 식별자, 주파수와 각도 격자가 같은 직접 표본만 표시·복사·내보내기에 전달한다.

use super::{RadiationView, ResultView, Tab, Value, array, json};
use crate::result_view::workbench::same_result;

/// @brief 표시용 보간점이나 예전 결과의 표가 실제 각도로 복사되지 않게 한다.
pub(super) fn same_page(detail: &Value, page: &Value, frequency: usize, theta: usize, phi: usize) -> bool
{
    let count = array(&page["phi_deg"]).len();
    same_result(detail, page)
        && page["snapshot"]["revision_id"].is_string()
        && page["snapshot"]["revision_id"] == detail["source_revision"]["id"]
        && page["frequency_index"].as_u64() == Some(frequency as u64)
        && page["frequency_hz"][frequency].is_number()
        && page["theta_offset"].as_u64() == Some(theta as u64)
        && page["theta_deg"][0].is_number()
        && page["phi_deg"][phi].is_number()
        && page["interpolation"] == "none"
        && ["e_theta", "e_phi", "polarization"].iter().all(|name| array(&page[*name][0]).len() == count)
}

/// @brief 좌우 이동은 방위각만 바꾸고 상하 이동은 현재 방위각에서 다음 극각을 선택한다.
pub(in crate::result_view) fn shifted(current: [usize; 2], size: [usize; 2], key: &str) -> Option<[usize; 2]>
{
    let [theta, phi] = current;
    let [rows, columns] = size;
    if theta >= rows || phi >= columns
    {
        return None;
    }
    match key
    {
        "left" => Some([theta, phi.saturating_sub(1)]),
        "right" => Some([theta, (phi + 1).min(columns - 1)]),
        "up" => Some([theta.saturating_sub(1), phi]),
        "down" => Some([(theta + 1).min(rows - 1), phi]),
        "home" => Some([theta, 0]),
        "end" => Some([theta, columns - 1]),
        _ => None,
    }
}

/// @brief 편파의 종류와 상대 위상이 미정인 이유를 수치와 구분한다.
pub(super) fn state(polar: &Value) -> String
{
    let kind = match polar["axial_ratio_state"].as_str()
    {
        Some("circular") => "원편파",
        Some("elliptical") => "타원편파",
        Some("infinite_linear") => "선편파 · 축비 무한대",
        Some("undefined_zero_field") => "영 전계 · 편파 미정",
        Some("overflow") => "축비 표현 범위 초과",
        _ => "편파 미기록",
    };
    let phase = match polar["relative_phase_state"].as_str()
    {
        Some("defined") => "상대 위상 기록",
        Some("undefined_zero_component") => "영 성분 · 상대 위상 미정",
        _ => "상대 위상 미기록",
    };
    format!("{kind} · {phase}")
}

/// @brief 화면의 반올림 수치를 쓰지 않고 기존 선택 표본 JSON의 필드와 원래 정밀도를 유지한다.
pub(super) fn sample(page: &Value, frequency: usize, index: usize) -> Value
{
    json!(
    {
        "source": page["source"],
        "pin": page["pin"],
        "frequency_hz": page["frequency_hz"][frequency],
        "theta_deg": page["theta_deg"][0],
        "phi_deg": page["phi_deg"][index],
        "electric_field_unit": page["electric_field_unit"],
        "e_theta_ri": page["e_theta"][0][index],
        "e_phi_ri": page["e_phi"][0][index],
        "polarization": page["polarization"][0][index],
        "polarization_convention": page["polarization_convention"],
        "status": page["status"]
    })
}

impl RadiationView
{
    /// @brief 출력할 θ와 주파수는 화면에 표시한 원본 및 전력 관측 행과 같아야 한다.
    pub(in crate::result_view) fn current(&self, view: &ResultView) -> bool
    {
        view.tab == Tab::Polarization && self.error.is_none()
            && same_result(&view.detail, &view.metrics)
            && same_page(&view.detail, &self.page, view.frequency, self.theta, self.selected_phi)
            && self.page["frequency_hz"][view.frequency].as_f64()
                == view.metrics["rows"][view.frequency]["frequency_hz"].as_f64()
    }
}
