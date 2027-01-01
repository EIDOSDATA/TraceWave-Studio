//! @brief 저장 목표의 원문을 선택해 해석 대역과 달라지는 항목을 확인한다.

use super::{Workspace, band_adoption::{AdoptionDraft, AdoptionKind, SAVE_FIRST}, control, frequency::{band_comparison_rows, first_difference},
    label, named_control, rows, section_title, table_with_spans, text, uuid};
use crate::workspace::{FocusTarget, scroll_focus};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Result;
use uuid::Uuid;

pub(super) struct TargetComparison
{
    report: Option<Result<Value>>,
    adoption_basis: Option<(Uuid, Uuid)>,
    pub(super) draft: Option<AdoptionDraft>,
    open: FocusHandle,
    close: FocusHandle,
    request: Uuid,
    detail: FocusTarget,
    pub(super) adopt: FocusHandle,
    open_anchor: ScrollAnchor,
    panel_anchor: ScrollAnchor,
    adopt_anchor: ScrollAnchor,
    _scroll: [Subscription; 3],
}

impl TargetComparison
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let open = cx.focus_handle().tab_index(42).tab_stop(true);
        let close = cx.focus_handle().tab_index(43).tab_stop(true);
        let detail = FocusTarget::new(80, window, cx);
        let adopt = cx.focus_handle().tab_index(81).tab_stop(true);
        let open_anchor = ScrollAnchor::for_handle(scroll.clone());
        let panel_anchor = ScrollAnchor::for_handle(scroll.clone());
        let adopt_anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = [
            scroll_focus(&open, &open_anchor, window, cx),
            scroll_focus(&close, &panel_anchor, window, cx),
            scroll_focus(&adopt, &adopt_anchor, window, cx),
        ];
        Self
        {
            report: None, adoption_basis: None, draft: None, open, close, detail, adopt,
            request: Uuid::new_v4(), open_anchor, panel_anchor, adopt_anchor, _scroll: reveal,
        }
    }

    pub(super) fn is_open(&self) -> bool
    {
        self.report.is_some()
    }

    /// @brief 비교 자료는 유지하되 떠난 화면의 선택·닫기·채택 명령을 더 이상 받지 않는다.
    pub(super) fn expire(&mut self)
    {
        self.request = Uuid::new_v4();
    }

    /// @brief 작업 개정 갱신만으로는 사용자가 입력하던 이름과 목표를 버리지 않는다.
    pub(super) fn clear(&mut self)
    {
        if self.draft.is_some()
        {
            return;
        }
        self.expire();
        self.report = None;
        self.adoption_basis = None;
    }

    pub(super) fn open_button(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        div().id("solver-target-comparison-action").anchor_scroll(Some(self.open_anchor.clone())).flex()
            .child(control("solver-target-comparison-open", "목표 대역 변경안 보기", 42).track_focus(&self.open)
                .on_click(cx.listener(|view, _, window, cx| view.open_solver_target_comparison(window, cx))))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Option<gpui::Stateful<Div>>
    {
        let report = self.report.as_ref()?;
        let request = self.request;
        let panel = div().id(format!("solver-target-comparison-{request}")).accessibility_id("solver-target-comparison")
            .anchor_scroll(Some(self.panel_anchor.clone())).role(Role::Group).aria_label("목표 대역 변경안")
            .flex().flex_col().gap_2().child(section_title("목표 대역 변경안"))
            .child(div().flex().child(control("solver-target-comparison-close", "변경안 닫기", 43).track_focus(&self.close)
                .on_click(cx.listener(move |view, _, window, cx| view.close_solver_target_comparison(request, window, cx)))));
        let report = match report
        {
            Ok(report) => report,
            Err(error) =>
            {
                let message = error.to_string();
                return Some(panel.child(div().id("solver-target-comparison-error").role(Role::Alert)
                    .aria_label(message.clone()).child(message)));
            }
        };
        let targets = rows(&report["targets"]);
        if targets.is_empty()
        {
            return Some(panel.child(label("solver-target-comparison-empty", "저장한 목표가 없습니다.".to_owned())));
        }
        let active = uuid(&report["target"]["id"]);
        let options = div().id("solver-target-comparison-options").accessibility_id("solver-target-comparison-options")
            .role(Role::Group).aria_label("저장한 목표").flex().flex_wrap().gap_2()
            .children(targets.iter().enumerate().filter_map(|(index, row)| {
                let id = uuid(&row["id"])?;
                let selected = active == Some(id);
                Some(named_control(format!("solver-target-choice-{id}"), text(&row["name"]).to_owned(), 44 + index as isize)
                    .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| view.select_solver_target_comparison(request, id, window, cx))))
            }));
        Some(panel.child(label("solver-target-comparison-revision", format!("저장 개정 {}", text(&report["revision_id"]))))
            .when(self.draft.is_none(), |pane| pane.child(options))
            .when(active.is_some(), |pane| pane.child(self.comparison_detail(report)))
            .when(active.is_some() && !report["blocking"].is_object() && self.draft.is_none(), |pane|
            {
                if self.adoption_basis.is_none()
                {
                    return pane.child(label("solver-target-adoption-unsaved", SAVE_FIRST.to_owned()));
                }
                pane.child(div().id("solver-target-adoption-action").anchor_scroll(Some(self.adopt_anchor.clone())).flex()
                    .child(control("solver-target-adoption-open", "새 조건으로 채택", 81).track_focus(&self.adopt)
                        .on_click(cx.listener(move |view, _, window, cx| view.open_solver_target_adoption(request, window, cx)))))
            })
            .when_some(self.draft.as_ref(), |pane, draft| pane.child(draft.render(cx))))
    }

    /// @brief 선택한 목표의 원본 개정, 표시 단위, 출처와 차이의 첫 위치를 표시한다.
    fn comparison_detail(&self, report: &Value) -> Div
    {
        let comparison = &report["comparison"];
        let data = band_comparison_rows("solver-target-compare", &report["current"], &report["candidate"], comparison);
        let target = &report["target"];
        let start_unit = text(&target["start"]["display_unit"]);
        let stop_unit = text(&target["stop"]["display_unit"]);
        let units = if start_unit == stop_unit { format!("목표 원문 단위 {start_unit}") }
            else { format!("원문 단위 · 시작 {start_unit} · 끝 {stop_unit}") };
        let references = rows(&target["source_refs"]).iter().chain(rows(&target["start"]["source_refs"]))
            .chain(rows(&target["stop"]["source_refs"])).filter_map(Value::as_str).collect::<std::collections::BTreeSet<_>>();
        let difference = first_difference(comparison, "목표");
        let diagnostic = &report["blocking"];
        self.detail.track_section(div().id("solver-target-comparison-result").accessibility_id("solver-target-comparison-result")
            .role(Role::Group)
            .aria_label("해석 조건과 목표 대역 비교 결과").flex().flex_col().gap_2()
            .child(label("solver-target-comparison-source", format!("목표 {} · 원본 개정 {}",
                text(&target["name"]), text(&target["revision_id"]))))
            .child(label("solver-target-comparison-units", units))
            .when(diagnostic.is_object(), |pane| {
                let mut error = format!("{} {}", text(&diagnostic["code"]), text(&diagnostic["message_ko"]));
                if let Some(path) = diagnostic["details"]["field_path"].as_str()
                {
                    error.push_str(&format!(" · {path}"));
                }
                pane.child(div().id("solver-target-comparison-blocked").accessibility_id("solver-target-comparison-blocked")
                    .role(Role::Alert).aria_label(error.clone()).child(error))
            })
            .children(references.into_iter().enumerate().map(|(index, source)|
                label(format!("solver-target-comparison-source-{index}"), source.to_owned())))
            .child(table_with_spans("solver-target-comparison-table", "현재 대역과 선택 목표",
                &["항목", "해석 조건", "저장 목표", "비교"], &[2, 2, 2, 1], data))
            .when_some(difference, |pane, difference| pane.child(label("solver-target-comparison-first-point", difference)))
            .when(!diagnostic.is_object(), |pane| pane.child(label("solver-target-comparison-valid", "저장 조건의 주파수 검사를 통과했습니다.".to_owned()))))
    }
}

