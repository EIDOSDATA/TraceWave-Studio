//! @brief 입력한 치수와 문헌 근거, 선택한 초기식의 실제 계산값을 서로 다른 열로 대조한다.

use super::super::{LiteratureView, Value, label, rows, section_title, string};
use super::{issue_label, issue_text, target_key};
use crate::result_view::table_with_spans;
use gpui::{App, Div, Role, div, prelude::*, px, rgb};

/// @brief 선택된 목표 치수와 원문의 일부 기하를 G001 초기식으로 표시하지 않는다.
pub(super) fn input_text(card: &Value, field: &Value, value: &Value, checked: Option<&Value>) -> String
{
    let key = string(&field["key"]);
    let unit = string(&field["display_unit"]);
    match value["source"].as_str()
    {
        Some("card") => format!("원문 {} {unit}", string(&card["reference_inputs"][key]["display_value"])),
        Some("initial_estimate" | "target_quarter_wave") =>
        {
            let length = checked.filter(|result| rows(&result["issues"]).is_empty())
                .and_then(|result| result["inputs"][key]["value_si"].as_f64())
                .map(|value| value * 1000.0).filter(|value| value.is_finite() && *value > 0.0);
            length.map_or_else(|| "계산 대기".to_owned(), |mm| format!("추정 {mm:.7} mm"))
        }
        _ =>
        {
            let text = value["value"].as_str().unwrap_or_default();
            if text.trim().is_empty()
            {
                "미입력".to_owned()
            }
            else
            {
                format!("직접 입력 {text} {unit}")
            }
        }
    }
}

/// @brief 계산한 도체 길이는 원문과 나란히 먼저 표시하고 나머지 치수는 카드 순서를 유지한다.
pub(super) fn input_rows(card: &Value, input: &Value, checked: Option<&Value>) -> (Vec<InputRow>, Vec<InputRow>)
{
    let mut length = Vec::new();
    let mut dimensions = Vec::new();
    for field in rows(&card["input_fields"])
    {
        let key = string(&field["key"]);
        let reference = card["reference_inputs"][key]["display_value"].as_str().map_or_else(
            || "없음".to_owned(), |value| format!("{value} {}", string(&field["display_unit"])));
        let entry = &input["explicit_inputs"][key];
        let selected = input_text(card, field, entry, checked);
        let row = (format!("literature-value-{key}"), vec![string(&field["label"]).to_owned(), reference, selected]);
        if key == "length" && entry["source"] == "initial_estimate"
        {
            length.push(row);
        }
        else
        {
            dimensions.push(row);
        }
    }
    (length, dimensions)
}

type InputRow = (String, Vec<String>);

/// @brief 산술 조건과 보정계수는 현재 선택한 식에서만 읽고 식 번호의 원문을 보존한다.
pub(super) fn coefficients(recipe: &Value) -> String
{
    let extension = recipe["extension"].as_f64().map_or_else(
        || "미정".to_owned(), |value| format!("{}%", value * 100.0));
    format!("보정계수 {} · 조정 여유 {extension}\n{}", recipe["kappa"], string(&recipe["equation"]))
}

fn boundary() -> gpui::Stateful<Div>
{
    label("literature-input-boundary",
        "입력값만으로 치수와 조건을 계산합니다. 형상·해석·수렴·실측·제조 검증은 별도입니다.".to_owned())
        .p_2().bg(rgb(0xfff6e8))
}

/// @brief 고정 카드 안의 원문 식별자와 파일 해시를 표시한다. 외부 재대조를 수행했다고 표시하지 않는다.
fn references(card: &Value) -> Div
{
    let source = &card["source"];
    let evidence = &card["evidence"];
    let mut detail = div().min_w_0().flex().flex_col().gap_1()
        .child(section_title("카드 출처와 적용 범위"))
        .child(label("literature-input-source", format!("{} · {}", string(&source["source_id"]), super::super::captions::scope(card))))
        .child(label("literature-input-card-hash", format!("카드 SHA-256 {}", string(&card["content_hash"]))));
    for (key, title) in [("sha256", "문헌 PDF"), ("archive_sha256", "원본 ZIP"), ("inner_sha256", "내부 ZIP")]
    {
        if let Some(digest) = evidence[key].as_str()
        {
            detail = detail.child(label(format!("literature-input-{key}"), format!("{title} SHA-256 {digest}")));
        }
    }
    for (index, text) in rows(&evidence["source_conflicts"]).iter().filter_map(Value::as_str).enumerate()
    {
        detail = detail.child(label(format!("literature-input-conflict-{index}"), format!("원문 불일치 · {}", super::super::captions::note(text)))
            .p_2().bg(rgb(0xfff6e8)));
    }
    detail.children(rows(&card["limitations"]).iter().filter_map(Value::as_str).enumerate().map(|(index, text)|
    {
        label(format!("literature-input-limit-{index}"), super::super::captions::note(text).to_owned())
    }))
}

