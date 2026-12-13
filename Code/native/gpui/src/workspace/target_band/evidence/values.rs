//! @brief 저장한 표본·성능 기준과 수량별 출처 상태를 값의 유무와 분리해 표시한다.

use super::{Evidence, FREQUENCIES, field, label, rows, source_status, text};
use super::super::project_choices;
use gpui::{Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 의도적으로 비운 수량은 0이나 프리셋 기본값으로 치환하지 않는다.
pub(super) fn quantity(fields: &Value, key: &str) -> (String, String)
{
    let Some(value) = field(fields, &format!("{key}.value")).as_str().filter(|value| !value.is_empty()) else
    {
        return ("미정".to_owned(), "미정".to_owned());
    };
    let unit = text(field(fields, &format!("{key}.unit")));
    let status = text(field(fields, &format!("{key}.status")));
    let shown = frequency_label(value, unit, status);
    (format!("{shown} {unit}"), source_status(status).to_owned())
}

/// @brief 기본 주파수의 정수 표기만 변경 이력에 맞추고 직접 입력한 값과 정밀도는 그대로 둔다.
fn frequency_label<'a>(value: &'a str, unit: &str, status: &str) -> &'a str
{
    if status == "source_default" && matches!(unit, "Hz" | "kHz" | "MHz" | "GHz")
        && let Some(integer) = value.strip_suffix(".0")
        && !integer.is_empty() && integer.bytes().all(|byte| byte.is_ascii_digit())
    {
        return integer;
    }
    value
}

/// @brief 실제 기록 순서를 유지하고 긴 표본은 전체 개수와 별도 탭을 안내한다.
fn sampling(fields: &Value) -> String
{
    match field(fields, "sampling.kind").as_str()
    {
        Some("explicit") =>
        {
            let items = rows(field(fields, "sampling.explicit"));
            let mut samples = items.iter().take(5).map(text).collect::<Vec<_>>().join(" · ");
            if items.len() > 5
            {
                samples.push_str(" … 전체는 대역과 표본에서 확인");
            }
            format!("명시 표본 {}개 · {samples}", items.len())
        }
        Some("linear") => format!("등간격 · 표본 수 {}", text(field(fields, "sampling.count"))),
        _ => "주파수 표본 방식 미정".to_owned(),
    }
}

impl Evidence
{
    /// @brief 이름과 사용자 수정값은 출처의 저장 개정에 고정하고 아직 저장하지 않은 변경은 아래에서 대조한다.
    pub(super) fn summary(&self, report: &Value, fields: &Value) -> Div
    {
        let record = &report["records"][0];
        let criteria = rows(&record["values"]);
        let mut panel = div().min_w_0().flex().flex_col().gap_2()
            .child(label("target-history-selection", text(&record["label"]).to_owned()).text_lg())
            .child(label("target-history-saved", format!("출처의 저장 개정 {}", self.saved)))
            .when(self.saved != self.head, |panel| panel.child(label("target-history-current",
                format!("이력은 미저장 편집이 있는 현재 개정 {}까지 표시합니다.", self.head))))
            .child(label("target-history-sampling", sampling(fields)));
        let mut values = div().id("target-history-inputs").accessibility_id("target-history-inputs")
            .role(Role::Table).aria_label("저장 입력과 항목별 출처").aria_column_count(4).aria_row_count(5)
            .w_full().min_w_0().flex().flex_col().border_1().border_color(rgb(0xd5deea))
            .child(div().id("target-history-input-header").role(Role::Row).aria_row_index(0)
                .flex().flex_wrap().gap_1().p_1().bg(rgb(0xeaf0f8))
                .children(["항목", "저장 값", "첫 출처", "상태"].into_iter().enumerate().map(|(index, title)|
                {
                    div().id(format!("target-history-input-column-{index}")).role(Role::ColumnHeader)
                        .aria_column_index(index).aria_label(title).flex_1().min_w(px(100.)).child(title)
                })));
        for (index, (key, title)) in FREQUENCIES.into_iter().chain([("reference_impedance", "기준 임피던스")]).enumerate()
        {
            let (value, state) = quantity(fields, key);
            let origin = rows(field(fields, &format!("{key}.source_refs"))).first()
                .and_then(Value::as_str).unwrap_or("기록 없음");
            let summary = if value == "미정"
            {
                format!("{title} · 미정")
            }
            else
            {
                format!("{title} · {value} · {state}")
            };
            let id = format!("target-history-{key}");
            let cells = [title.to_owned(), value, origin.to_owned(), state];
            values = values.child(div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row)
                .aria_row_index(index + 1).aria_label(summary.clone()).aria_value(summary)
                .flex().flex_wrap().gap_1().p_1().when(index % 2 == 1, |line| line.bg(rgb(0xf5f8fc)))
                .children(cells.into_iter().enumerate().map(|(column, value)|
                {
                    let name = format!("{id}-{column}");
                    div().id(name.clone()).accessibility_id(name).role(Role::Cell).aria_column_index(column)
                        .aria_label(value.clone()).flex_1().min_w(px(100.)).child(value)
                })));
        }
        let port = text(field(fields, "port_id"));
        let port_name = project_choices(fields, "port_id").find(|(id, _)| *id == port).map_or("미정", |(_, name)| name);
        let plane = field(fields, "reference_plane").as_str().filter(|plane| !plane.is_empty()).unwrap_or("미정");
        panel = panel
            .child(values)
            .child(label("target-history-port", format!("평가 포트 {port_name} · 기준면 {plane}")))
            .when(criteria.is_empty(), |panel| panel.child(label("target-history-criteria-empty",
                "저장한 성능 기준이 없습니다.".to_owned())))
            .children(criteria.iter().enumerate().map(|(index, row)|
            {
                label(format!("target-history-value-{index}"), format!("{} · {}", text(&row[1]), text(&row[3])))
            }));
        panel
    }
}
