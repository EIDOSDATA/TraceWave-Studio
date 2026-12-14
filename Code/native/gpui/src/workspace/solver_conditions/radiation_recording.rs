//! @brief 저장한 NF2FF 조건과 실제 폐곡면의 기록 영역을 표시한다.

use super::{AXES, Workspace, control, label, rows, section_title, shown, table_with_spans};
use gpui::{Context, Div, div, prelude::*};
use serde_json::Value;

/// @brief 생략한 거리에는 네이티브 자동 배치 방식을 표시한다.
pub(super) fn saved(request: &Value, edit: Option<&super::FocusTarget>, cx: &mut Context<Workspace>) -> Div
{
    let pane = div().flex().flex_col().gap_2().child(section_title("NF2FF 방사 기록"))
        .when_some(edit, |pane, focus|
        {
            let button = control("solver-radiation-edit", "새 방사 기록 조건 편집", 45)
                .on_click(cx.listener(|view, _, window, cx| view.open_radiation_draft(window, cx)));
            pane.child(div().flex().child(focus.track(button)))
        });
    if !request.is_object()
    {
        return pane.child(label("solver-radiation-unset", "저장된 방사 기록이 없습니다.".to_owned()));
    }
    let items = [
        ("frequency", "기록 주파수", frequencies(&request["frequency_hz"])),
        ("theta", "극각 θ 간격", shown(&request["theta_step_deg"], "°")),
        ("phi", "방위각 φ 간격", shown(&request["phi_step_deg"], "°")),
        ("clearance", "기판과 폐곡면 사이 거리", request.get("box_clearance_mm").map_or_else(|| "자동 배치".to_owned(),
            |value| shown(value, "mm"))),
    ];
    let data = items.into_iter().map(|(id, title, value)| (format!("solver-radiation-{id}"), vec![title.to_owned(), value])).collect();
    pane.child(table_with_spans("solver-radiation-saved", "저장 NF2FF 조건", &["기록 항목", "저장 값"], &[2, 3], data))
}

/// @brief 네이티브 준비가 확정한 각도 표본과 폐곡면의 기판·PML 간격을 표시한다.
pub(super) fn calculated(recording: &Value) -> Div
{
    let angles = [("theta_deg", "theta", "극각 θ"), ("phi_deg", "phi", "방위각 φ")].into_iter().map(|(key, id, title)|
    {
        let values = rows(&recording[key]);
        let first = values.first().map_or_else(|| "미정".to_owned(), |value| shown(value, "°"));
        let last = values.last().map_or_else(|| "미정".to_owned(), |value| shown(value, "°"));
        (format!("solver-radiation-samples-{id}"), vec![title.to_owned(), first, last, values.len().to_string()])
    }).collect();
    let explicit = recording.get("box_clearance_request_mm").is_some();
    let axes = AXES.into_iter().enumerate().map(|(index, (_, axis))| {
        let mut values = vec![axis.to_owned(), shown(&recording["start_mm"][index], ""), shown(&recording["stop_mm"][index], "")];
        if explicit
        {
            values.push(pair(&recording["actual_clearance_mm"][index]));
            values.push(pair(&recording["pml_clearance_mm"][index]));
        }
        (format!("solver-radiation-box-{axis}"), values)
    }).collect();
    let headers = ["축", "시작", "끝", "기판 간격 (최소면, 최대면)", "PML 간격 (최소면, 최대면)"];
    let columns = if explicit { 5 } else { 3 };
    let center = rows(&recording["center_m"]).iter().map(|value| shown(value, "")).collect::<Vec<_>>().join(", ");
    div().flex().flex_col().gap_2()
        .child(label("solver-radiation-actual-frequency", format!("실제 기록 주파수 {}", frequencies(&recording["frequency_hz"]))))
        .child(label("solver-radiation-center", format!("위상 중심 ({center}) m")))
        .child(label("solver-radiation-pml-separation", format!("PML과 최소 이격 {}",
            shown(&recording["pml_separation_cells"], "셀"))))
        .child(table_with_spans("solver-radiation-angle-samples", "NF2FF 각도 표본",
            &["각도", "첫 표본", "끝 표본", "표본 수"], &[1, 2, 2, 2], angles))
        .child(table_with_spans("solver-radiation-calculated", "NF2FF 폐곡면 좌표와 간격 (mm)",
            &headers[..columns], &[1, 2, 2, 4, 4][..columns], axes))
}

pub(super) fn frequencies(value: &Value) -> String
{
    rows(value).iter().map(|value| shown(value, "Hz")).collect::<Vec<_>>().join(", ")
}

fn pair(value: &Value) -> String
{
    format!("{}, {}", shown(&value[0], ""), shown(&value[1], ""))
}
