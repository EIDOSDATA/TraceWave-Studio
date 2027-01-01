//! @brief 선택 표본의 반사계수와 정규값, 실제 단위 및 표본별 기록 상태를 구분한다.

use super::{array, chart::chart_point, pair};
use crate::result_view::{network::{impedance, sample_state, scalar}, status, table_with_cells};
use gpui::{Div, Stateful, div, prelude::*, rems};
use serde_json::Value;

/// @brief 구동점의 실수와 허수 성분은 코어가 환산한 유한한 쌍에서만 표시한다.
pub(super) fn marker_table(
    sample: &Value, admittance: bool, index: usize, total: usize, compact: bool,
) -> (Stateful<Div>, Div)
{
    let (unit, title, physical, p_state, normalized, n_state) = if admittance
    {
        ("S", "구동점 어드미턴스", "input_admittance_siemens_ri", "admittance_state",
            "normalized_admittance_ri", "normalized_admittance_state")
    }
    else
    {
        ("Ω", "구동점 임피던스", "input_impedance_ohm_ri", "impedance_state",
            "normalized_impedance_ri", "normalized_impedance_state")
    };
    let region = match sample["passivity_region"].as_str()
    {
        Some("active_region") => "|Γ| > 1",
        Some("unit_circle") => "|Γ| = 1",
        Some("inside_unit_circle") => "|Γ| < 1",
        _ => "단위원 상태 미정",
    };
    let termination = if array(&sample["reasons"]).iter().any(|reason| reason == "real_positive_z0_required")
    {
        "포트별 기준 임피던스를 확인할 수 없어 정합 구동점이 미정입니다."
    }
    else
    {
        "다른 포트는 기록된 기준 임피던스로 정합한 상태입니다."
    };
    let caption = format!("{region} · {}", sample_state(&sample["status"]));
    let origin = match sample["origin"].as_str()
    {
        Some("computed") => "계산 표본",
        Some("measured") => "측정 표본",
        Some("imported") => "가져온 표본",
        Some("interpolated") => "보간 표본",
        Some("derived") => "파생 표본",
        Some("synthetic") => "합성 표본",
        _ => "출처 미정",
    };
    let mut rows = vec![
        ("smith-marker-index", "마커", format!("M1 · {}번 · 총 {total}개", index + 1)),
        ("smith-marker-frequency", "주파수", frequency(sample)),
        ("smith-marker-reference", "기준 Z0", impedance(&sample["z0_ohm"])),
        ("smith-marker-gamma", "반사계수 Γ", gamma(sample)),
        ("smith-marker-normalized", "정규화 구동점", complex(&sample[normalized], "무차원", &sample[n_state])),
        ("smith-marker-physical", title, complex(&sample[physical], unit, &sample[p_state])),
    ];
    if let Some([real, imaginary]) = pair(&sample[physical])
    {
        let (real_title, imaginary_title) = if admittance
        {
            ("컨덕턴스", "서셉턴스")
        }
        else
        {
            ("저항", "리액턴스")
        };
        rows.push(("smith-marker-real", real_title, format!("{} {unit}", scalar(real))));
        rows.push(("smith-marker-imaginary", imaginary_title, signed(imaginary, unit)));
    }
    rows.push(("smith-marker-origin", "자료", origin.to_owned()));
    let rows = rows.into_iter().map(|(id, label, value)| (id.to_owned(), vec![label.to_owned(), value])).collect();
    // 공통 표의 위아래 4/16 rem 여백 중 3/16만 줄여 글자 크기와 열 비율은 유지한다.
    let table = table_with_cells("smith-marker-table", "Smith 기록 표본", &["항목", "선택 값"], &[2, 3], rows,
        |_, row| row, |_, _, cell| cell.when(compact, |cell| cell.my(rems(-3. / 16.))))
        .when(compact, |table| table.line_height(rems(17. / 16.)));
    let notes = div().flex().flex_col().gap_2()
        .child(status("smith-marker-state", caption))
        .when(sample["smith_valid"] == true && chart_point(sample).is_none(), |panel|
        {
            panel.child(status("smith-marker-off-chart", "반사계수가 그림 범위 밖입니다.".to_owned()))
        })
        .children(array(&sample["reasons"]).iter().enumerate().filter_map(|(index, explanation)|
        {
            let reason = match explanation.as_str()?
            {
                "wave_definition_unknown" => "기록의 파동 정의 미정",
                "phasor_convention_unknown" => "기록의 복소 위상 규약 미정",
                "port_mode_unsupported" => "기록 포트 모드 미지원",
                "current_orientation_unknown" => "포트 전류 방향 미정",
                "real_positive_z0_required" => "모든 포트에 양의 실수 기준 임피던스 필요",
                "masked_sample" => "해당 표본의 유효값 미기록",
                "nonfinite_projection" => "구동점 환산값이 숫자 범위를 초과했습니다.",
                _ => return None,
            };
            Some(status(format!("smith-reason-{index}"), reason.to_owned()))
        }))
        .child(status("smith-termination", termination.to_owned()));
    (table, notes)
}

/// @brief 주파수 미기록과 실제 0 Hz 표본을 구별한다.
pub(super) fn frequency(sample: &Value) -> String
{
    sample["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(), |hz| format!("{:.9} GHz", hz / 1e9))
}

/// @brief 마스크로 제외한 원래 데이터가 남아 있더라도 선택 가능한 반사계수로 표시하지 않는다.
pub(super) fn gamma(sample: &Value) -> String
{
    if array(&sample["reasons"]).iter().any(|reason| reason == "masked_sample")
    {
        return "미기록".to_owned();
    }
    complex(&sample["gamma_ri"], "무차원", &Value::Null)
}

/// @brief 정규화 격자를 바꿔도 실제 성분의 부호를 그대로 표시한다.
fn sign(number: f64) -> &'static str
{
    if number.is_sign_negative()
    {
        return "−";
    }
    "+"
}

/// @brief 리액턴스와 서셉턴스의 부호와 표시 단위를 함께 제공한다.
pub(super) fn signed(number: f64, unit: &str) -> String
{
    format!("{}{} {unit}", sign(number), scalar(number.abs()))
}

/// @brief 실제 단위와 정규값 각각에서 정확한 극점과 표현 범위 초과, 미기록을 구별한다.
pub(super) fn complex(value: &Value, unit: &str, state: &Value) -> String
{
    if let Some([real, imaginary]) = pair(value)
    {
        let sign = sign(imaginary);
        return format!("{} {sign} {}j {unit}", scalar(real), scalar(imaginary.abs()));
    }
    match state.as_str()
    {
        Some("infinite") => "∞ · 극점".to_owned(),
        Some("nonfinite") => "표현 범위 초과".to_owned(),
        _ => "미정".to_owned(),
    }
}
