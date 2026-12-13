//! @brief 저장 목표와 선택한 대역을 나란히 표시하고 명시 표본의 입력 출처를 행별로 대조한다.

use super::{PAGE_ROWS, TargetBandView, Workspace, control, field, label, navigation_control, project_choices, rows, source_status, text, uuid};
use gpui::{Context, Div, Pixels, Role, div, prelude::*, px, rgb};
use serde_json::Value;

impl TargetBandView
{
    /// @brief 좁은 창에서는 목록을 본문 위에 두며 선택한 목표의 이름과 대역은 그대로 유지한다.
    pub(super) fn overview(&self, report: &Value, width: Pixels, details: Div, cx: &mut Context<Workspace>) -> Div
    {
        let wide = width >= px(816.);
        let fields = &report["selection"]["fields"];
        let items = rows(&report["items"]);
        let selected = self.selected();
        let list = div().id("target-band-list").accessibility_id("target-band-list")
            .role(Role::Group).aria_label("저장 목표와 주파수 범위")
            .when(wide, |list| list.w(px(228.)).flex_shrink_0())
            .when(!wide, |list| list.w_full())
            .flex().flex_col().gap_1().border_1().border_color(rgb(0xd5deea))
            .child(label("target-band-count", format!("저장 목표 · {}개", items.len()))
                .bg(rgb(0xe8eff7)).p_2().text_color(rgb(0x20344c)))
            .child(div().flex().when(wide, |items| items.flex_col()).when(!wide, |items| items.flex_wrap())
                .children(items.iter().enumerate().filter_map(|(index, item)|
                {
                    let target = uuid(&item["id"])?;
                    let name = item["label"].as_str()?;
                    let summary = text(&item["summary"]);
                    let active = selected == Some(target);
                    let choice = navigation_control(format!("target-band-option-{target}"), name, 70 + index as isize, active)
                        .aria_description(summary.to_owned()).text_size(px(13.)).min_w_0()
                        .when(active, |button| button.border_color(rgb(0x1464ce)))
                        .on_click(cx.listener(move |view, _, _, cx| view.select_saved_target(target, cx)));
                    Some(div().flex().flex_col().gap_1().p_1().min_w_0()
                        .when(!wide, |item| item.flex_1().min_w(px(188.)))
                        .when(active, |item| item.bg(rgb(0xf0f6ff)))
                        .child(choice)
                        .child(label(format!("target-band-summary-{target}"), summary.to_owned()).text_size(px(12.))))
                })));
        let title = text(field(fields, "name"));
        let content = div().flex().flex_col().min_w_0().gap_2()
            .when(wide, |content| content.flex_1())
            .when(!wide, |content| content.w_full())
            .child(label("target-band-selected", format!("선택 목표 · {title}"))
                .text_color(rgb(0x20344c)).bg(rgb(0xe8eff7)).p_2())
            .child(details);
        div().w_full().flex().items_start().gap_2()
            .when(!wide, |panel| panel.flex_col()).child(list).child(content)
    }

    /// @brief 목표가 지정한 평가 조건만 표시하며 임의의 포트나 임피던스로 채우지 않는다.
    pub(super) fn band_conditions(fields: &Value) -> Div
    {
        let selected = field(fields, "port_id").as_str().unwrap_or_default();
        let port = project_choices(fields, "port_id").find(|(id, _)| *id == selected)
            .map_or("미정", |(_, name)| name);
        let impedance = field(fields, "reference_impedance.value").as_str().filter(|value| !value.is_empty())
            .map_or_else(|| "미정".to_owned(), |value| format!("{value} Ω"));
        div().flex().flex_wrap().gap_2()
            .child(label("target-band-port", format!("평가 포트 · {port}")))
            .child(label("target-band-impedance", format!("기준 임피던스 · {impedance}")))
    }

