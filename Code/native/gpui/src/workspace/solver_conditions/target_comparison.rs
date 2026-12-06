//! @brief 저장 목표의 원문을 선택해 해석 대역과 달라지는 항목을 확인한다.

use super::{Workspace, control, label, named_control, rows, section_title, shown, table_with_spans, text, uuid};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{Error, Result};
use uuid::Uuid;

pub(super) struct TargetComparison
{
    report: Option<Result<Value>>,
    draft: Option<AdoptionDraft>,
    open: FocusHandle,
    close: FocusHandle,
    detail: FocusHandle,
    adopt: FocusHandle,
    open_anchor: ScrollAnchor,
    panel_anchor: ScrollAnchor,
    detail_anchor: ScrollAnchor,
    adopt_anchor: ScrollAnchor,
    _scroll: [Subscription; 4],
}

impl TargetComparison
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let open = cx.focus_handle().tab_index(42).tab_stop(true);
        let close = cx.focus_handle().tab_index(43).tab_stop(true);
        let detail = cx.focus_handle().tab_index(80).tab_stop(true);
        let adopt = cx.focus_handle().tab_index(81).tab_stop(true);
        let open_anchor = ScrollAnchor::for_handle(scroll.clone());
        let panel_anchor = ScrollAnchor::for_handle(scroll.clone());
        let detail_anchor = ScrollAnchor::for_handle(scroll.clone());
        let adopt_anchor = ScrollAnchor::for_handle(scroll.clone());
        let reveal = [
            scroll_focus(&open, &open_anchor, window, cx),
            scroll_focus(&close, &panel_anchor, window, cx),
            scroll_focus(&detail, &detail_anchor, window, cx),
            scroll_focus(&adopt, &adopt_anchor, window, cx),
        ];
        Self { report: None, draft: None, open, close, detail, adopt, open_anchor, panel_anchor, detail_anchor, adopt_anchor, _scroll: reveal }
    }

    pub(super) fn clear(&mut self)
    {
        self.report = None;
        self.draft = None;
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
        let panel = div().id("solver-target-comparison").accessibility_id("solver-target-comparison")
            .anchor_scroll(Some(self.panel_anchor.clone())).role(Role::Group).aria_label("목표 대역 변경안")
            .flex().flex_col().gap_2().child(section_title("목표 대역 변경안"))
            .child(div().flex().child(control("solver-target-comparison-close", "변경안 닫기", 43).track_focus(&self.close)
                .on_click(cx.listener(|view, _, window, cx| view.close_solver_target_comparison(window, cx)))));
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
                    .on_click(cx.listener(move |view, _, _, cx| view.select_solver_target_comparison(id, cx))))
            }));
        Some(panel.child(label("solver-target-comparison-revision", format!("저장 개정 {}", text(&report["revision_id"]))))
            .when(self.draft.is_none(), |pane| pane.child(options))
            .when(active.is_some(), |pane| pane.child(self.comparison_detail(report)))
            .when(active.is_some() && !report["blocking"].is_object() && self.draft.is_none(), |pane| {
                pane.child(div().id("solver-target-adoption-action").anchor_scroll(Some(self.adopt_anchor.clone())).flex()
                    .child(control("solver-target-adoption-open", "새 조건으로 채택", 81).track_focus(&self.adopt)
                        .on_click(cx.listener(|view, _, window, cx| view.open_solver_target_adoption(window, cx)))))
            })
            .when_some(self.draft.as_ref(), |pane, draft| pane.child(draft.render(cx))))
    }

    /// @brief 선택한 목표의 원본 개정, 표시 단위, 출처와 차이의 첫 위치를 표시한다.
    fn comparison_detail(&self, report: &Value) -> gpui::Stateful<Div>
    {
        let current = &report["current"];
        let proposed = &report["candidate"];
        let comparison = &report["comparison"];
        let method = |band: &Value| if band["points"].is_array() { "명시 직접 표본".to_owned() } else { "등간격".to_owned() };
        let items = [
            ("start", "시작 주파수", shown(&current["start"], "Hz"), shown(&proposed["start"], "Hz")),
            ("stop", "끝 주파수", shown(&current["stop"], "Hz"), shown(&proposed["stop"], "Hz")),
            ("count", "표본 수", shown(&current["count"], "개"), shown(&proposed["count"], "개")),
            ("method", "표본 방식", method(current), method(proposed)),
        ];
        let data = items.into_iter().map(|(key, title, current, target)| {
            let change = if comparison[key].as_bool() == Some(true) { "변경" } else { "같음" };
            (format!("solver-target-compare-{key}"), vec![title.to_owned(), current, target, change.to_owned()])
        }).collect();
        let target = &report["target"];
        let start_unit = text(&target["start"]["display_unit"]);
        let stop_unit = text(&target["stop"]["display_unit"]);
        let units = if start_unit == stop_unit { format!("목표 원문 단위 {start_unit}") }
            else { format!("목표 원문 단위 {start_unit} / {stop_unit}") };
        let references = rows(&target["source_refs"]).iter().chain(rows(&target["start"]["source_refs"]))
            .chain(rows(&target["stop"]["source_refs"])).filter_map(Value::as_str).collect::<std::collections::BTreeSet<_>>();
        let difference = &comparison["first_point_difference"];
        let diagnostic = &report["blocking"];
        div().id("solver-target-comparison-result").accessibility_id("solver-target-comparison-result")
            .anchor_scroll(Some(self.detail_anchor.clone())).track_focus(&self.detail).role(Role::Group)
            .aria_label("해석 조건과 목표 대역 비교 결과").flex().flex_col().gap_2()
            .child(label("solver-target-comparison-source", format!("목표 {} · 원본 개정 {}",
                text(&target["name"]), text(&target["revision_id"]))))
            .child(label("solver-target-comparison-units", units))
            .children(references.into_iter().enumerate().map(|(index, source)|
                label(format!("solver-target-comparison-source-{index}"), source.to_owned())))
            .child(table_with_spans("solver-target-comparison-table", "현재 대역과 선택 목표",
                &["항목", "해석 조건", "저장 목표", "비교"], &[2, 2, 2, 1], data))
            .when(difference.is_object(), |pane| {
                let point = |value: &Value| if value.is_null() { "없음".to_owned() } else { shown(value, "Hz") };
                pane.child(label("solver-target-comparison-first-point", format!("명시 목록에서 달라진 위치 {} · 처음 {}번 · 현재 {} · 목표 {}",
                    shown(&comparison["changed_points"], "개"), shown(&difference["position"], ""),
                    point(&difference["current"]), point(&difference["candidate"]))))
            })
            .when(diagnostic.is_object(), |pane| {
                let mut error = format!("{} {}", text(&diagnostic["code"]), text(&diagnostic["message_ko"]));
                if let Some(path) = diagnostic["details"]["field_path"].as_str()
                {
                    error.push_str(&format!(" · {path}"));
                }
                pane.child(div().id("solver-target-comparison-blocked").accessibility_id("solver-target-comparison-blocked")
                    .role(Role::Alert).aria_label(error.clone()).child(error))
            })
            .when(!diagnostic.is_object(), |pane| pane.child(label("solver-target-comparison-valid", "저장 조건의 주파수 검사를 통과했습니다.".to_owned())))
    }
}

