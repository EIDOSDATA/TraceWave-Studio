//! @brief 과거 결과의 원래 주파수와 구성 개정을 선택한 저장 조건에 대조한다.

use super::{Workspace, band_adoption::{AdoptionDraft, AdoptionKind, SAVE_FIRST}, control, frequency::{band_comparison_rows, first_difference},
    label, named_control, rows, section_title, table_with_spans, text, uuid};
use crate::workspace::scroll_focus;
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Result;
use uuid::Uuid;

const RESULTS_PAGE: usize = 8;
const CONFIG_PAGE: usize = 12;

pub(super) struct HistoricalComparison
{
    opened: bool,
    selected: Option<Uuid>,
    report: Option<Result<Value>>,
    adoption_basis: Option<(Uuid, Uuid)>,
    pub(super) draft: Option<AdoptionDraft>,
    results_offset: usize,
    configuration_offset: usize,
    open: FocusHandle,
    close: FocusHandle,
    detail: FocusHandle,
    pub(super) adopt: FocusHandle,
    result_pages: [FocusHandle; 2],
    config_pages: [FocusHandle; 2],
    open_anchor: ScrollAnchor,
    choices_anchor: ScrollAnchor,
    detail_anchor: ScrollAnchor,
    config_anchor: ScrollAnchor,
    adopt_anchor: ScrollAnchor,
    _scroll: Vec<Subscription>,
}

