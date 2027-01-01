//! @brief 왼쪽 검사 표와 오른쪽 원문 상세를 창 너비에 맞춰 한 열 또는 두 열로 배치한다.

use super::{CopyKind, Entry, RuleResults, Uuid, Value, Workspace, check_location, conductors, control,
    label, named_control, named_control_frame, number, related_input, rows, rule_name, section_title, subject, text, verdict};
use gpui::{Context, Div, Role, div, prelude::*, px, relative, rgb};

impl RuleResults
{
    /// @brief 실제로 남은 원문 행과 검사 합계의 차이를 별도로 표시한다.
    pub(super) fn render_table(&self, entry: &Entry, current: Option<Uuid>, cx: &mut Context<Workspace>) -> Div
    {
        let field = if self.include_passed
        {
            "check_count"
        }
        else
        {
            "issue_count"
        };
        let total = entry.report[field].as_u64().unwrap_or_default();
        let table = div().id(format!("rule-results-table-{}", self.page_request))
            .accessibility_id("rule-results-table")
            .role(Role::Group).aria_label("상태, 검사 종류, 대상, 설명, 동작").track_focus(&self.table.handle())
            .focus(|style| style.border_color(rgb(0x125ca5))).border_1().border_color(rgb(0xd0d8e3))
            .p_2().min_w_0().flex_basis(px(650.)).flex_grow(2.).flex().flex_col().gap_1();
        let Some(page) = entry.page(self.include_passed, self.offset, self.selected.as_deref()) else
        {
            let message = if total == 0
            {
                "표시할 판정이 없습니다."
            }
            else
            {
                "표시할 판정 행이 생략됐습니다."
            };
            return div().flex().child(table.child(self.table.track_input(label("rule-results-no-rows", message.to_owned()))));
        };
        let start = page.start;
        let end = start + page.rows.len();
        let count = page.count;
        let prior = entry.key(page.selected);
        let next = prior.clone();
        let title = format!("{}~{end}번 · 총 {count}건", start + 1);
        let controls = div().flex().flex_wrap().gap_2().items_center().child(label("rule-results-page", title))
            .when(start > 0, |row| row.child(control("rule-results-previous-page", "이전 페이지", 79)
                .track_focus(&self.previous.handle())
                .on_click(cx.listener(move |view, _, window, cx| view.page_rule_results(&prior, false, window, cx)))))
            .when(end < count, |row| row.child(control("rule-results-next-page", "다음 페이지", 80)
                .track_focus(&self.next.handle())
                .on_click(cx.listener(move |view, _, window, cx| view.page_rule_results(&next, true, window, cx)))));
        let controls = self.previous.track_input(self.next.track_input(controls));
        let table = table.child(controls)
            .when((count as u64) < total, |table| table.child(label("rule-results-truncated",
                format!("검사에서 기록한 {total}건 중 {count}건을 표시할 수 있습니다."))))
            .child(div().px_2().py_1().bg(rgb(0xe8eff7)).child(columns(["상태", "검사 종류", "대상", "설명", "동작"])))
            .children(page.rows.iter().enumerate().map(|(index, row)|
            {
                let id = text(&row["id"]);
                let key = entry.key(row);
                let verdict = verdict(row);
                let rule = rule_name(text(&row["rule"]));
                let subject = subject(row, entry.report);
                let message = crate::core_display::message(text(&row["message"]));
                let action = match (current.is_some(), related_input(row, entry).is_some(), conductors(row, entry.report).next().is_some())
                {
                    (true, true, true) => "입력과 도면 위치",
                    (true, true, false) => "관련 입력",
                    (true, false, true) => "2D 위치",
                    _ => "상세",
                };
                let title = format!("{verdict} · {rule} · {subject} · {message} · {action}");
                let active = row["id"] == page.selected["id"];
                let target = &self.rows[index];
                let row = named_control_frame(format!("rule-results-row-{id}"), title.clone(), 81 + index as isize)
                    .w_full()
                    .when(active, |button| button.aria_label(format!("{title} · 선택됨")).bg(rgb(0xdceaf8)))
                    .child(columns([verdict, rule, &subject, message, action]))
                    .on_click(cx.listener(move |view, _, _, cx| view.select_rule_row(&key, cx)));
                let row = target.track(row).w_full();
                // 검토를 닫거나 저장을 마치면 선택했던 검사 행을 보여 준다.
                if active
                {
                    self.table.track_input(row).w_full()
                }
                else
                {
                    row
                }
            }));
        let detail = detail(self, page.selected, entry, current, cx).when_some(self.copied, |detail, copied|
        {
            let message = match copied
            {
                CopyKind::Summary => "선택 결과를 복사했습니다.",
                CopyKind::Original => "선택한 검사 행의 JSON 원문을 복사했습니다.",
            };
            detail.child(div().id("rule-results-copied").accessibility_id("rule-results-copied")
                .role(Role::Status).aria_label(message).child(message))
        });
        div().flex().flex_wrap().gap_3().items_start().child(table).child(detail)
    }
}

