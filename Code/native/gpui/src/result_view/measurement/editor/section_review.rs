//! @brief 시료·교정 입력의 이동 초점과 검토 시점의 미정 조건을 표시한다.

use gpui::{Context, Div, Role, Window, div, prelude::*};
use serde_json::Value;

use super::{Draft, Review, array, focus, status, submitted_quantity};
use crate::result_view::table_with_spans;
use crate::workspace::{Workspace, control, section_title};

#[derive(Clone, Copy)]
enum Section
{
    Specimen,
    Calibration,
    Ports,
    Attachments,
    Review,
}

/// @brief 긴 시료·교정 초안에서 각 편집 영역과 검토 동작의 실제 초점으로 이동한다.
pub(super) fn navigation(draft: &Draft, cx: &mut Context<Workspace>) -> Div
{
    let review = if draft.is_import() { "가져오기 검토로 이동" } else { "기록 검토로 이동" };
    let mut sections = vec![
        (Section::Specimen,"measurement-jump-specimen","시료와 측정 입력"),
        (Section::Calibration,"measurement-jump-calibration","교정과 기준면 입력"),
    ];
    if draft.calibration_ports.first_focus().is_some()
    {
        sections.push((Section::Ports,"measurement-jump-ports","급전과 기준면 대조"));
    }
    sections.push((Section::Attachments,"measurement-jump-attachments","첨부 원문 선택"));
    sections.push((Section::Review,"measurement-jump-review",review));
    let classification = match draft.classification.as_str()
    {
        "synthetic_fixture" => "합성 검증 자료",
        "measurement" => "사용자 제출 측정",
        _ => "분류 미정",
    };
    div().flex().flex_col().gap_2()
        .child(status("measurement-calibration-scope",format!(
            "{classification} · 실측 판정 보류. 미정 조건도 기록할 수 있습니다. 포트 연장과 지그 제거는 별도 처리입니다.")))
        .child(div().id("measurement-editor-navigation").accessibility_id("measurement-editor-navigation")
        .role(Role::Group).aria_label("시료와 교정 입력 위치").flex().flex_wrap().gap_2()
        .children(sections.into_iter().enumerate().map(|(index,(section,id,title))| {
            super::super::navigation::trigger(control(id,title,65+index as isize),cx,move |workspace,window,cx|
            {
                jump(workspace,section,window,cx);
            })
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
            Section::Ports => draft.calibration_ports.first_focus(),
            Section::Attachments => Some(draft.attachments.focus_for("calibration")),
            Section::Review => Some(draft.review_focus.clone()),
        }
    }).flatten();
    focus(next,window,cx);
}

/// @brief 양 끝의 제출 문자열과 개별 단위를 살리고 내부 Hz 값은 별도로 표시한다.
pub(super) fn range(source: &Value, review: &Review, values: &[Value]) -> String
{
    let key = "calibration.frequency_range_hz";
    let changes = &review.input["parameters"]["changes"]["quantities"];
    let input = changes.get(key).unwrap_or_else(|| submitted_quantity(source,key));
    let normalized = match values
    {
        [start, stop] => format!("{start}–{stop} Hz"),
        _ => return "교정 대역 미정".to_owned(),
    };
    match (input["start"]["text"].as_str(), input["start"]["unit"].as_str(),
        input["stop"]["text"].as_str(), input["stop"]["unit"].as_str())
    {
        (Some(start),Some(left),Some(stop),Some(right)) =>
        {
            format!("교정 대역 {start} {left}–{stop} {right} · 기록 값 {normalized}")
        }
        _ => format!("교정 대역 {normalized}"),
    }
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

#[cfg(test)]
mod tests
{
    use super::{Review, range};
    use serde_json::{Value, json};

    /// @brief 수정하지 않은 조상 원문과 이번에 명시한 수량 모두 제출 단위와 유효 자릿수를 유지한다.
    #[test]
    fn calibration_band_retains_submitted_text_and_units()
    {
        let source = json!({"quantity_inputs":{"calibration.frequency_range_hz":{
            "start":{"text":"900.00","unit":"MHz"},"stop":{"text":"1.250","unit":"GHz"}
        }}});
        let mut review = Review {input:Value::Null,candidate:Value::Null};
        let hz = [json!(900000000),json!(1250000000)];
        assert_eq!(range(&source,&review,&hz), "교정 대역 900.00 MHz–1.250 GHz · 기록 값 900000000–1250000000 Hz");
        review.input = json!({"parameters":{"changes":{"quantities":{"calibration.frequency_range_hz":{
            "start":{"text":"0.900","unit":"GHz"},"stop":{"text":"1250","unit":"MHz"}
        }}}}});
        assert_eq!(range(&source,&review,&hz), "교정 대역 0.900 GHz–1250 MHz · 기록 값 900000000–1250000000 Hz");
        assert_eq!(range(&source,&review,&[]), "교정 대역 미정");
    }
}