impl HistoricalComparison
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let open_anchor = ScrollAnchor::for_handle(scroll.clone());
        let choices_anchor = ScrollAnchor::for_handle(scroll.clone());
        let detail_anchor = ScrollAnchor::for_handle(scroll.clone());
        let config_anchor = ScrollAnchor::for_handle(scroll.clone());
        let adopt_anchor = ScrollAnchor::for_handle(scroll.clone());
        let mut subscriptions = Vec::new();
        let mut focus = |tab, anchor: &ScrollAnchor| {
            let handle = cx.focus_handle().tab_index(tab).tab_stop(true);
            subscriptions.push(scroll_focus(&handle, anchor, window, cx));
            handle
        };
        let open = focus(43, &open_anchor);
        let close = focus(43, &choices_anchor);
        let result_pages = std::array::from_fn(|index| focus(44 + index as isize, &choices_anchor));
        let detail = focus(54, &detail_anchor);
        let config_pages = std::array::from_fn(|index| focus(55 + index as isize, &config_anchor));
        let adopt = focus(57, &adopt_anchor);
        Self
        {
            opened: false, selected: None, report: None, adoption_basis: None, draft: None,
            results_offset: 0, configuration_offset: 0, open, close, detail, adopt, result_pages, config_pages,
            open_anchor, choices_anchor, detail_anchor, config_anchor, adopt_anchor, _scroll: subscriptions,
        }
    }

    pub(super) fn is_open(&self) -> bool
    {
        self.opened
    }

    /// @brief 채택 초안을 편집 중이면 해당 실행의 원문과 표시 위치를 함께 유지한다.
    pub(super) fn clear(&mut self)
    {
        if self.draft.is_some()
        {
            return;
        }
        self.opened = false;
        self.selected = None;
        self.report = None;
        self.adoption_basis = None;
        self.results_offset = 0;
        self.configuration_offset = 0;
    }

    pub(super) fn open_button(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        div().id("solver-historical-open-anchor").anchor_scroll(Some(self.open_anchor.clone())).flex()
            .child(control("solver-historical-open", "과거 해석 조건 비교", 43).track_focus(&self.open)
                .on_click(cx.listener(|view, _, window, cx| view.open_solver_history(window, cx))))
    }

    pub(super) fn render(&self, results: &[Value], cx: &mut Context<Workspace>) -> Option<Div>
    {
        if !self.opened
        {
            return None;
        }
        let choices = div().id("solver-historical-choices").anchor_scroll(Some(self.choices_anchor.clone()))
            .flex().flex_col().gap_2()
            .child(section_title("과거 해석 조건 비교"))
            .child(div().flex().child(control("solver-historical-close", "비교 닫기", 43).track_focus(&self.close)
                .on_click(cx.listener(|view, _, window, cx| view.close_solver_history(window, cx)))));
        if results.is_empty() && self.draft.is_none()
        {
            return Some(div().child(choices.child(label("solver-historical-empty", "비교할 완료 해석이 없습니다.".to_owned()))));
        }
        let choices = choices.when(self.draft.is_none(), |choices| choices.child(self.result_choices(results, cx)));
        let panel = div().flex().flex_col().gap_3().child(choices);
        Some(match &self.report
        {
            Some(Ok(report)) => panel.child(self.details(report, cx))
                .when(report.get("historical").is_some(), |pane| pane.child(self.adoption(report, cx))),
            Some(Err(error)) =>
            {
                let error = format!("과거 해석의 원래 입력을 열 수 없습니다. {error}");
                panel.child(div().id("solver-historical-error").accessibility_id("solver-historical-error")
                    .role(Role::Alert).aria_label(error.clone()).child(error))
            }
            None => panel,
        })
    }

    fn result_choices(&self, results: &[Value], cx: &mut Context<Workspace>) -> Div
    {
        let start = self.results_offset.min(results.len().saturating_sub(1) / RESULTS_PAGE * RESULTS_PAGE);
        let end = (start + RESULTS_PAGE).min(results.len());
        div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_2()
                .child(label("solver-historical-result-page", format!("{}~{end}번 · 총 {}개", start + 1, results.len())))
                .when(start > 0, |pane| pane.child(control("solver-historical-result-prev", "이전 해석 결과", 44)
                    .track_focus(&self.result_pages[0]).on_click(cx.listener(|view, _, window, cx| view.page_solver_history_results(false, window, cx)))))
                .when(end < results.len(), |pane| pane.child(control("solver-historical-result-next", "다음 해석 결과", 45)
                    .track_focus(&self.result_pages[1]).on_click(cx.listener(|view, _, window, cx| view.page_solver_history_results(true, window, cx))))))
            .child(div().id("solver-historical-results").role(Role::Group).aria_label("과거 해석 결과").flex().flex_wrap().gap_2()
                .children(results[start..end].iter().enumerate().filter_map(|(index, result)| {
                    let id = uuid(&result["id"])?;
                    let selected = self.selected == Some(id);
                    let short = id.simple().to_string();
                    Some(named_control(format!("solver-historical-result-{id}"), format!("{} · {}", text(&result["name"]), &short[..8]),
                        46 + index as isize).aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, window, cx| view.select_solver_history(id, 0, window, cx))))
                })))
    }

    fn details(&self, report: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let history = &report["result"];
        let band = report.get("historical");
        let pane = div().id("solver-historical-detail").accessibility_id("solver-historical-detail")
            .anchor_scroll(Some(self.detail_anchor.clone())).track_focus(&self.detail).role(Role::Group)
            .aria_label("과거 해석과 저장 조건 대조").flex().flex_col().gap_2()
            .child(label("solver-historical-condition-revision", format!("선택 조건 입력 개정 {}", text(&report["condition_revision_id"]))))
            .child(label("solver-historical-source-revision", format!("과거 실행 입력 개정 {}", text(&history["revision_id"]))))
            .child(label("solver-historical-artifact", format!("결과 ID {}", text(&history["id"]))))
            .when_some(band, |pane, band| {
                let compare = &report["comparison"];
                let data = band_comparison_rows("solver-history-band", &report["current"], band, compare);
                pane.child(table_with_spans("solver-history-band", "저장 조건과 과거 대역", &["항목", "저장 조건", "과거 실행", "비교"],
                    &[2, 2, 2, 1], data))
                    .when_some(first_difference(compare, "과거 실행"), |pane, value| pane.child(label("solver-historical-first-point", value)))
            });
        pane.when(band.is_none(), |pane| pane.child(label("solver-historical-band-unavailable", "과거 주파수 원문을 확인할 수 없습니다.".to_owned())))
            .child(self.configuration(&history["configuration"], cx))
    }

    fn adoption(&self, report: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let pane = div().id("solver-executed-adoption-action").anchor_scroll(Some(self.adopt_anchor.clone())).flex().flex_col().gap_2();
        if let Some(draft) = &self.draft
        {
            return pane.child(draft.render(cx));
        }
        if let Some(diagnostic) = report.get("blocking")
        {
            let mut message = format!("{} {}", text(&diagnostic["code"]), text(&diagnostic["message_ko"]));
            if let Some(path) = diagnostic["details"]["field_path"].as_str()
            {
                message.push_str(&format!(" · {path}"));
            }
            return pane.child(div().id("solver-executed-adoption-blocked").accessibility_id("solver-executed-adoption-blocked")
                .role(Role::Alert).aria_label(message.clone()).child(message));
        }
        if self.adoption_basis.is_none()
        {
            return pane.child(label("solver-executed-adoption-unsaved", SAVE_FIRST.to_owned()));
        }
        pane.child(div().flex().child(control("solver-executed-adoption-open", "과거 대역을 새 조건으로 재사용", 57)
            .track_focus(&self.adopt).on_click(cx.listener(|view, _, window, cx| view.open_solver_executed_adoption(window, cx)))))
    }

    /// @brief 두 입력 개정의 급전·설치·정합 차이만 요청 순서로 읽는다.
    fn configuration(&self, configuration: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let pane = div().id("solver-historical-config").anchor_scroll(Some(self.config_anchor.clone()))
            .flex().flex_col().gap_2().child(section_title("입력 구성 비교"));
        if let Some(reason) = configuration["unavailable"].as_str()
        {
            return pane.child(label("solver-historical-config-unavailable", reason.to_owned()));
        }
        let total = configuration["total"].as_u64().unwrap_or_default() as usize;
        if total == 0
        {
            return pane.child(label("solver-historical-config-equal", "급전·설치·정합 구성의 비교 항목이 같습니다.".to_owned()));
        }
        let items = rows(&configuration["items"]);
        let cell = |row: &Value, name: &str, flag: &str| {
            if row[flag] != true
            {
                return "없음".to_owned();
            }
            match &row[name]
            {
                Value::Null => "미정".to_owned(),
                Value::String(value) => value.clone(),
                Value::Bool(value) => if *value { "예" } else { "아니오" }.to_owned(),
                value => value.to_string(),
            }
        };
        let data = items.iter().enumerate().map(|(index, row)| {
            let number = self.configuration_offset + index;
            (format!("solver-historical-config-{number}"), vec![text(&row["name"]).to_owned(), text(&row["label"]).to_owned(),
                cell(row, "current", "current_exists"), cell(row, "source", "source_exists")])
        }).collect();
        let start = self.configuration_offset;
        pane.child(div().flex().flex_wrap().gap_2()
            .child(label("solver-historical-config-page", format!("{}~{}번 · 총 {total}개", start + 1, start + items.len())))
            .when(start > 0, |pane| pane.child(control("solver-historical-config-prev", "이전 구성 차이", 55)
                .track_focus(&self.config_pages[0]).on_click(cx.listener(|view, _, window, cx| view.page_solver_history_configuration(false, window, cx)))))
            .when(configuration["next_offset"].is_number(), |pane| pane.child(control("solver-historical-config-next", "다음 구성 차이", 56)
                .track_focus(&self.config_pages[1]).on_click(cx.listener(|view, _, window, cx| view.page_solver_history_configuration(true, window, cx))))))
            .child(table_with_spans("solver-historical-config-table", "구성 차이", &["대상", "항목", "저장 조건", "과거 실행"],
                &[2, 2, 2, 2], data))
    }
}