/// @brief 시안의 다섯 열에 판정 색과 원문 설명을 정렬한다.
fn columns([status, rule, target, description, action]: [&str; 5]) -> Div
{
    let color = match status
    {
        "위반" => 0x962715,
        "미평가" => 0x784000,
        "만족" => 0x146138,
        _ => 0x233b54,
    };
    div().flex().w_full().items_start().gap_2().text_sm()
        .child(div().w(relative(0.10)).min_w_0().text_color(rgb(color)).child(status.to_owned()))
        .child(div().w(relative(0.20)).min_w_0().child(rule.to_owned()))
        .child(div().w(relative(0.23)).min_w_0().child(target.to_owned()))
        .child(div().flex_1().min_w_0().child(description.to_owned()))
        .child(div().w(relative(0.10)).min_w_0().child(action.to_owned()))
}

/// @brief 표가 화면 밖에 있어도 상세에서 동일 위치의 규칙별 판정을 구별한다.
fn detail_title(row: &Value, report: &Value) -> String
{
    format!("{} · {} · {}", verdict(row), rule_name(text(&row["rule"])), subject(row, report))
}

/// @brief 다른 개정을 볼 때도 당시의 측정값·좌표·입력 경로·출처와 복사 동작을 유지한다.
fn detail(results: &RuleResults, row: &Value, entry: &Entry, current: Option<Uuid>, cx: &mut Context<Workspace>) -> Div
{
    let report = entry.report;
    let point = check_location(row);
    let unit = row["unit"].as_str().filter(|unit| *unit != "1").unwrap_or_default();
    let comparison = format!("측정값 {} · 한계 {}", number(&row["measured"], unit).trim_end(), number(&row["limit"], unit).trim_end());
    let key = entry.key(row);
    let original = key.clone();
    div().min_w_0().flex_basis(px(410.)).flex_grow(1.).flex().flex_col().gap_2().p_2().bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
        .child(section_title("선택 검사 상세"))
        .child(label("rule-results-detail", detail_title(row, report)))
        .child(label("rule-results-message", crate::core_display::message(text(&row["message"])).to_owned()))
        .when(!row["measured"].is_null() || !row["limit"].is_null(), |detail| detail.child(label("rule-results-values", comparison)))
        .when_some(point, |detail, [x, y]| detail.child(label("rule-results-location", format!("검사 위치 · X {x:.4} mm · Y {y:.4} mm"))))
        .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, value)|
        {
            Some(label(format!("rule-results-path-{index}"), value.as_str()?.to_owned()))
        }))
        .children(rows(&row["source_refs"]).iter().enumerate().filter_map(|(index, value)|
        {
            Some(label(format!("rule-results-source-{index}"), value.as_str()?.to_owned()))
        }))
        .child(div().id(format!("rule-results-actions-{}", entry.request)).flex().flex_wrap().gap_2()
            .when(current.is_some(), |actions| actions
                .children(conductors(row, report).enumerate().map(|(index, (id, name))|
                {
                    let selection = entry.key(row);
                    let location = named_control(format!("rule-results-locate-{id}"), format!("{name} 위치"), 90 + index as isize)
                        .aria_label(format!("{name} · 2D 설계에서 찾기 · {id}"))
                        .on_click(cx.listener(move |view, _, window, cx| view.locate_rule_result(&selection, id, window, cx)));
                    if let Some(target) = results.locations.get(index)
                    {
                        target.track(location)
                    }
                    else
                    {
                        div().child(location)
                    }
                }))
                .when(related_input(row, entry).is_some(), |actions|
                {
                    let selection = entry.key(row);
                    let input = control("rule-results-open-input", "관련 입력 열기", 100)
                        .on_click(cx.listener(move |view, _, window, cx| view.edit_rule_row(&selection, window, cx)));
                    actions.child(results.input.track(input))
                }))
            .child(results.copy.track(control("rule-results-copy", "선택 결과 복사", 101)
                .on_click(cx.listener(move |view, _, _, cx| view.copy_rule_result(&key, CopyKind::Summary, cx)))))
            .child(results.original.track(control("rule-results-copy-original", "선택 행 JSON 복사", 102)
                .on_click(cx.listener(move |view, _, _, cx| view.copy_rule_result(&original, CopyKind::Original, cx))))))
}

#[cfg(test)]
mod tests
{
    use super::detail_title;
    use serde_json::json;

    /// @brief 같은 대상·위치의 미평가와 미기록은 간격 만족이나 위반과 다른 상세 판정이다.
    #[test]
    fn detail_keeps_the_exact_verdict_for_the_selected_rule()
    {
        let report = json!({"object_labels": {"first": "선 1", "second": "선 2"}});
        for (status, expected) in [("passed", "만족"), ("failed", "위반"), ("not_evaluated", "미평가"),
            ("not_applicable", "적용 안 함"), ("unknown", "미기록")]
        {
            let row = json!({"status": status, "rule": "minimum_clearance", "location_mm": [9.5, 6.0625],
                "object_ids": ["first", "second"]});
            assert_eq!(detail_title(&row, &report), format!("{expected} · 다른 net의 최소 간격 · 선 1 · 선 2"));
        }
    }
}