impl LiteratureView
{
    /// @brief 계산식과 보정·추가 길이는 카드에서 읽고 사용자 주파수로 산술한 결과만 따로 쓴다.
    fn formula(&self, length: Vec<InputRow>) -> Div
    {
        let card = self.card();
        let draft = &self.drafts[self.selected];
        let mut panel = div().min_w_0().flex().flex_col().gap(px(3.));
        if let Some(index) = draft.recipe
        {
            let recipe = &card["seed_recipes"][index];
            panel = panel.child(label("literature-formula", format!("{} · {}", string(&recipe["formula"]),
                    string(&recipe["frequency_scope"]))).bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)).p_1())
                .child(label("literature-coefficients", coefficients(recipe)))
                .when(!length.is_empty(), |panel| panel.child(table_with_spans(
                    "literature-estimate-table", "초기식의 원문과 적용 길이",
                    &["항목", "원문", "적용값"], &[3, 2, 5], length)))
                .children(rows(&recipe["conditions"]).iter().enumerate().map(|(index, text)|
                {
                    label(format!("literature-condition-{index}"), super::super::captions::note(string(text)).to_owned())
                }));
        }
        else if draft.target_size && let Some(key) = target_key(card)
        {
            let scope = if key == "radius"
            {
                "원호의 전개각에 따른 중심선 반지름"
            }
            else
            {
                "접지 상단과 단락 가지를 반영한 방사 가지 길이"
            };
            panel = panel.child(label("literature-target-rule",
                format!("선택한 목표 개정의 자유공간 ¼파장 · {scope}")));
        }
        panel
    }

    /// @brief 입력이 달라진 순간 이전 수량을 숨기고 빈 직접 입력과 원래 카드값을 구별한다.
    pub(super) fn notes(&self, cx: &App) -> Div
    {
        let card = self.card();
        let input = self.request(cx);
        let checked = self.checked.as_ref().filter(|(before, _)| Some(before) == input.as_ref()).map(|(_, report)| report);
        let seed = self.drafts[self.selected].recipe.is_some();
        let mut panel = div().min_w_0().flex().flex_col().p_2()
            .when(seed, |panel| panel.gap(px(3.)))
            .when(!seed, |panel| panel.gap_2().child(section_title("입력과 계산 근거")).child(boundary()));
        if let Some(report) = checked
        {
            if let Some(issue) = rows(&report["issues"]).first()
            {
                let message = issue_text(card, issue, !rows(&self.context["bindings"]).is_empty());
                let text = issue_label(&message, string(&issue["code"]));
                let alert = div().id("literature-input-issue").accessibility_id("literature-input-issue")
                    .role(Role::Alert).aria_label(message.clone()).child(text).bg(rgb(0xffefed)).p_2();
                panel = panel.child(crate::tool_icons::hint(alert, "입력 진단", &message, None));
            }
            else
            {
                panel = panel.child(label("literature-input-checked", "입력 확인 완료 · 형상 검토 전".to_owned()));
                let estimate = &report["initial_estimate"];
                if let (Some(mm), Some(original)) = (
                    estimate["length"]["value_si"].as_f64().map(|length| length * 1000.0).filter(|mm| mm.is_finite()),
                    estimate["source_rounded_length_mm"].as_f64(),
                )
                {
                    let c0 = estimate["c0_m_per_s"].as_f64().map_or_else(|| "미기록".to_owned(), |c| format!("{c} m/s"));
                    panel = panel.child(label("literature-input-estimate",
                        format!("원문 반올림 {original} mm · 계산 길이 {mm:.7} mm · 초기 추정")).p_1().bg(rgb(0xe7f1ff)))
                        .child(label("literature-input-constant", format!("c₀ {c0} · 적용 조건 미확인")));
                }
            }
        }
        let (length, values) = input.as_ref().map(|input| input_rows(card, input, checked)).unwrap_or_default();
        panel = panel.child(self.formula(length)).when(seed, |panel| panel.child(boundary()));
        if !values.is_empty()
        {
            panel = panel.child(table_with_spans("literature-value-table", "원문과 사용할 입력값",
                &["항목", "원문", "현재 선택"], &[2, 2, 3], values));
        }
        panel.child(references(card))
    }
}
