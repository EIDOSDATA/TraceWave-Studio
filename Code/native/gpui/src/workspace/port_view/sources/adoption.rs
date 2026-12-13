//! @brief 사용자 편집이 있는 경우에도 해당 필드의 채택 원문과 저장한 값을 각각 표시한다.

use super::{SourcesView, Value, label, rows, section_title, text};
use gpui::{Div, div, prelude::*, rgb};

/// @brief 원문 좌표가 매개변수 참조일 때 임의의 물리 치수로 바꾸지 않는다.
fn coordinates(value: &Value) -> String
{
    let mut parts = Vec::new();
    for index in 0..3
    {
        let entry = &value[index];
        let axis = ["X", "Y", "Z"][index];
        let number = if let Some(parameter) = entry["parameter_id"].as_str()
        {
            format!("매개변수 {parameter}")
        }
        else if let Some(si) = entry["value_si"].as_f64().filter(|_| entry["dimension"] == "length")
        {
            let value = format!("{:.12}", si * 1000.);
            format!("{} mm", value.trim_end_matches('0').trim_end_matches('.'))
        }
        else
        {
            "미정".to_owned()
        };
        parts.push(format!("{axis} {number}"));
    }
    parts.join(" · ")
}

/// @brief 급전 영역의 시작점·끝점을 원래 순서로 나열하고 다른 종류는 보존한 값을 그대로 보여 준다.
pub(super) fn display(field: &str, value: &Value) -> String
{
    match field
    {
        _ if value.is_null() => "미정".to_owned(),
        "excitation_box" => format!("시작 {}\n끝 {}", coordinates(&value["start"]), coordinates(&value["stop"])),
        _ => value.as_str().map_or_else(|| value.to_string(), str::to_owned),
    }
}

impl SourcesView
{
    /// @brief 코어가 원문 바이트로 판정한 일치 여부를 사용하며 표시용 반올림으로 다시 판정하지 않는다.
    pub(super) fn adoption(&self, port: &Value) -> Div
    {
        let mut panel = div().min_w_0().flex().flex_col().gap_2().child(section_title("PCB 채택 근거").text_sm());
        let changes = match self.source.as_ref().map(|source| &source.evidence)
        {
            Some(Ok(items)) => items.as_slice(),
            Some(Err(error)) =>
            {
                panel = panel.child(label("port-adoption-error", error.to_string()));
                &[]
            }
            None => &[],
        };
        for (index, item) in rows(&port["adoption_evidence"]).iter().enumerate()
        {
            let state = match item["matches_current"].as_bool()
            {
                Some(true) => "저장 값과 일치",
                Some(false) => "저장 값과 다름",
                None => "일치 여부 미정",
            };
            let basis = match text(&item["basis"])
            {
                "user_override" => "사용자 입력",
                "missing" => "미정",
                basis => basis,
            };
            let field = text(&item["field"]);
            let title = match field
            {
                "excitation_box" => "급전 영역",
                other => other,
            };
            panel = panel.child(div().min_w_0().flex().flex_col().gap_1().p_2().bg(rgb(0xf5f8fc))
                .child(label(format!("port-adoption-state-{index}"), format!("{title} · {basis} · {state}")))
                .child(label(format!("port-adoption-field-{index}"), format!("입력 경로 ports.{}.{field}", text(&port["id"]))))
                .child(label(format!("port-adoption-reason-{index}"), format!("채택 이유 · {}", text(&item["reason"]))))
                .child(label(format!("port-adoption-selection-{index}"), format!("채택 기록 {}", text(&item["selection_id"]))))
                .when_some(item["evidence_id"].as_str(), |row, id|
                    row.child(label(format!("port-adoption-source-{index}"), format!("출처 ID {id}"))))
                .when_some(item["pointer"].as_str(), |row, pointer|
                    row.child(label(format!("port-adoption-pointer-{index}"), format!("원문 위치 {pointer}"))))
                .when_some(changes.get(index), |row, values| row
                    .child(label(format!("port-adoption-original-{index}"), format!("채택 당시 · {}", display(field, &values.adopted))))
                    .child(label(format!("port-adoption-saved-{index}"), format!("현재 저장 · {}", display(field, &values.saved))))));
        }
        panel
    }
}
