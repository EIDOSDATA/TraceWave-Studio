//! @brief 시료·교정 입력의 이동 초점과 검토 시점의 미정 조건을 표시한다.

use gpui::{Context, Div, Role, Window, div, prelude::*};
use serde_json::Value;

use super::{array, focus};
use crate::result_view::table_with_spans;
use crate::workspace::{Workspace, control, section_title};

#[derive(Clone, Copy)]
enum Section
{
    Specimen,
    Calibration,
    Attachments,
    Review,
}

/// @brief 긴 시료·교정 초안에서 각 편집 영역과 검토 동작의 실제 초점으로 이동한다.
pub(super) fn navigation(import: bool, cx: &mut Context<Workspace>) -> Div
{
    let review = if import { "가져오기 검토로 이동" } else { "기록 검토로 이동" };
    let sections = [
        (Section::Specimen,"measurement-jump-specimen","시료와 측정 입력"),
        (Section::Calibration,"measurement-jump-calibration","교정과 기준면 입력"),
        (Section::Attachments,"measurement-jump-attachments","첨부 원문 선택"),
        (Section::Review,"measurement-jump-review",review),
    ];
    div().child(div().id("measurement-editor-navigation").accessibility_id("measurement-editor-navigation")
        .role(Role::Group).aria_label("시료와 교정 입력 위치").flex().flex_wrap().gap_2()
        .children(sections.into_iter().enumerate().map(|(index,(section,id,title))| {
            control(id,title,66+index as isize).on_click(cx.listener(move |workspace,_,window,cx| {
                jump(workspace,section,window,cx);
            }))
        })))
}

fn jump(workspace: &mut Workspace, section: Section, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,_| {
        let draft = view.measurement.editor.as_ref()?;
        match section
        {
            Section::Specimen => draft.text_inputs.first().map(|input| input.handle(cx)),
            Section::Calibration => draft.text_inputs.get(4).map(|input| input.handle(cx)),
            Section::Attachments => Some(draft.attachments.focus_for("calibration")),
            Section::Review => Some(draft.review_focus.clone()),
        }
    }).flatten();
    focus(next,window,cx);
}

/// @brief 검토 후보에 기록된 값과 근거가 비어 있는 조건을 사용자가 함께 확인하게 한다.
pub(super) fn record(record: &Value) -> Div
{
    let leaf = |group: &str, key: &str| {
        record[group][key]["value"].as_str().filter(|value| !value.trim().is_empty()).unwrap_or("미정")
    };
    let planes = array(&record["calibration"]["reference_planes"]["value"]).iter().filter_map(|plane| {
        plane["reference_plane"].as_str().filter(|name| !name.is_empty())
    }).collect::<Vec<_>>();
    let repeats = record["acquisition"]["averages"]["value"].as_u64().map_or_else(
        || "미정".to_owned(), |count| format!("{count}회"));
    let uncertainties = array(&record["uncertainty"]).len();
    let attachments = array(&record["attachments"]);
    let count = |role: &str| attachments.iter().filter(|entry| entry["role"] == role).count();
    let values = [
        ("specimen","시료 식별",leaf("specimen","identifier").to_owned()),
        ("build","제작 개정 / 조립 개정",format!("{} / {}",leaf("specimen","fabrication_revision"),leaf("specimen","assembly_revision"))),
        ("time","측정 일시",leaf("acquisition","measured_at").to_owned()),
        ("method","교정 방식",leaf("calibration","method").to_owned()),
        ("planes","교정 기준면",if planes.is_empty() { "미정".to_owned() } else { planes.join(" · ") }),
        ("fixture","케이블·지그·급전 실장",leaf("fixture","mounting_notes").to_owned()),
        ("pose","측정 환경과 자세",leaf("environment","pose").to_owned()),
        ("uncertainty","불확도 / 평균 횟수",format!("{} / {repeats}",
            if uncertainties == 0 { "미정".to_owned() } else { format!("{uncertainties}건") })),
        ("attachments","원문 첨부",format!("교정 {}건 · 시료 {}건 · 환경 {}건",count("calibration"),count("specimen"),count("environment"))),
    ];
    let rows = values.into_iter().map(|(id,label,value)| (format!("measurement-review-condition-{id}"),vec![label.to_owned(),value]))
        .collect();
    div().flex().flex_col().gap_2()
        .child(section_title("검토한 시료와 교정"))
        .child(table_with_spans("measurement-review-conditions","검토한 시료와 교정",&["조건","기록 값"],&[2,3],rows))
}