struct AdoptionDraft
{
    revision: Uuid,
    condition: Uuid,
    target: Uuid,
    command: Uuid,
    name: Entity<Note>,
    anchor: ScrollAnchor,
    _scroll: Subscription,
    error: Option<String>,
}

impl AdoptionDraft
{
    fn new(revision: Uuid, condition: Uuid, target: Uuid, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let name = cx.new(|cx| Note::new("solver-target-adoption-name", "새 해석 조건 이름", cx).with_tab_index(81));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let focus = name.read(cx).focus.clone();
        let reveal = scroll_focus(&focus, &anchor, window, cx);
        Self { revision, condition, target, command: Uuid::new_v4(), name, anchor, _scroll: reveal, error: None }
    }

    fn render(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        div().id("solver-target-adoption").anchor_scroll(Some(self.anchor.clone())).flex().flex_col().gap_2()
            .child(self.name.clone())
            .when_some(self.error.as_ref(), |pane, error| pane.child(div().id("solver-target-adoption-error")
                .accessibility_id("solver-target-adoption-error").role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("solver-target-adoption-apply", "목표 대역 적용", 82)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_solver_target_adoption(window, cx))))
                .child(control("solver-target-adoption-cancel", "채택 취소", 83)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_solver_target_adoption(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.target_comparison.draft.as_ref())
                    .is_some_and(|draft| draft.name.read(cx).committed_value().is_some())
                {
                    view.cancel_solver_target_adoption(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    fn open_solver_target_comparison(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        view.target_comparison.report = Some(self.project.desktop_solver_target_comparison(revision, condition, None));
        view.target_comparison.close.focus(window, cx);
        cx.notify();
    }

    fn select_solver_target_comparison(&mut self, target: uuid::Uuid, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        view.target_comparison.report = Some(self.project.desktop_solver_target_comparison(revision, condition, Some(target)));
        cx.notify();
    }

    fn open_solver_target_adoption(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some((revision, condition)) = view.revision().zip(view.selected) else
        {
            return;
        };
        let Some(Ok(report)) = &view.target_comparison.report else
        {
            return;
        };
        let Some(target) = uuid(&report["target"]["id"]).filter(|_| !report["blocking"].is_object()) else
        {
            return;
        };
        let draft = AdoptionDraft::new(revision, condition, target, &self.scroll, window, cx);
        draft.name.read(cx).focus.clone().focus(window, cx);
        view.target_comparison.draft = Some(draft);
        cx.notify();
    }

    fn apply_solver_target_adoption(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.target_comparison.draft else
        {
            return;
        };
        let Some(name) = draft.name.read(cx).committed_value() else
        {
            return;
        };
        match self.project.apply_desktop_solver_target_band(draft.revision, draft.condition, draft.target, draft.command, name)
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.target_comparison.clear();
                self.scroll.set_offset(Default::default());
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                draft.error = Some(error.to_string());
                if let Error::FieldContext { path: "condition.name", .. } = error
                {
                    draft.name.read(cx).focus.clone().focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn cancel_solver_target_adoption(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            view.target_comparison.draft = None;
            view.target_comparison.adopt.focus(window, cx);
            cx.notify();
        }
    }

    fn close_solver_target_comparison(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            view.target_comparison.clear();
            view.target_comparison.open.focus(window, cx);
            cx.notify();
        }
    }
}
