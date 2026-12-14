//! @brief 계산 입력의 설계 목표와 해석 자료 등록 후 저장한 목표 평가를 구분한다.

use super::{ComparisonView, Record, Selection, Value, Workspace, array, status};
use gpui::{Context, Div, div, prelude::*, rgb};

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

/// @brief 한글과 비ASCII 기호를 바이트 중간에서 나누지 않고 페이지를 모두 이으면 원문이 되게 한다.
fn page(content: &str, index: usize) -> (String, usize)
{
    const SIZE: usize = 384;
    let count = content.chars().count().div_ceil(SIZE);
    (content.chars().skip(index * SIZE).take(SIZE).collect(), count)
}

fn description(row: &Value, assessment: bool) -> String
{
    let name = text(&row["name"]);
    if !assessment
    {
        return format!("계산 당시 목표 · {name}");
    }
    let verdict = match row["status"].as_str()
    {
        Some("pass") => "충족",
        Some("fail") => "미충족",
        Some("conditional") => "조건부",
        _ => "판정 미정",
    };
    format!("저장 평가 · {name} · {verdict}")
}

/// @brief 현재 목표가 삭제된 경우와 개정이 달라진 경우를 별도로 안내한다.
fn current(row: &Value) -> String
{
    let Some(revision) = row["current_target_revision"].as_str() else
    {
        return "현재 설계에 같은 목표가 없습니다.".to_owned();
    };
    if row["target_changed"] == true
    {
        return format!("현재 목표 변경됨 · {revision}");
    }
    format!("현재 목표와 같은 개정 · {revision}")
}

impl ComparisonView
{
    /// @brief 같은 실행에 여러 평가가 있으면 기록별 판정과 개정을 한 건씩 확인한다.
    pub(super) fn history_targets(&self, record: &Record, cx: &mut Context<Workspace>) -> Div
    {
        let selected = self.installation.history.selection;
        let targets = array(&record.targets["targets"]);
        let assessments = array(&record.targets["assessments"]);
        let total = targets.len() + assessments.len();
        let index = selected.target;
        let counts = format!("계산 당시 목표 {}개 · 저장 평가 {}개", targets.len(), assessments.len());
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_1()
            .child(status("installation-history-counts", counts).text_color(rgb(0x20344c)));
        let Some(row) = targets.iter().chain(assessments).nth(index) else
        {
            let message = if total == 0
            {
                "이 실행의 계산 목표와 등록 자료에 연결된 평가가 없습니다."
            }
            else
            {
                "목표 목록이 바뀌었습니다. 실행을 다시 선택하세요."
            };
            return panel.child(status("installation-history-empty", message.to_owned()));
        };
        let assessment = index >= targets.len();
        let mut tools = div().flex().items_center().flex_wrap().gap_1();
        for (slot, (id, label, target)) in [
            ("installation-target-prev", "이전 기록", index.checked_sub(1)),
            ("installation-target-next", "다음 기록", (index + 1 < total).then_some(index + 1)),
        ].into_iter().enumerate()
        {
            if let Some(target) = target
            {
                let request = Selection { target, page: None, ..selected };
                let focus = if target == 0 || target + 1 == total
                {
                    7 - slot
                }
                else
                {
                    6 + slot
                };
                tools = tools.child(self.history_button(id, label, 6 + slot, request, focus, cx));
            }
        }
        let label = if selected.page.is_some()
        {
            "목표 원문 닫기"
        }
        else
        {
            "목표 원문 열기"
        };
        let request = Selection { page: selected.page.is_none().then_some(0), ..selected };
        tools = tools.child(self.history_button("installation-target-open", label, 8, request, 8, cx))
            .child(status("installation-target-index", format!("{}번 · 총 {total}개", index + 1)));
        let side = ["A", "B"][selected.side];
        if selected.page.is_some()
        {
            panel = div().w_full().min_w_0().flex().flex_col().gap_1()
                .child(status("installation-original-side", format!("{side} · {}", description(row, assessment))));
        }
        else
        {
            panel = panel.child(status("installation-target-name", description(row, assessment)))
                .child(status("installation-target-revision", format!("당시 목표 개정 {}", text(&row["target_revision_id"]))).text_xs())
                .child(status("installation-target-current", current(row)).text_xs())
                .child(status("installation-target-digest", format!("목표 지문 {}", text(&row["sha256"]))).text_xs());
        }
        if assessment && selected.page.is_none()
        {
            let id = text(&row["id"]);
            panel = panel.child(status("installation-assessment-id", format!("평가 ID {id}")).text_xs())
                .child(status("installation-assessment-digest",
                    format!("평가 지문 {}", text(&row["assessment_sha256"]))).text_xs());
        }
        panel = panel.child(tools);
        let Some(number) = selected.page else
        {
            return panel;
        };
        let content = serde_json::to_string_pretty(&row["target_original"]).unwrap_or_default();
        let (part, pages) = page(&content, number);
        let mut bar = div().flex().items_center().flex_wrap().gap_1()
            .child(status("installation-original-page", format!("목표 원문 {}쪽 · 총 {pages}쪽", number + 1)));
        for (slot, (id, label, target)) in [
            ("installation-original-prev", "이전 쪽", number.checked_sub(1)),
            ("installation-original-next", "다음 쪽", (number + 1 < pages).then_some(number + 1)),
        ].into_iter().enumerate()
        {
            if let Some(target) = target
            {
                let request = Selection { page: Some(target), ..selected };
                let focus = if target == 0 || target + 1 == pages
                {
                    10 - slot
                }
                else
                {
                    9 + slot
                };
                bar = bar.child(self.history_button(id, label, 9 + slot, request, focus, cx));
            }
        }
        panel.child(bar).child(status("installation-original-text", part)
            .font_family("Consolas").text_sm().p_2().bg(rgb(0xf4f7fb)))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 한글과 이모지가 포함된 목표를 손실 없이 다시 합치고 누락·변경을 구별한다.
    #[test]
    fn keeps_unicode_and_distinguishes_removed_targets()
    {
        let original = "설계 목표 📡".repeat(190);
        let count = page(&original, 0).1;
        let joined: String = (0..count).map(|index| page(&original, index).0).collect();
        assert_eq!(joined, original);
        assert!(current(&json!({"target_changed":true})).contains("없습니다"));
        assert!(current(&json!({"target_changed":true,"current_target_revision":"new"})).contains("변경됨"));
    }
}
