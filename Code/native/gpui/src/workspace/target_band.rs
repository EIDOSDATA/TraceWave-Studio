//! @brief 저장 목표의 대역, 표본과 출처를 원래 개정에서 조회한다.

use super::{Pane, Workspace, control, label, named_control, section_title};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{HistoryStatus, Project, Result};
use uuid::Uuid;

mod conditions;
mod connections;
mod create;
mod criteria;
mod edit;
mod departure;
mod evidence;
mod manufacturing;
mod observation;
mod rule_results;
mod samples;
pub(super) use rule_results::RuleResults;
mod target_constraints;
use connections::Connections;
use edit::{BandDraft, BandEdit};
pub(super) use departure::{PendingTargetInput, TargetDeparture};
use manufacturing::Manufacturing;
use target_constraints::TargetConstraints;

const RULE_INCLUSIONS: [(&str, &str); 3] = [("all", "전체 도체"), ("em", "EM 포함"), ("export", "출력 포함")];
const PAGE_ROWS: usize = 16;
const FREQUENCIES: [(&str, &str); 3] =
[
    ("band.start", "시작 주파수"),
    ("band.end", "종료 주파수"),
    ("band.reference", "기준 주파수"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TargetSection
{
    Band,
    Criteria,
    History,
}

pub(super) struct TargetBandView
{
    revision: Uuid,
    pub(super) section: TargetSection,
    report: Result<Value>,
    offset: usize,
    sources: bool,
    evidence: Option<Result<Value>>,
    previous: FocusHandle,
    next: FocusHandle,
    edit_focus: FocusHandle,
    samples_focus: FocusHandle,
    rename_focus: FocusHandle,
    remove_focus: FocusHandle,
    criteria_focus: FocusHandle,
    conditions_focus: FocusHandle,
    observation_focus: FocusHandle,
    constraints_focus: FocusHandle,
    constraints: Option<TargetConstraints>,
    connections_focus: FocusHandle,
    connections: Option<Connections>,
    manufacturing_focus: FocusHandle,
    pub(super) rule_results_focus: FocusHandle,
    manufacturing: Option<Manufacturing>,
    rule_checks: Vec<Rc<Value>>,
    creation_focus: FocusHandle,
    direct_creation_focus: FocusHandle,
    creation_picker: bool,
    draft: Option<BandDraft>,
    pending: Option<Uuid>,
    pending_selection: Option<Uuid>,
    pending_constraints: bool,
    edit_error: Option<String>,
}

impl TargetBandView
{
    pub(super) fn open(project: &Project, target: Option<Uuid>, section: TargetSection, cx: &mut Context<Workspace>) -> Self
    {
        let mut view = Self { revision: project.saved_revision(), section, report: project.desktop_saved_target(target), offset: 0, sources: false,
            evidence: None,
            previous: cx.focus_handle().tab_index(109).tab_stop(true), next: cx.focus_handle().tab_index(110).tab_stop(true),
            edit_focus: cx.focus_handle().tab_index(103).tab_stop(true), samples_focus: cx.focus_handle().tab_index(104).tab_stop(true),
            rename_focus: cx.focus_handle().tab_index(105).tab_stop(true), remove_focus: cx.focus_handle().tab_index(106).tab_stop(true),
            criteria_focus: cx.focus_handle().tab_index(102).tab_stop(true),
            conditions_focus: cx.focus_handle().tab_index(103).tab_stop(true),
            observation_focus: cx.focus_handle().tab_index(104).tab_stop(true),
            constraints_focus: cx.focus_handle().tab_index(105).tab_stop(true), constraints: None, rule_checks: Vec::new(),
            connections_focus: cx.focus_handle().tab_index(67).tab_stop(true), connections: None,
            manufacturing_focus: cx.focus_handle().tab_index(68).tab_stop(true), manufacturing: None,
            rule_results_focus: cx.focus_handle().tab_index(69).tab_stop(true),
            creation_focus: cx.focus_handle().tab_index(102).tab_stop(true),
            direct_creation_focus: cx.focus_handle().tab_index(110).tab_stop(true), creation_picker: false,
            draft: None, pending: None, pending_selection: None, pending_constraints: false, edit_error: None };
        if section == TargetSection::History
        {
            view.read_evidence(project);
        }
        view
    }

    pub(super) fn revision(&self) -> Uuid
    {
        self.revision
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some() || self.creation_picker || self.constraints.is_some()
            || self.connections.as_ref().is_some_and(Connections::editing)
            || self.manufacturing.as_ref().is_some_and(Manufacturing::editing)
    }

    pub(super) fn selected(&self) -> Option<Uuid>
    {
        self.report.as_ref().ok().and_then(|report| uuid(&report["selection"]["id"]))
    }

    /// @brief 같은 프로젝트에서 조회하는 목표를 바꿔도 기존 검사 개정을 유지한다.
    pub(super) fn preserve_rule_check_history(&mut self, previous: &Self)
    {
        self.rule_checks = previous.rule_checks.clone();
    }

    pub(super) fn selection_after_save(&self) -> Option<Uuid>
    {
        self.pending_selection.or_else(|| self.selected())
    }

    fn explicit(&self) -> &[Value]
    {
        self.report.as_ref().ok().map_or(&[], |report| rows(field(&report["selection"]["fields"], "sampling.explicit")))
    }

    pub(super) fn render(&self, history: Option<&HistoryStatus>, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(manufacturing) = &self.manufacturing
        {
            return manufacturing.render(self.constraints.is_some(), history.is_some(), cx);
        }
        if let Some(connections) = &self.connections
        {
            return connections.render(self.constraints.is_some(), history, cx);
        }
        if let Some(constraints) = &self.constraints
        {
            return constraints.render(self.pending, &self.rule_checks, cx);
        }
        let name = match self.section
        {
            TargetSection::Band => "대역과 주파수 표본",
            TargetSection::Criteria => "목표 성능 기준",
            TargetSection::History => "목표 출처와 변경 이력",
        };
        let panel = div().w_full().flex().flex_col().gap_2().child(section_title(name));
        if let Some(draft) = &self.draft
        {
            return panel.when(self.section == TargetSection::Criteria, |panel| {
                panel.child(div().flex().child(self.constraints_button(cx)))
            }).child(draft.render(self.edit_error.as_deref(), cx));
        }
        let report = match &self.report
        {
            Ok(report) => report,
            Err(error) =>
            {
                let error = error.to_string();
                return panel.child(div().id("target-band-error").role(Role::Alert).aria_label(error.clone()).child(error));
            }
        };
        if self.creation_picker
        {
            return panel.child(self.render_creation_picker(report, cx));
        }
        let items = rows(&report["items"]);
        let selected = self.selected();
        let sections = div().id("target-sections").accessibility_id("target-sections").role(Role::Group)
            .aria_label("목표 설정 보기").flex().flex_wrap().gap_2()
            .child(control("target-section-band", "대역과 표본", 65)
                .aria_selected(self.section == TargetSection::Band)
                .when(self.section == TargetSection::Band, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(|view, _, _, cx| view.select_target_section(TargetSection::Band, cx))))
            .child(control("target-section-criteria", "성능 기준", 66)
                .aria_selected(self.section == TargetSection::Criteria)
                .when(self.section == TargetSection::Criteria, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(|view, _, _, cx| view.select_target_section(TargetSection::Criteria, cx))))
            .child(control("target-connections-open", "기대 연결과 분리", 67).track_focus(&self.connections_focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_connections(window, cx))))
            .child(control("target-manufacturing-open", "제조 규칙", 68).track_focus(&self.manufacturing_focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_manufacturing_rules(window, cx))))
            .child(control("target-rule-results-open", "검사 결과", 69).track_focus(&self.rule_results_focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_rule_results(false, window, cx))))
            .child(control("target-section-history", "출처 / 변경 이력", 64)
                .aria_selected(self.section == TargetSection::History)
                .when(self.section == TargetSection::History, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(|view, _, _, cx| view.select_target_section(TargetSection::History, cx))));
        let panel = panel.child(sections);
        if items.is_empty()
        {
            let panel = panel.child(label("target-band-empty", "저장 목표가 없습니다.".to_owned()));
            let controls = self.render_controls(report, false, cx);
            return self.edit_status(panel.child(controls));
        }

        let selection = div().w_full().flex().flex_wrap().gap_2()
            .children(items.iter().enumerate().filter_map(|(index, item)| {
                let target = uuid(&item["id"])?;
                let name = item["label"].as_str()?.to_owned();
                let active = selected == Some(target);
                Some(named_control(format!("target-band-option-{target}"), name, 70 + index as isize)
                    .aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.select_saved_target(target, cx))))
            }));
        let fields = &report["selection"]["fields"];
        let panel = panel.child(selection);
        if self.section == TargetSection::History
        {
            return self.edit_status(panel.child(self.render_evidence(fields, cx)));
        }
        if self.section == TargetSection::Criteria
        {
            let edit = div().flex().flex_wrap().gap_2()
                .child(control("target-criteria-edit", "성능 기준 편집", 102).track_focus(&self.criteria_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Criteria, window, cx))))
                .child(control("target-conditions-edit", "평가 조건 편집", 103).track_focus(&self.conditions_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Conditions, window, cx))))
                .child(control("target-observation-edit", "방사 관측 편집", 104).track_focus(&self.observation_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Observation, window, cx))))
                .child(self.constraints_button(cx));
            return self.edit_status(panel.child(edit).child(self.render_criteria(report, fields))
                .child(self.render_conditions(fields)).child(self.render_observation(report, fields)));
        }
        let controls = self.render_controls(report, selected.is_some(), cx);
        let data = div().id("target-band-range").accessibility_id("target-band-range").role(Role::Group)
            .aria_label("저장 목표의 주파수").w_full().flex().flex_wrap().gap_2()
            .children(FREQUENCIES.into_iter().map(|(key, name)| {
                let number = field(fields, &format!("{key}.value")).as_str().filter(|value| !value.is_empty()).unwrap_or("미정");
                let unit = text(field(fields, &format!("{key}.unit")));
                let status = source_status(text(field(fields, &format!("{key}.status"))));
                div().flex_1().min_w(px(172.)).flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("target-{key}"), format!("{name} · {number} {unit}")))
                    .child(label(format!("target-{key}-state"), status.to_owned()))
            }));
        let mut panel = panel.child(controls).child(data);
        let kind = field(fields, "sampling.kind");
        if kind == "linear"
        {
            let count = field(fields, "sampling.count").as_str().filter(|value| !value.is_empty()).unwrap_or("미정");
            panel = panel.child(label("target-band-sampling", format!("주파수 표본 · 등간격 · 표본 수 {count}")));
        }
        else if kind == "explicit"
        {
            panel = panel.child(self.render_explicit(cx));
        }
        else
        {
            panel = panel.child(label("target-band-sampling", "주파수 표본 방식 · 미정".to_owned()));
        }
        self.edit_status(panel).child(control("target-band-sources", "출처 보기", 111).aria_selected(self.sources)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(band) = &mut view.target_band
                {
                    band.sources = !band.sources;
                    cx.notify();
                }
            }))).when(self.sources, |panel| panel.child(self.render_sources(fields)))
    }

    fn render_controls(&self, report: &Value, selected: bool, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let history = &report["history"];
        div().id("target-band-actions").accessibility_id("target-band-actions").role(Role::Group)
            .aria_label("목표 편집과 프로젝트 이력").flex().flex_wrap().gap_2()
            .child(control("target-band-create", "새 목표", 102).track_focus(&self.creation_focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_target_creation(window, cx))))
            .when(selected, |row| row
                .child(control("target-band-edit", "대역 값과 단위 편집", 103).track_focus(&self.edit_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Frequencies, window, cx))))
                .child(control("target-band-sample-edit", "표본 편집", 104).track_focus(&self.samples_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Samples, window, cx))))
                .child(control("target-band-rename", "이름 변경", 105).track_focus(&self.rename_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Rename, window, cx))))
                .child(control("target-band-remove", "목표 삭제", 106).track_focus(&self.remove_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_target_band_edit(BandEdit::Remove, window, cx)))))
            .when(self.pending.is_none() && history["can_undo"] == true, |row| row.child(
                control("target-band-undo", "실행 취소", 107).aria_description("프로젝트의 마지막 편집을 되돌립니다.")
                    .on_click(cx.listener(|view, _, window, cx| view.target_history(true, window, cx)))))
            .when(self.pending.is_none() && history["can_redo"] == true, |row| row.child(
                control("target-band-redo", "다시 실행", 108).aria_description("프로젝트에서 가장 최근에 취소한 편집을 다시 적용합니다.")
                    .on_click(cx.listener(|view, _, window, cx| view.target_history(false, window, cx)))))
    }

    fn edit_status(&self, panel: Div) -> Div
    {
        panel.when_some(self.pending, |panel, id| panel.child(label("target-band-pending", format!("적용한 미저장 개정 {id}"))))
            .when_some(self.edit_error.as_ref(), |panel, error| panel.child(div().id("target-band-edit-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone())))
    }

    fn render_explicit(&self, cx: &mut Context<Workspace>) -> Div
    {
        let total = self.explicit().len();
        let end = (self.offset + PAGE_ROWS).min(total);
        let first = if total == 0 { 0 } else { self.offset + 1 };
        div().flex().flex_col().gap_1()
            .child(label("target-band-sampling", format!("명시 표본 {first}~{end} / {total}개")))
            .child(div().id("target-band-markers").accessibility_id("target-band-markers").role(Role::Group)
                .aria_label("명시 주파수 표본").flex().flex_wrap().gap_1()
                .children(self.explicit().iter().enumerate().skip(self.offset).take(PAGE_ROWS).map(|(index, value)| {
                    div().w(px(165.)).p_1().bg(rgb(0xecf2f8))
                        .child(label(format!("target-band-sample-{index}"), format!("{} · {}", index + 1, text(value))))
                })))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |row| row.child(control("target-band-prev", "이전 표본", 109).track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.target_sample_page(true, window, cx)))))
                .when(end < total, |row| row.child(control("target-band-next", "다음 표본", 110).track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.target_sample_page(false, window, cx))))))
    }

    fn render_sources(&self, fields: &Value) -> Div
    {
        let mut sources = div().id("target-band-source-list").flex().flex_col().gap_1();
        let mut has_entries = false;
        for (key, title) in FREQUENCIES.into_iter()
            .chain([("source_refs", "목표 출처"), ("sampling.provenance", "명시 표본 출처")])
        {
            let entries = match key
            {
                "source_refs" | "sampling.provenance" => rows(field(fields, key)),
                _ => rows(field(fields, &format!("{key}.source_refs"))),
            };
            if !entries.is_empty()
            {
                has_entries = true;
                sources = sources.child(section_title(title)).children(entries.iter().enumerate().map(|(index, entry)|
                    label(format!("target-band-source-{key}-{index}"), text(entry).to_owned())));
            }
        }
        if !has_entries
        {
            sources = sources.child(label("target-band-source-empty", "기록된 목표 출처가 없습니다.".to_owned()));
        }
        div().child(sources)
    }
}

