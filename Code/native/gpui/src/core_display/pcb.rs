//! @brief 원문 선택과 전송 기록에 동일한 PCB 형식 이름을 사용한다.

/// @brief 파일 선택 화면의 순서를 유지한다.
pub(crate) const FORMATS: &[(&str, &str)] = &[
    ("kicad_pcb", "KiCad 보드"),
    ("kicad_mod", "KiCad 풋프린트"),
    ("gerber_x2", "Gerber X2"),
    ("gerber_job", "Gerber Job"),
    ("xnc", "XNC 드릴"),
    ("ipc2581_revc", "IPC-2581C"),
    ("odbpp_zip", "ODB++ ZIP"),
];

/// @brief 보존한 코드와 원본 파일 이름을 수정하지 않고 제조사 예제도 구분한다.
pub(crate) fn format_label(key: &str) -> &'static str
{
    match key
    {
        "vendor_renesas_ifa" => "Renesas 전폭 IFA · 2.4 GHz",
        "vendor_renesas_ifa_v1" => "Renesas 축소 IFA 1 · 2.4 GHz",
        "vendor_renesas_ifa_v2" => "Renesas 축소 IFA 2 · 2.4 GHz",
        "vendor_renesas_ifa_ss" => "Renesas 단층 IFA · 2.4 GHz",
        "vendor_renesas_zor" => "Renesas ZOR · 2.4 GHz",
        "vendor_ti_cc2511" => "TI CC2511 USB IFA · 2.4 GHz",
        "vendor_ti_cc25xx_dipole" => "TI CC25xx 접힌 다이폴 · 2.4 GHz",
        "vendor_qorvo_wb003" => "Qorvo WB003 Mini-Hoe · UWB",
        _ => FORMATS.iter().find(|(code, _)| *code == key).map_or("기타 형식", |(_, title)| *title),
    }
}
