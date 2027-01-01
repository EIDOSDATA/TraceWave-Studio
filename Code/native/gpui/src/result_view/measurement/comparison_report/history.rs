//! @brief 보고서 생성 개정과 SHA-256을 매번 검증하고 마지막 페이지와 이력 목록에 초점을 복원한다.

use super::{Navigation, PAGE_SIZE, Tab, Workspace, array, conditions, focus, identity, integer, report_points,
    samples::evidence, section_title, status, text, trigger};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, control, named_control};
use gpui::{Context, Div, FocusHandle, ScrollHandle, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section
{
    Points,
    Conditions,
    Evidence,
}

pub(super) struct History
{
    reference: Value,
    summary: Value,
    page: Value,
    section: Section,
    from_list: bool,
    sections: [FocusTarget; 3],
    pages: [FocusTarget; 2],
}

impl History
{
    pub(super) fn new(project: &Project, reference: Value, from_list: bool, _scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let summary = section(project,&reference,"summary",0)?;
        let page = section(project,&reference,"points",0)?;
        Ok(Self {reference,summary,page,section:Section::Points,from_list,
            sections:[75, 76, 77].map(|order| FocusTarget::new(order, window, cx)),
            pages:[79, 80].map(|order| FocusTarget::new(order, window, cx))})
    }

    pub(super) fn render(&self, back: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let back_label = if self.from_list
        {
            "측정 기록으로 돌아가기"
        }
        else
        {
            "비교로 돌아가기"
        };
        let mut panel = div().flex().flex_col().gap_2()
            .child(section_title("봉인된 비교 보고서"))
            .child(status("comparison-report-summary",format!("{} · 생성 개정 {}",text(&self.summary["name"]),text(&self.reference["revision_id"]))))
            .child(status("comparison-report-origin",format!("비교 사유 {}",text(&self.summary["input"]["reason"]))))
            .child(status("comparison-report-totals",format!("복소 표본 {}개 · 조건 {}행",
                integer(&self.summary["comparison"]["total"]),integer(&self.summary["comparison"]["condition_count"]))))
            .child(trigger(control("comparison-report-back", back_label, 72).track_focus(back), cx, back_to_list));
        let choices = [(Section::Points, "comparison-report-points", "복소 표본"),
            (Section::Conditions, "comparison-report-conditions", "당시 조건"),
            (Section::Evidence, "comparison-report-evidence", "원본과 계산 영수증")];
        let mut tabs = div().flex().flex_wrap().gap_2();
        for (index, (choice, id, title)) in choices.into_iter().enumerate()
        {
            let button = control(id, title, 75 + index as isize).when(self.section == choice, |button|
            {
                button.aria_label(format!("{title} · 선택됨")).bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce))
            });
            tabs = tabs.child(self.sections[index].track(command(button, cx, move |view, project|
            {
                show_section(&mut view.comparison.report, project, choice, index, 0, None)
            })));
        }
        panel = panel.child(tabs);
        if self.section == Section::Evidence
        {
            return panel.child(evidence(&self.summary));
        }
        let page = &self.page;
        let choice = self.section;
        let offset = integer(&page["offset"]);
        let total = integer(&page["total"]);
        let rows = array(&page["items"]);
        let next = page["next_offset"].as_u64();
        let start = if rows.is_empty()
        {
            0
        }
        else
        {
            offset + 1
        };
        let mut row = div().flex().flex_wrap().items_center().gap_2()
            .child(status("comparison-report-range", format!("{start}~{}번 · 총 {total}건", offset + rows.len())));
        let previous = (offset > 0).then(|| offset.saturating_sub(PAGE_SIZE));
        let pages = [("comparison-report-prev", "이전 보고서 페이지", previous),
            ("comparison-report-next", "다음 보고서 페이지", next.map(|start| start as usize))];
        for (index, (id, title, start)) in pages.into_iter().enumerate()
        {
            if let Some(start) = start
            {
                let button = control(id, title, 79 + index as isize);
                row = row.child(self.pages[index].track(command(button, cx, move |view, project|
                {
                    let tab = usize::from(choice == Section::Conditions);
                    show_section(&mut view.comparison.report, project, choice, tab, start, Some(index))
                })));
            }
        }
        panel = panel.child(row);
        if choice == Section::Conditions
        {
            return panel.child(conditions(rows));
        }
        panel.child(report_points(rows, offset, &self.summary["comparison"]["measurement_context"]))
    }
}

pub(super) fn list(items: &Value, navigation: &Navigation, cx: &mut Context<Workspace>) -> Div
{
    let rows = array(items);
    let mut buttons = div().flex().flex_wrap().gap_2();
    for (index, row) in rows.iter().enumerate()
    {
        let reference = row["record_ref"].clone();
        let title = format!("{} 보고서 열기", text(&row["name"]));
        let button = named_control(format!("measurement-comparison-history-{index}"), title, 125 + index as isize);
        let button = trigger(button, cx, move |workspace, window, cx| open(workspace, &reference, window, cx));
        buttons = buttons.child(navigation.reports[index].track(button));
    }
    div().flex().flex_col().gap_2().when(!rows.is_empty(), |panel|
    {
        panel.child(section_title("측정 비교 보고서")).child(buttons)
    })
}