    /// @brief 쪽 이동 단추를 표 앞에 두고 표의 번호와 출처 상태는 전체 목록에서 같은 인덱스로 읽는다.
    pub(super) fn render_explicit(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let total = self.explicit().len();
        let end = (self.offset + PAGE_ROWS).min(total);
        let first = if total == 0
        {
            0
        }
        else
        {
            self.offset + 1
        };
        let pages = div().flex().items_center().flex_wrap().gap_2()
            .child(label("target-band-sampling", format!("명시 표본 {first}~{end}번 · 총 {total}개")))
            .when(self.offset > 0, |row| row.child(control("target-band-prev", "이전 표본", 109).track_focus(&self.previous)
                .on_click(cx.listener(|view, _, window, cx| view.target_sample_page(true, window, cx)))))
            .when(end < total, |row| row.child(control("target-band-next", "다음 표본", 110).track_focus(&self.next)
                .on_click(cx.listener(|view, _, window, cx| view.target_sample_page(false, window, cx)))));
        let header = div().id("target-band-columns").role(Role::Row).aria_row_index(0)
            .w_full().grid().grid_cols(4).gap_1().px_2().py_1().bg(rgb(0xe8eff7))
            .children(["번호", "주파수", "단위", "입력 상태"].into_iter().enumerate().map(|(index, title)|
            {
                let id = format!("target-band-column-{index}");
                div().id(id.clone()).accessibility_id(id).role(Role::ColumnHeader)
                    .aria_column_index(index).aria_label(title).text_size(px(13.)).child(title)
            }));
        let table = div().id("target-band-markers").accessibility_id("target-band-markers").role(Role::Table)
            .aria_label("명시 주파수 표본").aria_column_count(4).aria_row_count(total + 1)
            .w_full().flex().flex_col().child(header)
            .children(self.explicit().iter().enumerate().skip(self.offset).take(PAGE_ROWS).map(|(index, value)|
            {
                let id = format!("target-band-sample-{index}");
                let (number, unit, status) = sample(report, index, text(value));
                let title = format!("{} · {}", index + 1, text(value));
                let sequence = (index + 1).to_string();
                let fields = [("index", sequence.as_str()), ("value", number), ("unit", unit), ("state", status)];
                div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(index + 1)
                    .aria_label(format!("{title} · {status}")).aria_value(title)
                    .w_full().grid().grid_cols(4).gap_1().px_2().py_1().border_b_1().border_color(rgb(0xd5deea))
                    .children(fields.into_iter().enumerate().map(|(column, (key, content))|
                    {
                        label(format!("{id}-{key}"), content.to_owned()).role(Role::Cell).aria_column_index(column)
                            .aria_label(content.to_owned()).text_size(px(13.)).min_w_0()
                    }))
            }));
        div().w_full().flex().flex_col().gap_1().child(pages).child(table)
    }
}

/// @brief 코어가 지정한 표시 단위를 분리하고 출처가 없는 행은 미정으로 남긴다.
fn sample<'a>(report: &'a Value, index: usize, value: &'a str) -> (&'a str, &'a str, &'a str)
{
    let (number, unit) = value.rsplit_once(' ').unwrap_or((value, "미정"));
    let state = source_status(text(&report["desktop_sample_states"][index]));
    (number, unit, state)
}

/// @brief 번호와 상태는 한글로 안내하고 각 묶음 아래에 사용자 출처 원문을 둔다.
pub(super) fn sample_sources(groups: &[Value]) -> impl Iterator<Item = Div> + '_
{
    groups.iter().enumerate().map(|(index, group)|
    {
        let id = format!("target-band-sample-origin-{index}");
        let title = format!("{}번 · {} · {}", text(&group["range"]),
            source_status(text(&group["status"])), text(&group["unit"]));
        div().flex().flex_col().gap_1().child(label(id.clone(), title))
            .children(rows(&group["source_refs"]).iter().enumerate().map(|(line, entry)|
            {
                label(format!("{id}-{line}"), text(entry).to_owned()).pl_2()
            }))
    })
}

#[cfg(test)]
mod tests
{
    use super::sample;
    use serde_json::json;

    /// @brief 다음 쪽의 첫 표본이 첫 쪽의 원문 상태를 잘못 재사용하지 않는다.
    #[test]
    fn saved_sample_uses_absolute_source_and_original_display()
    {
        let mut states = vec!["source_default"; 16];
        states.push("user_entered");
        let report = json!({"desktop_sample_states":states});
        assert_eq!(sample(&report, 0, "2402.0 MHz"), ("2402.0", "MHz", "출처 기본값"));
        assert_eq!(sample(&report, 16, "2.434 GHz"), ("2.434", "GHz", "사용자 입력"));
        assert_eq!(sample(&report, 17, "2.436 GHz"), ("2.436", "GHz", "미정"));
    }
}
