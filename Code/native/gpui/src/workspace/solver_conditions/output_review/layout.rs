//! @brief 종료 기준과 저장한 출력 요청을 나란히 놓고 상세값은 같은 요청 아래에 둔다.

use super::{Div, FontWeight, MeshPreview, ReviewFocus, Section, Value, Workspace, control, div, label, overview, px,
    rgb, section_title, shown, table_with_spans, time_range, uuid};
use super::super::{condition_card, field_recording, independent_loss, radiation_recording, termination::OutputEdit};
use gpui::{Context, prelude::*};
use uuid::Uuid;

/// @brief 직접 손실 적분을 지원하지 않는 PCB 작업자는 저장 요청의 상세 검토까지만 허용한다.
pub(in crate::workspace::solver_conditions) fn supported(condition: &Value) -> bool
{
    !condition["settings"]["power_balance"].is_object()
}

/// @brief 편집 가능한 요청이 실제 출력을 보장하지 않는다는 점을 조건과 함께 알린다.
pub(super) fn preview_id(settings: &Value) -> &'static str
{
    match (settings["power_balance"].is_object(), settings["field_probe"].is_object(), settings["radiation"].is_object())
    {
        (true, _, _) => "solver-loss-preview-open",
        (false, true, true) => "solver-output-preview-open",
        (false, true, false) => "solver-field-preview-open",
        (false, false, true) => "solver-radiation-preview-open",
        (false, false, false) => "solver-output-budget-open",
    }
}

/// @brief 종료 요청의 원래 수치와 단위를 보존하고 에너지비에 대응하는 감쇠를 따로 계산한다.
pub(super) fn target_ratio(settings: &Value) -> String
{
    let ratio = &settings["end_criterion"];
    if let Some(value) = ratio.as_f64().filter(|value| *value > 0. && *value < 1.)
    {
        return format!("{ratio} · {:.2} dB", 10. * value.log10());
    }
    shown(ratio, "")
}

/// @brief 현재 초안과 저장본, 준비 전의 추정치를 같은 항목에서 섞지 않는다.
pub(in crate::workspace::solver_conditions) fn properties(condition: &Value, preview: Option<&MeshPreview>) -> Div
{
    let settings = &condition["settings"];
    let mut sheet = div().flex().flex_col().gap_2()
        .child(section_title("저장 종료 기준").text_sm().font_weight(FontWeight::SEMIBOLD).pt_2())
        .child(label("solver-output-goal", format!("잔류 에너지 비율 {}", target_ratio(settings))))
        .child(label("solver-output-samples", format!("포트 표본 {}", shown(&settings["frequency_hz"]["count"], "개"))));
    if !supported(condition)
    {
        return sheet.child(label("solver-output-limit", "독립 손실 적분 미지원 · 실행 준비 차단".to_owned())
            .text_color(rgb(0x91251e)));
    }
    if let Some(MeshPreview::Ready { report, .. }) = preview
        && report["mesh"].is_object() && report["execution_estimate"].is_object()
    {
        let estimate = &report["execution_estimate"];
        sheet = sheet.child(section_title("준비 단계 추정").text_sm().font_weight(FontWeight::SEMIBOLD))
            .child(label("solver-output-time-estimate", format!("계산 시간 {}", time_range(estimate))))
            .child(label("solver-output-raw-estimate", format!("원시 출력 {}", shown(&estimate["raw_output_bytes"], "바이트"))));
    }
    sheet
}

/// @brief 종료와 기록 선택의 상단 요약, 한도 경고, 각 요청의 세부 좌표와 실제 작업을 분리한다.
pub(in crate::workspace::solver_conditions) fn condition_output(
    condition: &Value, saved: Option<Uuid>, preview: Option<&MeshPreview>, focus: &ReviewFocus,
    edit: Option<OutputEdit<'_>>, cx: &mut Context<Workspace>,
) -> Div
{
    let settings = &condition["settings"];
    let stop = [
        ("solver-stop-steps", "최대 계산 단계", "max_timesteps"),
        ("solver-stop-energy", "종료 에너지 비율", "end_criterion"),
    ].into_iter().map(|(id, title, key)|
    {
        (id.to_owned(), vec![title.to_owned(), shown(&settings[key], "")])
    }).collect();
    let left = column("종료 조건")
        .child(table_with_spans("solver-stop-values", "저장 종료 조건", &["종료 항목", "저장 값"], &[2, 1], stop))
        .when_some(edit, |panel, edit|
        {
            let button = control("solver-stop-edit", "새 종료 조건 편집", 43)
                .on_click(cx.listener(|view, _, window, cx| view.open_termination_draft(window, cx)));
            panel.child(div().flex().child(edit.termination.track(button)))
        })
        .child(label("solver-output-convergence", "계산 종료와 수렴 검증은 별개입니다. 단계 상한과 에너지 기준 도달을 구분합니다.".to_owned())
            .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)));
    let right = column("기록할 자료").child(overview(settings))
        .child(label("solver-output-recording-note",
            "요청한 자료만 해석에서 기록할 수 있습니다. 미기록 필드는 결과에서 만들지 않습니다.".to_owned()));
    let mut panel = condition_card(condition)
        .child(div().w_full().flex().flex_wrap().gap_3().child(left).child(right))
        .child(label("solver-output-estimate-note",
            "추가 기록은 계산 시간과 저장 공간을 늘릴 수 있습니다. 준비 추정치와 완료 작업의 실제 기록은 별도로 확인하십시오.".to_owned())
            .p_2().bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3)))
        .child(field_recording::saved(&settings["field_probe"], edit.map(|edit| edit.field), cx))
        .child(radiation_recording::saved(&settings["radiation"], edit.map(|edit| edit.radiation), cx))
        .child(independent_loss::saved(settings, edit.map(|edit| edit.loss), cx));
    if edit.is_some()
    {
        panel = panel.child(focus.button(preview_id(settings), cx))
            .when_some(preview, |panel, preview| panel.child(focus.result(preview.render(Section::Output, cx))));
    }
    if let Some(origin) = saved.zip(uuid(&condition["id"]))
    {
        panel = panel.child(focus.history.render((origin.0, Some(origin.1)), Some(settings), cx));
    }
    panel
}

/// @brief 좁은 창에서는 원래 순서대로 다음 행으로 넘긴다.
fn column(name: &'static str) -> Div
{
    div().flex().flex_col().gap_2().min_w(px(234.)).flex_1()
        .child(section_title(name).text_sm().font_weight(FontWeight::SEMIBOLD)
            .px_2().py_1().bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)))
}