impl Workspace
{
    pub(super) fn open_target_band(&mut self, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.board_edit.clear_checked_location();
        self.pane = Pane::TargetBand;
        self.scroll.set_offset(Default::default());
        cx.notify();
    }

    fn select_saved_target(&mut self, target: Uuid, cx: &mut Context<Self>)
    {
        let section = self.target_band.as_ref().map_or(TargetSection::Band, |band| band.section);
        let mut selected = TargetBandView::open(&self.project, Some(target), section, cx);
        if let Some(band) = &self.target_band
        {
            selected.pending = band.pending;
            selected.pending_selection = band.pending_selection;
            selected.pending_constraints = band.pending_constraints;
            selected.preserve_rule_check_history(band);
        }
        self.target_band = Some(selected);
        cx.notify();
    }

    fn select_target_section(&mut self, section: TargetSection, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            band.section = section;
            if section == TargetSection::History
            {
                band.read_evidence(&self.project);
            }
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    fn target_history(&mut self, undo: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let selected = self.target_band.as_ref().and_then(TargetBandView::selected);
        match self.apply_history_edit(undo)
        {
            Ok(receipt) =>
            {
                let mut updated = TargetBandView::open(&self.project, selected, TargetSection::Band, cx);
                if let Ok(report) = &updated.report
                {
                    let restored = rows(&report["items"]).iter().filter_map(|row| uuid(&row["id"]))
                        .find(|id| receipt.changed_ids.contains(id));
                    if restored.is_some() && restored != updated.selected()
                    {
                        updated = TargetBandView::open(&self.project, restored, TargetSection::Band, cx);
                    }
                }
                if let Some(previous) = &self.target_band
                {
                    updated.preserve_rule_check_history(previous);
                }
                self.scroll.set_offset(Default::default());
                updated.creation_focus.focus(window, cx);
                self.target_band = Some(updated);
            }
            Err(error) =>
            {
                if let Some(band) = &mut self.target_band
                {
                    band.edit_error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }

    fn target_sample_page(&mut self, backward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            let total = band.explicit().len();
            let last = total.saturating_sub(1) / PAGE_ROWS * PAGE_ROWS;
            band.offset = if backward { band.offset.saturating_sub(PAGE_ROWS) } else { (band.offset + PAGE_ROWS).min(last) };
            if band.offset == 0
            {
                band.next.focus(window, cx);
            }
            else if band.offset == last
            {
                band.previous.focus(window, cx);
            }
            cx.notify();
        }
    }
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

fn uuid(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|value| Uuid::parse_str(value).ok())
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

fn project_field<'a>(fields: &'a Value, key: &str) -> &'a Value
{
    rows(fields).iter().find(|field| field["key"] == key).unwrap_or(&Value::Null)
}

fn field<'a>(fields: &'a Value, key: &str) -> &'a Value
{
    &project_field(fields, key)["value"]
}

fn project_choices<'a>(fields: &'a Value, key: &str) -> impl Iterator<Item = (&'a str, &'a str)>
{
    rows(&project_field(fields, key)["choices"]).iter().filter_map(|row| {
        Some((row["value"].as_str()?, row["label"].as_str()?))
    })
}

fn source_status(value: &str) -> &str
{
    match value
    {
        "user_entered" => "사용자 입력",
        "source_default" => "출처 기본값",
        "estimated" => "추정",
        "missing" => "미정",
        value => value,
    }
}
