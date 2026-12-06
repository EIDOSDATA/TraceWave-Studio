//! @brief 저장한 전기장·자기장 기록 범위와 실제 계산 격자의 기록 위치를 조회한다.

use super::{AXES, MeshPreview, Section, Workspace, control, label, rows, section_title, shown, table_with_spans, text};
use gpui::{Context, Div, FocusHandle, div, prelude::*};
use serde_json::Value;

/// @brief 공개 기록 설정의 미정 여부와 사용자가 지정한 법선·축 범위를 표시한다.
pub(super) fn saved(probe: &Value, preview: Option<&MeshPreview>, edit: Option<&FocusHandle>, cx: &mut Context<Workspace>) -> Div
{
    let pane = div().flex().flex_col().gap_2().child(section_title("필드 기록"))
        .when_some(edit, |pane, focus| pane.child(div().flex()
            .child(control("solver-field-edit", "새 필드 기록 조건 편집", 44).track_focus(focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_field_draft(window, cx))))));
    if !probe.is_object()
    {
        return pane.child(label("solver-field-unset", "저장된 필드 기록이 없습니다.".to_owned()));
    }
    let axes = AXES.map(|(key, title)| (title, &probe[format!("{key}_mm")]));
    let region = axes.iter().find_map(|(title, value)| value.is_number().then_some(*title))
        .map_or_else(|| "체적".to_owned(), |axis| format!("{axis}축 법선 단면"));
    let magnetic = match probe["magnetic"].as_bool()
    {
        Some(true) => "기록",
        Some(false) => "기록 안 함",
        None => "미정",
    };
    let mut data = vec![
        ("solver-field-shape".to_owned(), vec!["기록 영역".to_owned(), region]),
        ("solver-field-frequency".to_owned(), vec!["기록 주파수".to_owned(), shown(&probe["frequency_hz"], "Hz")]),
        ("solver-field-magnetic".to_owned(), vec!["자기장 H".to_owned(), magnetic.to_owned()]),
    ];
    data.extend(axes.into_iter().map(|(axis, value)| {
        let limit = if value.is_array() { format!("{}~{}", shown(&value[0], ""), shown(&value[1], "mm")) }
            else { shown(value, "mm") };
        (format!("solver-field-axis-{axis}"), vec![format!("{axis}축"), limit])
    }));
    pane.child(table_with_spans("solver-field-saved", "저장 필드 기록 조건", &["기록 항목", "저장 값"], &[2, 3], data))
        .child(div().flex().child(control("solver-field-preview-open", "필드 기록 미리보기", 45)
            .on_click(cx.listener(|view, _, _, cx| view.start_solver_mesh_preview(cx)))))
        .when_some(preview, |pane, preview| pane.child(preview.render(Section::Output, cx)))
}

/// @brief 같은 공용 미리보기에서 확정한 전기장 격자와 자기장 쌍대 격자의 실제 위치를 읽는다.
pub(super) fn calculated(report: &Value) -> Div
{
    let recording = &report["field_recording"];
    let pane = div().flex().flex_col().gap_2()
        .child(label("solver-field-preview-revision", format!("미리보기 개정 {}", text(&report["revision_id"]))));
    if !recording.is_object()
    {
        return pane.child(label("solver-field-preview-empty", "계산된 필드 기록이 없습니다.".to_owned()));
    }
    let fields = [("E", recording), ("H", &recording["magnetic"])];
    let data = fields.into_iter().filter(|(_, field)| field.is_object()).map(|(field, record)| {
        let position = |key: &str| rows(&record[key]).iter().map(|value| shown(value, "")).collect::<Vec<_>>().join(", ");
        (format!("solver-field-calculated-{field}"), vec![
            field.to_owned(), position("start_mm"), position("stop_mm"),
            shown(&record["frequency_hz"][0], "Hz"), shown(&record["point_count"], ""),
        ])
    }).collect();
    pane.child(table_with_spans("solver-field-calculated", "전기장·자기장 실제 기록 좌표",
        &["필드", "시작 XYZ (mm)", "끝 XYZ (mm)", "주파수", "격자점"], &[1, 3, 3, 2, 1], data))
}