impl Workspace
{
    fn open_solver_history(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        if let Some(view) = &mut self.conditions
        {
            view.historical.opened = true;
            view.historical.close.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 현재 선택한 저장 조건과 봉인한 원본을 함께 대조한 경우에만 채택을 시작한다.
    fn open_solver_executed_adoption(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        if view.historical.draft.is_some() || view.target_comparison.is_open()
        {
            return;
        }
        if !view.can_adopt_band(&self.project) || view.historical.adoption_basis != Some((revision, condition))
        {
            view.historical.adoption_basis = None;
            cx.notify();
            return;
        }
        let Some(Ok(report)) = &view.historical.report else
        {
            return;
        };
        let Some(result) = view.historical.selected.filter(|_| report["historical"].is_object() && report.get("blocking").is_none()) else
        {
            return;
        };
        let draft = AdoptionDraft::new(revision, condition, result, AdoptionKind::Executed, &self.scroll, window, cx);
        draft.focus(window, cx);
        view.historical.draft = Some(draft);
        cx.notify();
    }

    fn close_solver_history(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        if let Some(view) = &mut self.conditions
        {
            view.historical.clear();
            view.historical.open.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 다른 실행이나 구성 페이지를 다시 읽기 전에 미적용 이름을 확인한다.
    fn select_solver_history(&mut self, result: Uuid, offset: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        if !view.historical.is_open()
        {
            return;
        }
        view.historical.adoption_basis = view.can_adopt_band(&self.project).then_some((revision, condition));
        view.historical.selected = Some(result);
        view.historical.configuration_offset = offset;
        view.historical.report = Some(self.project.desktop_solver_historical_comparison(revision, condition, result, offset));
        cx.notify();
    }

    fn page_solver_history_results(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let history = &mut view.historical;
        let total = rows(&view.report["results"]).len();
        let last = total.saturating_sub(1) / RESULTS_PAGE * RESULTS_PAGE;
        history.results_offset = if forward { (history.results_offset + RESULTS_PAGE).min(last) }
            else { history.results_offset.saturating_sub(RESULTS_PAGE) };
        if history.results_offset == 0
        {
            history.result_pages[1].focus(window, cx);
        }
        else if history.results_offset == last
        {
            history.result_pages[0].focus(window, cx);
        }
        cx.notify();
    }

    fn page_solver_history_configuration(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        let Some(view) = &self.conditions else
        {
            return;
        };
        let history = &view.historical;
        let Some(Ok(report)) = &history.report else
        {
            return;
        };
        let Some(result) = history.selected else
        {
            return;
        };
        let configuration = &report["result"]["configuration"];
        let total = configuration["total"].as_u64().unwrap_or_default() as usize;
        let next = if forward { configuration["next_offset"].as_u64().map(|index| index as usize) }
            else { Some(history.configuration_offset.saturating_sub(CONFIG_PAGE)) };
        if let Some(next) = next
        {
            if next == 0 || next + CONFIG_PAGE >= total
            {
                history.config_pages[usize::from(next == 0)].focus(window, cx);
            }
            self.select_solver_history(result, next, window, cx);
        }
    }
}
