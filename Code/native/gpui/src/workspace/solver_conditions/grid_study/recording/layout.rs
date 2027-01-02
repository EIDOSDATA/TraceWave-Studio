//! @brief 방사와 독립 손실의 입력 선택, 네이티브 지원 범위와 검증 상태를 함께 표시한다.

use super::{Issue, Output, StudyRecording, Workspace, label, section_title};
use super::super::{feedback::Target, navigation::command, table_with_spans};
use crate::preferences::{SystemColors, current, system_colors};
use crate::workspace::{control_frame_base, stroke};
use gpui::{Context, Div, FontWeight, Role, Stateful, canvas, div, point, prelude::*, px, rgb};

/// @brief 작은 창의 긴 방사 입력 아래로 손실 지원 안내와 요청 표가 밀리지 않게 한다.
pub(super) fn render(recording: &StudyRecording, issue: Option<&Issue>, stacked: bool, cx: &mut Context<Workspace>) -> Div
{
    let initial = stacked && !recording.selection.radiation && !recording.selection.loss;
    let details = if stacked && !initial { Some(status(recording, true)) } else { None };
    let columns = div().flex().flex_wrap().items_start().gap_3()
        .child(radiation(recording, issue, initial, cx))
        .child(loss(recording, issue, initial, details, cx));
    div().min_w_0().flex().flex_col().gap_3()
        .when(initial, |page| page.gap_1().child(status(recording, true)))
        .child(columns)
        .when(!stacked, |page| page.child(status(recording, false)))
}

/// @brief 요청과 검증 상태는 한 번만 표시하며 손실 해제 뒤에도 해석기의 지원 범위를 유지한다.
fn status(recording: &StudyRecording, compact: bool) -> Div
{
    let warning = div().flex().flex_col().gap_1().p_2().border_1()
        .when(compact, |warning| warning.p_1())
        .border_color(rgb(0xf2d39c)).bg(rgb(0xfff6e6))
        .when(recording.selection.loss, |warning|
        {
            warning.child(label("grid-study-loss-dependencies",
                "독립 손실 입력에는 방사 기록과 같은 직접 포트 주파수가 필요합니다.".to_owned())
                .text_color(rgb(0x85450b)).font_weight(FontWeight::SEMIBOLD))
        })
        .child(label("grid-study-loss-support",
            "네이티브 지원 범위 · 독립 손실 적분과 관통홀 도금 체적 손실 미지원".to_owned())
            .text_color(rgb(0x85450b)));
    let row = recording.selection.summary().into_iter().map(str::to_owned).collect();
    let summary = table_with_spans("grid-study-recording-summary", "연구 기록 요청과 검증 상태",
        &["원거리장", "독립 손실", "개별 손실 정확도", "제작과 측정"], &[2, 2, 3, 3],
        vec![("grid-study-recording-requests".to_owned(), row)]);
    div().min_w_0().flex().flex_col().gap_3().when(compact, |panel| panel.gap_1())
        .child(warning).child(summary)
}

/// @brief 각 주파수를 독립된 입력란으로 제공하고 각도와 폐곡면 거리의 단위를 유지한다.
fn radiation(recording: &StudyRecording, issue: Option<&Issue>, initial: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let column = column("원거리장 기록", 308., initial)
        .id(format!("grid-study-radiation-{}", recording.controls.request(Output::Radiation)))
        .child(checkbox(recording, Output::Radiation, cx));
    if !recording.selection.radiation
    {
        return column.child(label("grid-study-radiation-hint",
            "기록을 선택하면 대역 내 주파수를 최대 3개까지 지정할 수 있습니다.".to_owned()));
    }
    column.child(field(recording, 0, issue))
        .child(pair(recording, 1, issue))
        .child(pair(recording, 3, issue))
        .child(label("grid-study-radiation-angle-options", "각도 간격 5°, 10°, 15°, 30°".to_owned()))
        .child(field(recording, 5, issue))
}

