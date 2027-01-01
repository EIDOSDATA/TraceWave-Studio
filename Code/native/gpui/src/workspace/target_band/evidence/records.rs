//! @brief 저장 개정과 현재 적용 이력을 대조하고 선택한 명령의 전후 값을 별도 표에 표시한다.

use super::{
    Evidence, Uuid, Value, Workspace, alert, compare, control, focus, json, label, named_control, rows, table_with_spans, text,
};
use gpui::{Context, Div, div, prelude::*, px, rgb};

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
    pub(super) fn history(&self, report: &Value, active: Option<Div>, cx: &mut Context<Workspace>) -> Div
    {
        let rows = rows(&report["history"]);
        let count = report["history_total"].as_u64().unwrap_or_default();
        let mut panel = div().min_w_0().flex().flex_col().gap(px(3.))
            .child(label("target-history-scope", "현재 적용 이력 · 읽기 전용 · 이전 개정 보존".to_owned()));
        if rows.is_empty()
        {
            return panel.child(label("target-history-empty", "기록된 목표 편집이 없습니다.".to_owned()));
        }
        let context = &report["history_context"][self.change];
        let mut steps = div().flex().flex_wrap().items_center().gap_1()
            .when_some(active, |line, target| line.child(target))
            .child(label("target-history-count", format!("최근 {}건 · 총 {count}건", rows.len())))
            .child(label("target-history-change-index", format!("{}번 선택", self.change + 1)));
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
                view.generation = Uuid::new_v4();
                view.change = position;
                view.sample_page = 0;
                let next = focus::step_target(&view.focus.changes, slot == 1, position, count);
                next.reveal_after_layout(&workspace.scroll);
                Some(next.handle())
            });
            steps = steps.child(self.focus.changes[slot].track_section(button));
        }
        let table = rows.iter().enumerate().map(|(index, row)|
        {
            history_row(index, row, &report["history_context"][index])
        }).collect();
        panel = panel.child(steps)
            .when_some(self.pair.as_ref().ok().and_then(|changes| self.sample_changes(changes, cx)),
                |panel, samples| panel.child(samples))
            .child(label("target-history-change-reason", context["reason"].as_str()
                .filter(|reason| !reason.is_empty()).unwrap_or("사유 미기록").to_owned()).p_1().bg(rgb(0xe7f1ff)))
            .child(label("target-history-change-revisions", format!("{} → {}",
                text(&rows[self.change][0]), text(&rows[self.change][1]))));
        panel = match &self.pair
        {
            Ok(changes) =>
            {
                let lines = comparison_rows(changes, self.sample_page);
                panel.child(table_with_spans("target-history-differences", "선택한 변경 전후의 목표 입력",
                    &["항목", "변경 전", "변경 후", "상태"], &[2, 3, 3, 1], lines))
            }
            Err(error) => panel.child(alert("target-history-pair-error", error)),
        };
        panel.child(table_with_spans("target-history-table", "목표 변경의 개정과 사유",
            &["이전 개정", "변경 개정", "명령과 사유", "접수 시각"], &[2, 2, 3, 2], table))
    }
}

const PAGE_SIZE: usize = 5;

/// @brief 명시 표본은 바뀐 행만 다섯 건씩, 다른 입력은 원래 순서대로 이어서 표시한다.
pub(super) fn comparison_rows(changes: &[compare::Difference], page: usize) -> Vec<(String, Vec<String>)>
{
    let samples = changes.iter().filter(|change| change.sample).skip(page * PAGE_SIZE).take(PAGE_SIZE);
    let fields = changes.iter().filter(|change| !change.sample);
    samples.chain(fields).enumerate().map(|(index, change)|
    {
        let state = if change.changed
        {
            "변경"
        }
        else
        {
            "유지"
        };
        let mut id = format!("target-history-diff-{}", change.id);
        if change.sample && index > 0
        {
            id.push_str(&format!("-row-{index}"));
        }
        (id, vec![change.title.to_owned(), change.before.clone(), change.after.clone(), state.to_owned()])
    }).collect()
}

impl Evidence
{
    /// @brief 선택한 변경의 첫 표본을 사유 위에서 읽고 같은 변경 안에서만 다음 쪽으로 이동한다.
    fn sample_changes(&self, changes: &[compare::Difference], cx: &mut Context<Workspace>) -> Option<Div>
    {
        let mut samples = changes.iter().filter(|change| change.sample);
        let total = samples.clone().count();
        let start = self.sample_page * PAGE_SIZE;
        let first = samples.nth(start)?;
        let summary = format!("{} · {} → {}", first.title, first.before, first.after);
        let mut panel = div().min_w_0().flex().flex_col().gap_1();
        if total > 1
        {
            let last = total.min(start + PAGE_SIZE);
            let range = if total <= PAGE_SIZE
            {
                format!("표본 변경 {total}건")
            }
            else if start + 1 == last
            {
                format!("표본 변경 {total}건 중 {last}번째")
            }
            else
            {
                format!("표본 변경 {total}건 중 {}~{last}번째", start + 1)
            };
            let mut steps = div().flex().flex_wrap().gap_1().items_center()
                .child(label("target-history-sample-count", range));
            let pages = total.div_ceil(PAGE_SIZE);
            let page = self.sample_page;
            let history = self.change;
            for (slot, id, title, target) in [
                (0, "target-history-sample-prev", "표본 이전 쪽", page.checked_sub(1)),
                (1, "target-history-sample-next", "표본 다음 쪽", Some(page + 1)),
            ]
            {
                let Some(target) = target.filter(|index| *index < pages) else
                {
                    continue;
                };
                let key = format!("{id}-{}-{}-{history}-{page}", self.target, self.head);
                let control = named_control(key, title, 142 + slot as isize).accessibility_id(id);
                let button = focus::command(control, self, cx, move |workspace, _, _|
                {
                    let view = workspace.target_band.as_mut()?.evidence.as_mut()?;
                    if view.change != history || view.sample_page != page
                    {
                        return None;
                    }
                    view.generation = Uuid::new_v4();
                    view.sample_page = target;
                    let next = focus::step_target(&view.focus.sample_pages, slot == 1, target, pages);
                    next.reveal_after_layout(&workspace.scroll);
                    Some(next.handle())
                });
                steps = steps.child(self.focus.sample_pages[slot].track_section(button));
            }
            panel = panel.child(steps);
        }
        Some(panel.child(label("target-history-sample-change", summary).p_1().bg(rgb(0xe6f2ec))))
    }
}
