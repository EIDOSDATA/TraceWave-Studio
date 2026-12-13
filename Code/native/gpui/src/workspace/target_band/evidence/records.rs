//! @brief 저장 개정과 현재 적용 이력을 대조하고 선택한 명령의 전후 값을 별도 표에 표시한다.

use super::{
    Evidence, Uuid, Value, Workspace, alert, compare, control, focus, json, label, rows, table_with_spans, text,
};
use gpui::{Context, Div, div, prelude::*, rgb};

/// @brief 행 수와 문맥, 개정과 대상이 일치하지 않으면 잘못된 이름·사유를 붙이지 않는다.
pub(super) fn matches_target(report: &Value, target: Uuid, saved: Uuid, head: Uuid) -> bool
{
    let history = rows(&report["history"]);
    let contexts = rows(&report["history_context"]);
    report["saved_revision"] == json!(saved) && report["history_revision"] == json!(head)
        && report["records"][0].is_object()
        && history.len() == contexts.len()
        && report["history_total"].as_u64().is_some_and(|count| count >= history.len() as u64)
        && contexts.iter().all(|context| context["target_id"] == json!(target))
}

/// @brief 공개 이력의 최근 순서와 각 행의 원래 개정·접수 시각을 유지한다.
fn history_row(index: usize, row: &Value, context: &Value) -> (String, Vec<String>)
{
    let action = match row[2].as_str()
    {
        Some("target.set") => "목표 저장",
        Some("target.remove") => "목표 삭제",
        Some("target.constraints.set") => "목표 제약 변경",
        _ => "목표 변경",
    };
    let reason = context["reason"].as_str().filter(|reason| !reason.is_empty()).unwrap_or("사유 미기록");
    let date = context["timestamp"].as_str().filter(|date| !date.is_empty()).unwrap_or("시각 미기록");
    (format!("target-history-row-{index}"), vec![
        text(&row[0]).to_owned(), text(&row[1]).to_owned(), format!("{action}\n{reason}"), date.to_owned(),
    ])
}

impl Evidence
{
    /// @brief 최초 채택, 이전 사용자 변경과 최신 변경을 같은 목표 안에서 이동한다.
    pub(super) fn history(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let rows = rows(&report["history"]);
        let count = report["history_total"].as_u64().unwrap_or_default();
        let mut panel = div().min_w_0().flex().flex_col().gap_2()
            .child(label("target-history-scope", "현재 적용 이력 · 읽기 전용 · 이전 개정 보존".to_owned()));
        if rows.is_empty()
        {
            return panel.child(label("target-history-empty", "기록된 목표 편집이 없습니다.".to_owned()));
        }
        let context = &report["history_context"][self.change];
        let mut steps = div().flex().flex_wrap().items_center().gap_2()
            .child(label("target-history-count", format!("최근 {}건 · 총 {count}건", rows.len())))
            .child(label("target-history-change-index", format!("{}번째 선택 · 총 {}건", self.change + 1, rows.len())));
        for (slot, id, title, position) in [
            (0, "target-history-newer", "새 변경", self.change.checked_sub(1)),
            (1, "target-history-older", "이전 변경", Some(self.change + 1)),
        ]
        {
            let Some(position) = position.filter(|value| *value < rows.len()) else
            {
                continue;
            };
            let count = rows.len();
            let button = focus::command(control(id, title, 140 + slot as isize), self, cx, move |workspace, _, _|
            {
                let view = workspace.target_band.as_mut()?.evidence.as_mut()?;
                let report = view.report.as_ref().ok()?;
                view.pair = compare::read(&workspace.project, report, view.target, position);
                view.change = position;
                Some(focus::step_focus(&view.focus.changes, slot == 1, position, count))
            });
            steps = steps.child(self.focus.changes[slot].track(button));
        }
        let table = rows.iter().enumerate().map(|(index, row)|
        {
            history_row(index, row, &report["history_context"][index])
        }).collect();
        panel = panel.child(steps)
            .child(label("target-history-change-reason", context["reason"].as_str()
                .filter(|reason| !reason.is_empty()).unwrap_or("사유 미기록").to_owned()).p_1().bg(rgb(0xe7f1ff)))
            .child(label("target-history-change-revisions", format!("{} → {}",
                text(&rows[self.change][0]), text(&rows[self.change][1]))));
        panel = match &self.pair
        {
            Ok(changes) =>
            {
                let lines = changes.iter().map(|change|
                {
                    let state = match change.changed
                    {
                        true => "변경",
                        false => "유지",
                    };
                    (format!("target-history-diff-{}", change.id), vec![
                        change.title.to_owned(), change.before.clone(), change.after.clone(), state.to_owned(),
                    ])
                }).collect();
                panel.child(table_with_spans("target-history-differences", "선택한 변경 전후의 목표 입력",
                    &["항목", "변경 전", "변경 후", "상태"], &[2, 3, 3, 1], lines))
            }
            Err(error) => panel.child(alert("target-history-pair-error", error)),
        };
        panel.child(table_with_spans("target-history-table", "목표 변경의 개정과 사유",
            &["이전 개정", "변경 개정", "명령과 사유", "접수 시각"], &[2, 2, 3, 2], table))
    }
}
