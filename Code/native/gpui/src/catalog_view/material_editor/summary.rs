//! @brief 검토된 상수 재료의 물성별 출처와 적용 대역을 표시한다.

use super::{FIELDS, label, number_text};
use crate::workspace::section_title;
use gpui::{Role, div, prelude::*};
use serde_json::Value;

/// @brief 코어가 계산한 물성 수치, 층 연결과 출처 조건 경고를 채택 전에 보여준다.
pub(in crate::catalog_view) fn review_panel(candidate: &Value, input: &Value) -> gpui::Stateful<gpui::Div>
{
    let mut panel = div().id("catalog-material-review").accessibility_id("catalog-material-review").role(Role::Group)
        .aria_label("프로젝트 재료 후보").flex().flex_col().gap_1().child(section_title("프로젝트 재료 후보"));
    let id = &candidate["changes"]["materials"]["added"][0];
    if let Some(material) = candidate["candidate"]["materials"].as_array().into_iter().flatten().find(|material| material["id"] == *id)
    {
        let specification = &input["specification"]["materials"][0];
        panel = panel.child(label("catalog-material-candidate-name",material["name"].as_str().unwrap_or_default().to_owned()));
        for (index,(field,short,_,_,_)) in FIELDS.iter().enumerate()
        {
            let quantity = &material[field];
            let source = match quantity["status"].as_str()
            {
                Some("source_default") => "관측값",
                Some("user_entered") => "사용자 입력",
                _ => "미정",
            };
            let number = number_text(&quantity["value_si"]);
            let value = if quantity["value_si"].is_null() {source.to_owned()} else {format!("{number} · {source}")};
            let mut text = format!("{short} {value}");
            if let Some(record) = specification["properties"][field]["record_id"].as_str()
            {
                if quantity["status"] == "source_default"
                {
                    text.push_str(&format!(" {record}"));
                }
                else
                {
                    text.push_str(&format!(" · 참고 관측 {record}"));
                }
            }
            if quantity["status"] == "user_entered"
                && let Some(basis) = specification["properties"][field]["reason"].as_str()
            {
                text.push_str(&format!(" · 근거 {basis}"));
            }
            panel = panel.child(div().id(("catalog-material-candidate-property",index))
                .accessibility_id(format!("catalog-material-candidate-property-{index}")).role(Role::Label).aria_value(text.clone()).child(text));
        }
        let target = candidate["candidate_layers"].as_array().into_iter().flatten().find(|layer| layer["material_id"] == *id);
        let target = target.and_then(|layer| layer["name"].as_str()).map_or_else(
            || "층에 연결하지 않음".to_owned(),|name| format!("적용 층 {name}"));
        let min = material["validity_hz"]["min"]["value_si"].as_f64().map_or_else(|| "미정".to_owned(), |number| format!("{number} Hz"));
        let max = material["validity_hz"]["max"]["value_si"].as_f64().map_or_else(|| "미정".to_owned(), |number| format!("{number} Hz"));
        let reason = specification["validity_hz"]["reason"].as_str().unwrap_or("");
        panel = panel.child(label("catalog-material-target",target))
            .child(label("catalog-material-band",format!("상수 모델 적용 대역 하한 {min} · 상한 {max}")))
            .child(label("catalog-material-band-basis",reason.to_owned()));
    }
    for (index,issue) in candidate["issues"].as_array().into_iter().flatten().enumerate()
    {
        if let Some(message) = issue["message"].as_str()
        {
            let field = issue["field"].as_str();
            let text = match FIELDS.iter().find(|entry| Some(entry.0) == field)
            {
                Some((_, short, _, _, _)) => format!("{short} · {message}"),
                None => message.to_owned(),
            };
            panel = panel.child(div().id(("catalog-material-issue",index)).accessibility_id(format!("catalog-material-issue-{index}"))
                .role(Role::Label).aria_value(text.clone()).child(text));
        }
    }
    panel
}