/// @brief 지원하지 않는 도금 손실을 임의로 선택하거나 누락된 재료 물성을 가정하지 않는다.
fn loss(recording: &StudyRecording, issue: Option<&Issue>, initial: bool, details: Option<Div>,
    cx: &mut Context<Workspace>) -> Stateful<Div>
{
    column("독립 손실 기록", 256., initial)
        .id(format!("grid-study-loss-{}", recording.controls.request(Output::Loss)))
        .child(checkbox(recording, Output::Loss, cx))
        .when(recording.selection.loss, |column| column.child(field(recording, 6, issue)))
        .children(details)
        .child(label("grid-study-loss-frequency", "직접 포트 주파수 · 방사 기록과 같은 주파수".to_owned()))
        .child(label("grid-study-loss-materials", "유전체와 도체의 물성은 프로젝트 원본에서 확인하십시오.".to_owned()))
}

/// @brief 입력 칸의 원래 초점과 접근성 이름을 유지하고 해당 오류만 바로 아래에 붙인다.
fn field(recording: &StudyRecording, index: usize, issue: Option<&Issue>) -> Div
{
    let warning = issue.filter(|problem| problem.target == Target::Recording(index));
    recording.fields[index].render().when_some(warning, |row, problem| row.child(problem.alert()))
}

/// @brief 두 칸 중 긴 안내가 있는 쪽만 아래로 늘리고 입력 칸의 상단을 정렬한다.
fn pair(recording: &StudyRecording, first: usize, issue: Option<&Issue>) -> Div
{
    div().flex().items_start().gap_2().children([first, first + 1].map(|index|
    {
        div().flex_1().min_w_0().child(field(recording, index, issue))
    }))
}

/// @brief 격자 조건과 같은 제목 높이와 열 사이 간격을 적용한다.
fn column(title: &'static str, minimum: f32, initial: bool) -> Div
{
    div().flex_1().min_w(px(minimum)).flex().flex_col().gap_2().text_sm()
        .when(initial, |column| column.gap_1())
        .child(section_title(title).text_sm().font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(0xf4f7fb)).text_color(rgb(0x20344c)).px_2().py_2()
            .when(initial, |heading| heading.py_1()))
}

/// @brief 화면의 체크 표시와 접근성 토글 상태를 같은 선택값에서 만든다.
fn checkbox(recording: &StudyRecording, output: Output, cx: &mut Context<Workspace>) -> Div
{
    let (id, title, index, checked, target) = match output
    {
        Output::Radiation => ("grid-study-radiation-enabled", "NF2FF 원거리장 기록", 42,
            recording.selection.radiation, &recording.radiation_toggle),
        Output::Loss => ("grid-study-loss-enabled", "유전체와 도체 손실 기록", 49,
            recording.selection.loss, &recording.loss_toggle),
    };
    let colors = system_colors(current(cx)).unwrap_or(SystemColors
    {
        background: 0xffffff,
        foreground: 0x20344c,
        selection: 0x1464ce,
        selection_text: 0xffffff,
    });
    let button = control_frame_base(id, title, index).role(Role::CheckBox).aria_toggled(checked.into())
        .flex().items_center().gap_2().border_2().border_color(rgb(colors.background))
        .bg(rgb(colors.background)).text_color(rgb(colors.foreground))
        .hover(move |style| style.border_color(rgb(colors.selection)))
        .focus(move |style| style.border_color(rgb(colors.foreground)))
        .child(checkmark(checked, colors)).child(title);
    let request = recording.controls.request(output);
    target.track(command(button, cx, move |view, window, cx|
    {
        view.toggle_study_recording(output, request, window, cx);
    }))
}

/// @brief 글꼴에 없는 특수문자 대신 선택 테마 색으로 체크 선을 그린다.
fn checkmark(checked: bool, colors: SystemColors) -> Div
{
    let frame = div().size(px(16.)).flex_none().border_1().border_color(rgb(colors.selection)).rounded(px(3.));
    if !checked
    {
        return frame;
    }
    frame.bg(rgb(colors.selection)).child(canvas(|_, _, _| (), move |bounds, _, window, _|
    {
        let vertices = [(2., 7.), (6., 11.), (12., 3.)].into_iter()
            .map(|(x, y)| point(bounds.left() + px(x), bounds.top() + px(y)));
        stroke(window, vertices, px(1.8), rgb(colors.selection_text).into());
    }).size(px(14.)))
}
