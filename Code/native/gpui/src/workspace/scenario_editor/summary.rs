//! @brief 후보의 포함 범위와 설치 조건, 저장한 해석 입력 및 과거 결과의 출처를 구분한다.

use super::{ScenarioEditor, label, section_title};
use gpui::{Div, div, prelude::*};
use serde_json::Value;

#[cfg(test)]
mod tests;

/// @brief 목록이 없는 항목은 빈 목록으로 처리한다.
fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

/// @brief 저장되지 않은 값에는 임의의 기본값을 표시하지 않는다.
fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

/// @brief 설치 조건의 원문을 유지하고 온습도는 저장 수치와 표시 단위를 한 번씩만 읽는다.
/// @details 물리 범위 검증은 코어가 맡는다. 명시적인 미정과 형식이나 단위가 맞지 않는 응답을 구별한다.
fn condition_value(field: &Value) -> String
{
    let key = field["key"].as_str();
    match field.get("value")
    {
        Some(Value::Null) => "미정".to_owned(),
        Some(Value::String(value)) if field["unit"].is_null() && !matches!(key, Some("temperature" | "humidity")) =>
        {
            crate::workspace::installation_editor::condition_text(value)
        }
        Some(Value::Object(value)) if value.len() == 2 && value.get("unit") == field.get("unit") =>
        {
            let number = value.get("number").and_then(Value::as_number);
            match (key, field["unit"].as_str(), number)
            {
                (Some("temperature"), Some("degC"), Some(number)) => format!("{number} °C"),
                (Some("humidity"), Some("%"), Some(number)) => format!("{number} %"),
                _ => "값 확인 필요".to_owned(),
            }
        }
        _ => "값 확인 필요".to_owned(),
    }
}

/// @brief 외부 물체의 해석 요청 수와 지원 여부는 별개로 표시한다.
pub(super) fn counts(report: &Value) -> String
{
    let parts = rows(&report["parts"]);
    let count = |field: &str| parts.iter().filter(|part| part[field] == true).count();
    format!("외부 물체 {}개 · 표시 {} · STEP {} · 해석 요청 {}",
        parts.len(), count("visible"), count("include_in_export"), count("include_in_em"))
}

impl ScenarioEditor
{
    /// @brief 활성화 전에도 후보의 표시·출력·해석 포함과 제외 이유를 확인한다.
    pub(super) fn details(&self) -> Div
    {
        let report = &self.selected.report;
        let mut pane = div().flex().flex_col().gap_2()
            .child(section_title("선택한 환경"))
            .child(label("scenario-selected", self.source.describe(self.selected.id)))
            .child(label("scenario-counts", counts(report)));
        for part in rows(&report["parts"])
        {
            let flag = |key: &str| match part[key].as_bool()
            {
                Some(true) => "포함",
                Some(false) => "제외",
                None => "미정",
            };
            pane = pane.child(label(format!("scenario-part-{}", text(&part["id"])),
                format!("{} · 표시 {} · STEP {} · 해석 {}", text(&part["name"]),
                    flag("visible"), flag("include_in_export"), flag("include_in_em"))));
        }
        let excluded = rows(&report["em_status"]);
        pane = pane.child(label("scenario-exclusions", format!("공통 표면층과 선택 물체의 해석 제외 {}건", excluded.len())));
        for entry in excluded
        {
            let reason = match text(&entry["reason"])
            {
                "unsupported_in_profile" => "현재 해석기 미지원",
                "excluded_by_user" => "사용자 제외",
                _ => "확인 필요",
            };
            let title = rows(&report["parts"]).iter().find(|item| item["id"] == entry["id"])
                .map_or("공통 표면층", |item| text(&item["name"]));
            pane = pane.child(label(format!("scenario-exclude-{}", text(&entry["id"])),
                format!("{title} · {reason} · {}", text(&entry["id"]))));
        }
        let sources = rows(&report["source_refs"]);
        pane = pane.child(section_title("원본과 설치 조건"))
            .when(sources.is_empty(), |pane| pane.child(label("scenario-source-empty", "시나리오 출처 기록 없음".to_owned())))
            .children(sources.iter().enumerate().map(|(index, source)|
            {
                label(format!("scenario-source-{index}"), source.as_str().map_or_else(|| source.to_string(), str::to_owned))
            }));
        if let Some(conditions) = &self.selected.conditions
        {
            for field in rows(&conditions["fields"])
            {
                let value = condition_value(field);
                let key = text(&field["key"]);
                let title = crate::core_display::caption(key, text(&field["label"]));
                pane = pane.child(label(format!("scenario-condition-{key}"), format!("{title}  {value}")));
            }
        }
        else
        {
            pane = pane.child(label("scenario-pcb-only", "기준 PCB에는 설치 물체를 포함하지 않습니다.".to_owned()));
        }
        pane
    }

    /// @brief 저장한 조건과 과거 결과는 각각 그 입력 개정을 보여 주고 후보 개정으로 대체하지 않는다.
    pub(super) fn origins(&self) -> Div
    {
        let mut pane = div().flex().flex_col().gap_2().child(section_title("저장한 해석 입력"));
        match &self.source.history
        {
            Ok(history) =>
            {
                let design = &history["design"];
                pane = pane.child(label("scenario-installation", format!("설치 환경  {}", text(&design["installation_label"]))))
                    .child(label("scenario-installation-hash", format!("설치 입력 SHA-256  {}", text(&design["installation_sha256"]))));
                for (group, title) in [("saved", "저장한 조건"), ("results", "완료 해석")]
                {
                    let entries = rows(&history[group]);
                    pane = pane.child(label(format!("scenario-{group}-count"), format!("{title} {}건", entries.len())));
                    for (index, entry) in entries.iter().enumerate()
                    {
                        let line = format!("{} · 입력 개정 {} · ID {}",
                            text(&entry["name"]), text(&entry["revision_id"]), text(&entry["id"]));
                        pane = pane.child(label(format!("scenario-{group}-{index}"), line));
                    }
                }
            }
            Err(error) => pane = pane.child(label("scenario-history-error", format!("해석 입력 조회 실패 · {error}"))),
        }
        pane.child(section_title("기존 네트워크 자료"))
            .child(label("scenario-datasets", format!("등록 자료 {}건", self.datasets.len())))
            .children(self.datasets.iter().enumerate().map(|(index, source)|
            {
                label(format!("scenario-dataset-{index}"), source.clone())
            }))
            .child(label("scenario-history-effect", "전환은 현재 설계에 적용합니다. 과거 실행 입력과 측정 기록은 유지됩니다.".to_owned()))
    }
}
