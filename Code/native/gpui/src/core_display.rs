//! @brief 코어의 고정 문구만 표시 단계에서 바꾸고 원문과 편집값은 보존한다.

use tracewave_core::{Error, LengthDisplayUnit};

pub(crate) mod attachment;
pub(crate) mod pcb;
mod messages;
#[cfg(test)]
mod tests;

pub(crate) use messages::message;

/// @brief 결과 목록과 종료 기록에서 검증 사례의 원래 격자와 실행 단계를 같은 이름으로 읽는다.
pub(crate) fn rf_stage(origin: &tracewave_core::DesktopRfSource) -> String
{
    reference_step(origin.grid_mm, &origin.phase)
}

/// @brief 단독 참조와 등록 캠페인은 격자 단위 및 단계 이름을 공유한다.
pub(crate) fn reference_stage(origin: &tracewave_core::DesktopReferenceSource) -> String
{
    reference_step(origin.grid_mm, &origin.phase)
}

/// @brief 작업표와 도크에서 접수 정보를 같은 형식으로 읽는다.
pub(crate) fn reference_step(grid_mm: f64, phase: &str) -> String
{
    format!("{grid_mm} mm · {}", reference_phase(phase))
}

/// @brief 검색 기준과 화면에 표시한 단계를 같은 용어로 맞춘다.
pub(crate) fn reference_phase(phase: &str) -> &'static str
{
    match phase
    {
        "plan" => "계획",
        "prepare" => "준비",
        "solve" => "해석",
        "postprocess" => "재후처리",
        _ => "단계 미확인",
    }
}

/// @brief 소수 여섯 자리로 다른 위치가 되면 원래 좌표로 다시 읽을 수 있는 자릿수까지 표시한다.
pub(crate) fn coordinate_text(value: f64) -> String
{
    let fixed = format!("{value:.6}");
    if fixed.parse::<f64>() == Ok(value)
    {
        return fixed;
    }
    value.to_string()
}

/// @brief 도면 요약과 속성에 같은 길이를 표시한다. 단위 환산의 부동소수점 오차만 허용한다.
pub(crate) fn drawing_length(value: f64, minimum_places: usize) -> String
{
    let tolerance = 2. * f64::EPSILON * value.abs();
    for places in minimum_places..=12
    {
        let shown = format!("{value:.places$}");
        if shown.parse::<f64>().is_ok_and(|parsed| (parsed - value).abs() <= tolerance)
        {
            return shown;
        }
    }
    value.to_string()
}

/// @brief 표시 단위의 기호와 읽는 이름을 분리하고 파일과 접근성 ID에는 저장 기호를 쓴다.
pub(crate) fn unit_caption(unit: LengthDisplayUnit) -> (&'static str, &'static str)
{
    match unit
    {
        LengthDisplayUnit::Millimeter => ("mm", "밀리미터"),
        LengthDisplayUnit::Micrometer => ("µm", "마이크로미터"),
        LengthDisplayUnit::Meter => ("m", "미터"),
    }
}

/// @brief 필드 키 또는 제조사 형식과 원래 표제가 모두 일치할 때만 화면과 접근성 이름에 적용한다.
/// @details 저장 이름과 선택지의 값, 사용자 입력, 자료의 출처나 개정 문자열에는 사용하지 않는다.
pub(crate) fn caption<'a>(key: &str, original: &'a str) -> &'a str
{
    match (key, original)
    {
        ("fabrication_mounting", "제작 / 급전 실장 조건") => "제작 및 급전 실장 조건",
        ("measurement_calibration", "측정 / 교정 조건") => "측정 및 교정 조건",
        ("source_refs", "원래 출처/변경 사유") => "원래 출처와 변경 사유",
        ("version", "자료/프로젝트 규칙 버전") => "자료 및 프로젝트 규칙 버전",
        ("rfad.exchange.cam/0.1", "Gerber / XNC / Job") => "Gerber · XNC · Job",
        ("vendor_renesas_ifa", "Renesas 전폭 IFA / 2.4 GHz") => pcb::format_label(key),
        ("vendor_renesas_ifa_v1", "Renesas 축소 IFA 1 / 2.4 GHz") => pcb::format_label(key),
        ("vendor_renesas_ifa_v2", "Renesas 축소 IFA 2 / 2.4 GHz") => pcb::format_label(key),
        ("vendor_renesas_ifa_ss", "Renesas 단층 IFA / 2.4 GHz") => pcb::format_label(key),
        ("vendor_renesas_zor", "Renesas ZOR / 2.4 GHz") => pcb::format_label(key),
        ("vendor_ti_cc2511", "TI CC2511 USB IFA / 2.4 GHz") => pcb::format_label(key),
        ("vendor_ti_cc2511", "CC2511 USB 참조 설계 ZIP 또는 IFA_USB.spl을 선택하세요. X/Y는 도체 경계 왼쪽 아래 기준입니다.") =>
            "CC2511 USB 참조 설계 ZIP 또는 IFA_USB.spl을 선택하세요. X와 Y는 도체 경계 왼쪽 아래 기준입니다.",
        ("vendor_ti_cc25xx_dipole", "TI CC25xx 접힌 다이폴 / 2.4 GHz") => pcb::format_label(key),
        ("vendor_ti_cc25xx_dipole", "CC25xxEM 참조 설계 ZIP 또는 CC25xx_Folded_Dipole.spl을 선택하세요. X/Y는 도체 경계 왼쪽 아래 기준입니다.") =>
            "CC25xxEM 참조 설계 ZIP 또는 CC25xx_Folded_Dipole.spl을 선택하세요. X와 Y는 도체 경계 왼쪽 아래 기준입니다.",
        ("vendor_qorvo_wb003", "Qorvo WB003 Mini-Hoe / UWB") => pcb::format_label(key),
        ("start.0.value", "시작점 / x 값") => "시작점 X 값",
        ("start.1.value", "시작점 / y 값") => "시작점 Y 값",
        ("end.0.value", "끝점 / x 값") => "끝점 X 값",
        ("end.1.value", "끝점 / y 값") => "끝점 Y 값",
        ("center.0.value", "중심 / x 값") => "중심 X 값",
        ("center.1.value", "중심 / y 값") => "중심 Y 값",
        ("size.0.value", "패드 치수 / x 값") => "패드 치수 X 값",
        ("size.1.value", "패드 치수 / y 값") => "패드 치수 Y 값",
        _ => original,
    }
}

/// @brief 형식이 확인된 코어 오류의 고정 설명만 바꾼다. 오류 코드와 필드 경로는 기존 표시 방식을 유지한다.
pub(crate) fn error(source: &Error) -> String
{
    match source
    {
        Error::FieldContext { cause, .. } => error(cause),
        Error::Io(_) | Error::Json(_) | Error::TemplateBlocked(_) => source.to_string(),
        Error::Diagnostic { code, message: original, .. } => format!("{code} {}", message(original)),
        _ =>
        {
            let original = source.to_string();
            if let Some((code, text)) = original.split_once(' ')
            {
                let display = message(text);
                if display != text
                {
                    return format!("{code} {display}");
                }
            }
            original
        }
    }
}