impl Workspace
{
    fn open_solver_target_comparison(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
        view.frequency.leave();
        view.target_comparison.expire();
        view.target_comparison.adoption_basis = None;
        view.target_comparison.report = Some(self.project.desktop_solver_target_comparison(revision, condition, None));
        view.target_comparison.close.focus(window, cx);
        cx.notify();
    }

    /// @brief 초안이 열렸거나 이전 화면에서 온 선택이면 현재 입력과 초점을 건드리지 않는다.
    fn select_solver_target_comparison(&mut self, request: Uuid, target: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        if !view.target_comparison.is_open() || view.target_comparison.request != request
            || view.target_comparison.draft.is_some() || view.historical.is_open()
        {
            return;
        }
        view.target_comparison.expire();
        view.target_comparison.adoption_basis = view.can_adopt_band(&self.project).then_some((revision, condition));
        view.target_comparison.report = Some(self.project.desktop_solver_target_comparison(revision, condition, Some(target)));
        let comparison = &view.target_comparison;
        if comparison.report.as_ref().is_some_and(|entry| entry.is_ok())
        {
            comparison.detail.focus_after_layout(&self.scroll, window, cx);
        }
        cx.notify();
    }

    /// @brief 늦게 도착한 채택 요청으로 이미 열린 초안을 교체하지 않는다.
    fn open_solver_target_adoption(&mut self, request: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        if view.target_comparison.request != request || view.target_comparison.draft.is_some() || view.historical.is_open()
        {
            return;
        }
        if !view.can_adopt_band(&self.project) || view.target_comparison.adoption_basis != Some((revision, condition))
        {
            view.target_comparison.adoption_basis = None;
            cx.notify();
            return;
        }
        let Some(Ok(report)) = &view.target_comparison.report else
        {
            return;
        };
        let Some(target) = uuid(&report["target"]["id"]).filter(|_| !report["blocking"].is_object()) else
        {
            return;
        };
        let draft = AdoptionDraft::new(revision, condition, target, AdoptionKind::Target, &self.scroll, window, cx);
        draft.focus(window, cx);
        view.target_comparison.expire();
        view.target_comparison.draft = Some(draft);
        cx.notify();
    }

    fn close_solver_target_comparison(&mut self, request: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.conditions.as_ref().is_some_and(|view| view.target_comparison.request == request && view.target_comparison.is_open())
            || !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        if let Some(view) = &mut self.conditions
        {
            view.target_comparison.clear();
            view.target_comparison.open.focus(window, cx);
            cx.notify();
        }
    }
}