fn open(workspace: &mut Workspace, reference: &Value, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let next = workspace.update_results(|view,project|
    {
        let report = &mut view.comparison.report;
        if report.draft.is_some()
        {
            view.tab = Tab::Compare;
            return report.draft.as_ref().map(|draft| draft.name.handle(cx));
        }
        match History::new(project,reference.clone(),true,&scroll,window,cx)
        {
            Ok(history) =>
            {
                view.tab = Tab::Compare;
                view.measurement.notice = None;
                report.history = Some(history);
                report.notice = None;
                scroll.set_offset(Default::default());
                Some(report.back.clone())
            }
            Err(error) =>
            {
                view.measurement.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    focus(next,window,cx);
}

fn back_to_list(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view,project|
    {
        let report = &mut view.comparison.report;
        let history = report.history.take()?;
        report.notice = None;
        if history.from_list
        {
            view.tab = Tab::Measurement;
            view.measurement.open(project, view.scope);
            if let Some(index) = report_position(&view.measurement.page["comparisons"], &history.reference)
                && let Some(target) = view.measurement.navigation.reports.get(index)
            {
                return Some(target.handle());
            }
            return view.measurement.entry_handle();
        }
        Some(report.prepare.clone())
    }).flatten();
    focus(next,window,cx);
}

/// @brief 보고서 순번이 바뀌면 고정한 생성 개정과 SHA까지 같은 항목으로만 돌아간다.
fn report_position(rows: &Value, reference: &Value) -> Option<usize>
{
    array(rows).iter().position(|row| row["record_ref"] == *reference)
}

/// @brief 증거 탭도 디스크의 고정 보고서를 다시 확인하며 실패한 조회로 과거 표본을 덮지 않는다.
fn show_section(
    report: &mut super::ReportView, project: &Project, choice: Section, tab: usize, offset: usize, direction: Option<usize>,
) -> Option<FocusHandle>
{
    let history = report.history.as_mut()?;
    let key = match choice
    {
        Section::Points => "points",
        Section::Conditions => "conditions",
        Section::Evidence => "summary",
    };
    match section(project, &history.reference, key, offset)
    {
        Ok(page) =>
        {
            report.notice = None;
            history.section = choice;
            if choice == Section::Evidence
            {
                history.summary = page;
            }
            else
            {
                history.page = page;
            }
            if let Some(index) = direction.and_then(|index| page_target(&history.page, index))
            {
                return Some(history.pages[index].handle());
            }
            Some(history.sections[tab].handle())
        }
        Err(error) =>
        {
            report.notice = Some((error.to_string(), true));
            Some(history.sections[tab].handle())
        }
    }
}

fn page_target(page: &Value, direction: usize) -> Option<usize>
{
    let previous = integer(&page["offset"]) > 0;
    let next = page["next_offset"].is_u64();
    match (previous, next)
    {
        (true, true) => Some(direction),
        (true, false) => Some(0),
        (false, true) => Some(1),
        (false, false) => None,
    }
}

fn section(project: &Project, reference: &Value, section: &str, offset: usize) -> Result<Value>
{
    let revision = identity(&reference["revision_id"])?;
    let id = identity(&reference["id"])?;
    let digest = reference["sha256"].as_str().ok_or(Error::Integrity("비교 보고서의 SHA-256이 없습니다."))?;
    let request = json!({"collection":"comparisons","section":section,"offset":offset,"limit":PAGE_SIZE});
    project.read_measurement_history(revision,id,digest,&request)
}


#[cfg(test)]
mod tests
{
    use super::{page_target, report_position};
    use serde_json::json;

    /// @brief 같은 이름으로 저장한 보고서도 생성 개정과 해시가 다르면 복귀 대상으로 삼지 않는다.
    #[test]
    fn report_focus_uses_the_current_row_of_the_pinned_report()
    {
        let record = json!({"id":"a","revision_id":"b","sha256":"c"});
        let original = json!({"record_ref":record});
        let other = json!({"record_ref":{"id":"a","revision_id":"d","sha256":"c"}});
        let changed = json!({"record_ref":{"id":"a","revision_id":"b","sha256":"e"}});
        assert_eq!(report_position(&json!([original, other]), &record), Some(0));
        assert_eq!(report_position(&json!([other, original]), &record), Some(1));
        assert_eq!(report_position(&json!([other, changed]), &record), None);
    }

    /// @brief 1,001개 표본과 60개 조건의 끝에는 이전 페이지가 남고 한 페이지뿐이면 섹션으로 돌아간다.
    #[test]
    fn history_uses_only_a_visible_page_button()
    {
        for offset in [1000, 56]
        {
            assert_eq!(page_target(&json!({"offset":offset,"next_offset":null}), 1), Some(0));
        }
        assert_eq!(page_target(&json!({"offset":0,"next_offset":8}), 0), Some(1));
        assert_eq!(page_target(&json!({"offset":8,"next_offset":16}), 1), Some(1));
        assert_eq!(page_target(&json!({"offset":0,"next_offset":null}), 0), None);
    }
}
