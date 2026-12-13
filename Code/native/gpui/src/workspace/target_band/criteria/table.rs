//! @brief 지표의 지정 방식·조건·한계·단위와 평가 상태를 저장 순서와 별개로 같은 열에서 대조한다.

use super::{METRICS, Mode, field, label, rows, text};
use super::super::source_status;
use gpui::{Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

const COLUMNS: [&str; 6] = ["지표", "입력", "조건", "한계", "단위", "평가"];

/// @brief 한계를 지정하지 않았거나 미정으로 둔 경우 숫자 0과 구별한다.
fn limit_text<'a>(mode: Mode, raw: &'a str) -> &'a str
{
    match mode
    {
        Mode::Absent => "—",
        Mode::Missing => "미정",
        Mode::Value if !raw.is_empty() => raw,
        Mode::Value => "미정",
    }
}

/// @brief 코어의 표시 문자열을 그대로 사용하며 비율을 백분율로 바꾸지 않는다.
fn metric_row(fields: &Value, status: &Value, index: usize, metric: &str, title: &'static str) -> gpui::Stateful<Div>
{
    let prefix = format!("criteria.{metric}");
    let mode = Mode::load(text(field(fields, &format!("{prefix}.mode"))));
    let operator = text(field(fields, &format!("{prefix}.operator")));
    let unit = text(field(fields, &format!("{prefix}.unit")));
    let number = text(field(fields, &format!("{prefix}.value")));
    let origin = source_status(text(field(fields, &format!("{prefix}.status"))));
    let evaluation = match status["metrics"][metric].as_str()
    {
        Some("not_evaluated") => "미평가",
        Some("missing_target") => "한계 미입력",
        _ => "미정",
    };
    let (display_unit, spoken_unit) = if unit == "1"
    {
        ("비율", "비율".to_owned())
    }
    else
    {
        (unit, format!("단위 {unit}"))
    };
    let mode_summary = format!("{} · 조건 {operator} · {spoken_unit}", mode.label());
    let value = limit_text(mode, number);
    let limit = match mode
    {
        Mode::Value if unit == "1" => format!("한계 {value} · {origin}"),
        Mode::Value => format!("한계 {value} {unit} · {origin}"),
        _ => format!("한계 · {}", mode.label()),
    };
    let id = format!("target-criteria-{metric}");
    let cells = [
        ("name", title, title.to_owned()),
        ("mode", mode.label(), mode_summary),
        ("operator", operator, operator.to_owned()),
        ("limit", value, limit),
        ("unit", display_unit, display_unit.to_owned()),
        ("evaluation", evaluation, format!("평가 · {evaluation}")),
    ];
    div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(index + 1)
        .aria_label(format!("{title} · {} · {operator} {value} {display_unit} · 평가 {evaluation}", mode.label()))
        .w_full().grid().grid_cols(6).gap_1().p_2().border_b_1().border_color(rgb(0xd5deea))
        .children(cells.into_iter().enumerate().map(|(column, (key, caption, summary))|
        {
            let identity = format!("{id}-{key}");
            div().id(identity.clone()).accessibility_id(identity).role(Role::Cell).aria_column_index(column)
                .aria_label(summary.clone()).aria_value(summary).min_w_0().flex().flex_col()
                .text_size(px(13.)).text_color(rgb(0x20344c))
                .child(caption.to_owned())
                .when(key == "limit" && mode == Mode::Value, |cell|
                {
                    cell.child(label(format!("{id}-origin"), origin.to_owned()).text_size(px(12.)))
                })
        }))
}

/// @brief 평가 조건과 원문 출처가 임계값을 밀어내지 않도록 상세 출처는 표 아래에 둔다.
pub(super) fn metric_table(status: &Value, fields: &Value) -> Div
{
    let header = div().id("target-criteria-columns").role(Role::Row).aria_row_index(0)
        .w_full().grid().grid_cols(6).gap_1().p_2().bg(rgb(0xe8eff7))
        .children(COLUMNS.into_iter().enumerate().map(|(index, title)|
        {
            let id = format!("target-criteria-column-{index}");
            div().id(id.clone()).accessibility_id(id).role(Role::ColumnHeader)
                .aria_label(title).aria_column_index(index).text_size(px(13.)).child(title)
        }));
    let table = div().id("target-criteria-metrics").accessibility_id("target-criteria-metrics")
        .role(Role::Table).aria_label("저장된 성능 기준").aria_row_count(METRICS.len() + 1)
        .aria_column_count(COLUMNS.len()).w_full().flex().flex_col().child(header)
        .children(METRICS.into_iter().enumerate().map(|(index, (metric, title))|
        {
            metric_row(fields, status, index, metric, title)
        }));
    let sources = div().id("target-criteria-sources").accessibility_id("target-criteria-sources")
        .role(Role::Group).aria_label("기준별 입력 출처와 변경 사유").flex().flex_col().gap_1()
        .children(METRICS.into_iter().filter_map(|(metric, title)|
        {
            let sources = rows(field(fields, &format!("criteria.{metric}.source_refs")));
            if sources.is_empty()
            {
                return None;
            }
            Some(div().flex().flex_wrap().gap_2().items_start()
                .child(label(format!("target-criteria-{metric}-sources"), format!("{title} 출처"))
                    .text_color(rgb(0x20344c)).w(px(106.)))
                .child(div().flex_1().min_w_0().flex().flex_col()
                    .children(sources.iter().enumerate().filter_map(|(index, source)|
                    {
                        Some(label(format!("target-criteria-{metric}-source-{index}"), source.as_str()?.to_owned()))
                    }))))
        }));
    div().w_full().flex().flex_col().gap_2().child(table).child(sources)
}

#[cfg(test)]
mod tests
{
    use super::{Mode, limit_text};

    /// @brief 지정하지 않은 목표와 미정, 실제 입력한 0과 음수 표시를 대조한다.
    #[test]
    fn criterion_limit_keeps_absent_missing_and_zero_distinct()
    {
        assert_eq!(limit_text(Mode::Absent, "0"), "—");
        assert_eq!(limit_text(Mode::Missing, "0"), "미정");
        assert_eq!(limit_text(Mode::Value, "0.0"), "0.0");
        assert_eq!(limit_text(Mode::Value, "-13.0"), "-13.0");
    }
}
