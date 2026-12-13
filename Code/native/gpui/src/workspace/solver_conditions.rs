//! @brief 같은 저장 개정의 격자·경계와 종료·기록 조건을 조회한다.

use super::{Pane, Workspace, control, label, named_control, section_title};
use crate::result_view::table_with_spans;
use gpui::{Context, Div, FocusHandle, Role, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

mod band_adoption;
mod condition_creation;
mod field_draft;
mod field_recording;
mod frequency;
mod grid_draft;
mod grid_study;
pub(super) use grid_study::GridStudy;
mod historical;
mod independent_loss;
mod mesh_preview;
mod mesh_review;
mod output_review;
mod preparation;
mod section_tab;
mod solver_review;
mod radiation_draft;
mod radiation_recording;
mod target_comparison;
mod termination;
use condition_creation::ConditionCreation;
use field_draft::FieldDraft;
use frequency::FrequencyView;
use grid_draft::GridDraft;
use historical::HistoricalComparison;
use independent_loss::LossDraft;
use mesh_preview::MeshPreview;
use output_review::ReviewFocus;
use preparation::PreparationView;
use radiation_draft::RadiationDraft;
use target_comparison::TargetComparison;
use termination::TerminationDraft;

const PAGE: usize = 8;
const FACES: [&str; 6] = ["X 최소", "X 최대", "Y 최소", "Y 최대", "Z 최소", "Z 최대"];
const AXES: [(&str, &str); 3] = [("x", "X"), ("y", "Y"), ("z", "Z")];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section
{
    Frequency,
    Grid,
    Output,
}

impl Section
{
    fn heading(self) -> &'static str
    {
        match self
        {
            Self::Frequency => "해석 조건 / 주파수",
            Self::Grid => "해석 조건 / 격자와 경계",
            Self::Output => "해석 조건 / 종료와 기록 출력",
        }
    }
}

pub(super) struct ConditionsView
{
    revision: Option<Uuid>,
    section: Section,
    report: Value,
    selected: Option<Uuid>,
    offset: usize,
    focus: FocusHandle,
    previous: FocusHandle,
    next: FocusHandle,
    preview: Option<MeshPreview>,
    grid_draft: Option<GridDraft>,
    termination_draft: Option<TerminationDraft>,
    field_draft: Option<FieldDraft>,
    radiation_draft: Option<RadiationDraft>,
    loss_draft: Option<LossDraft>,
    pending: Option<(Uuid, Uuid)>,
    grid_focus: FocusHandle,
    termination_focus: FocusHandle,
    field_focus: FocusHandle,
    radiation_focus: FocusHandle,
    loss_focus: FocusHandle,
    review_focus: ReviewFocus,
    frequency: FrequencyView,
    target_comparison: TargetComparison,
    historical: HistoricalComparison,
    creation: ConditionCreation,
    preparation: PreparationView,
    review: solver_review::InputReview,
    error: Option<String>,
}

impl ConditionsView
{
    fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self {
            revision: None, section: Section::Frequency, report: Value::Null, selected: None, offset: 0, preview: None, error: None,
            grid_draft: None, termination_draft: None, field_draft: None, radiation_draft: None, loss_draft: None, pending: None,
            grid_focus: cx.focus_handle().tab_index(43).tab_stop(true),
            termination_focus: cx.focus_handle().tab_index(43).tab_stop(true),
            field_focus: cx.focus_handle().tab_index(44).tab_stop(true),
            radiation_focus: cx.focus_handle().tab_index(45).tab_stop(true),
            loss_focus: cx.focus_handle().tab_index(46).tab_stop(true),
            review_focus: ReviewFocus::new(scroll, window, cx),
            frequency: FrequencyView::new(scroll, window, cx),
            target_comparison: TargetComparison::new(scroll, window, cx),
            historical: HistoricalComparison::new(scroll, window, cx),
            creation: ConditionCreation::new(scroll, window, cx),
            preparation: PreparationView::new(scroll, window, cx),
            review: solver_review::InputReview::new(window, cx),
            focus: cx.focus_handle().tab_index(31).tab_stop(true),
            previous: cx.focus_handle().tab_index(32).tab_stop(true),
            next: cx.focus_handle().tab_index(33).tab_stop(true),
        }
    }

    pub(super) fn revision(&self) -> Option<Uuid>
    {
        self.revision
    }

    pub(super) fn refresh(&mut self, project: &Project)
    {
        let saved = project.saved_revision();
        let preferred = if self.revision != Some(saved)
        {
            self.preview = None;
            self.frequency.reset();
            self.target_comparison.clear();
            self.historical.clear();
            self.pending.take().map(|(condition, _)| condition)
        }
        else
        {
            None
        };
        self.revision = Some(saved);
        match project.desktop_saved_solver_conditions(saved)
        {
            Ok(report) =>
            {
                let list = rows(&report["saved"]);
                let index = preferred.into_iter().chain(self.selected).find_map(|id|
                    list.iter().position(|row| uuid(&row["id"]) == Some(id))).unwrap_or_default();
                self.selected = list.get(index).and_then(|row| uuid(&row["id"]));
                self.offset = index / PAGE * PAGE;
                self.report = report;
                self.error = None;
            }
            Err(error) =>
            {
                self.report = Value::Null;
                self.selected = None;
                self.offset = 0;
                self.preview = None;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn render(&self, saved_is_current: bool, execution: Option<&super::solver_run::SolverExecution>,
        cx: &mut Context<Workspace>) -> Div
    {
        let pane = div().flex().flex_col().gap_2()
            .child(div().id("solver-conditions-heading").accessibility_id("solver-conditions-heading").role(Role::Group)
                .aria_label(self.section.heading()).track_focus(&self.focus).child(section_title(self.section.heading())))
            .child(label("solver-conditions-revision", format!("현재 저장 개정 {}", text(&self.report["revision_id"]))))
            .when_some(self.pending, |pane, (_, revision)| pane.child(label("solver-condition-pending",
                format!("새 조건 적용 개정 {revision} · 프로젝트 저장 대기"))));
        if let Some(draft) = self.creation.render(cx)
        {
            return pane.child(draft);
        }
        if let Some(draft) = &self.grid_draft
        {
            return pane.child(draft.render(self.error.as_deref(), cx));
        }
        if let Some(draft) = &self.termination_draft
        {
            return pane.child(draft.render(self.error.as_deref(), cx));
        }
        if let Some(draft) = &self.field_draft
        {
            return pane.child(draft.render(self.error.as_deref(), cx));
        }
        if let Some(draft) = &self.radiation_draft
        {
            return pane.child(draft.render(self.error.as_deref(), cx));
        }
        if let Some(draft) = &self.loss_draft
        {
            return pane.child(draft.render(self.error.as_deref(), cx));
        }
        if let Some(error) = &self.error
        {
            return pane.child(div().id("solver-conditions-error").accessibility_id("solver-conditions-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone()));
        }
        let controls = saved_is_current && !self.target_comparison.is_open() && !self.historical.is_open();
        let selection = if controls { self.revision().zip(self.selected) } else { None };
        let pane = pane.child(self.preparation.render(selection, execution, cx))
            .when(controls, |pane| pane.child(self.creation.button(cx)));
        let list = rows(&self.report["saved"]);
        if list.is_empty()
        {
            return pane.child(label("solver-conditions-empty", "저장된 해석 조건이 없습니다.".to_owned()));
        }
        let end = (self.offset + PAGE).min(list.len());
        let sources = div().flex().flex_col().gap_2().w(px(260.)).max_w_full()
            .child(section_title("저장 조건"))
            .child(div().flex().flex_wrap().gap_2()
                .child(label("solver-conditions-page", format!("{}–{end} / {}개", self.offset + 1, list.len())))
                .when(self.offset > 0, |row| row.child(control("solver-conditions-previous", "이전 조건", 32)
                    .track_focus(&self.previous).on_click(cx.listener(|view, _, window, cx| view.page_solver_conditions(false, window, cx)))))
                .when(end < list.len(), |row| row.child(control("solver-conditions-next", "다음 조건", 33)
                    .track_focus(&self.next).on_click(cx.listener(|view, _, window, cx| view.page_solver_conditions(true, window, cx))))))
            .children(list[self.offset..end].iter().enumerate().filter_map(|(index, condition)| {
                let id = uuid(&condition["id"])?;
                let selected = self.selected == Some(id);
                Some(named_control(format!("solver-condition-{id}"), text(&condition["name"]).to_owned(), 34 + index as isize)
                    .aria_selected(selected).when(selected, |control| control.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(conditions) = &mut view.conditions
                        {
                            if conditions.selected != Some(id)
                            {
                                conditions.selected = Some(id);
                                conditions.preview = None;
                                conditions.frequency.reset();
                                conditions.target_comparison.clear();
                                conditions.historical.clear();
                                cx.notify();
                            }
                        }
                    })))
            }));
        let detail = list.iter().find(|row| uuid(&row["id"]) == self.selected)
            .map(|condition| match self.section
            {
                Section::Frequency => {
                    if let Some(historical) = self.historical.render(rows(&self.report["results"]), cx)
                    {
                        condition_card(condition).child(historical)
                    }
                    else
                    {
                        self.frequency.render(condition, &self.target_comparison, &self.historical, cx)
                    }
                }
                Section::Grid => condition_detail(condition, rows(&self.report["local_mesh_targets"]), self.preview.as_ref(),
                    saved_is_current.then_some(&self.grid_focus), cx),
                Section::Output => termination::condition_output(condition, self.preview.as_ref(), &self.review_focus,
                    saved_is_current.then_some(termination::OutputEdit {
                        termination: &self.termination_focus, field: &self.field_focus,
                        radiation: &self.radiation_focus, loss: &self.loss_focus,
                    }), cx),
            });
        pane.child(self.section_tabs(cx)).child(div().w_full().flex().flex_wrap().gap_4().child(sources)
            .children(detail))
    }

    fn section_tabs(&self, cx: &mut Context<Workspace>) -> Div
    {
        let tabs = [
            ("solver-conditions-frequency-tab", "주파수", Section::Frequency),
            ("solver-conditions-grid-tab", "격자와 경계", Section::Grid),
            ("solver-conditions-output-tab", "종료와 기록 출력", Section::Output),
        ];
        div().child(div().id("solver-conditions-tabs").accessibility_id("solver-conditions-tabs").role(Role::TabList)
            .aria_label("해석 조건 탭").flex().flex_wrap().gap_2().children(tabs.into_iter().enumerate().map(|(index, (id, title, section))| {
            let selected = self.section == section;
            control(id, title, 28 + index as isize).role(Role::Tab).aria_selected(selected)
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(conditions) = &mut view.conditions
                    {
                        conditions.section = section;
                        view.scroll.set_offset(Default::default());
                        cx.notify();
                    }
                }))
        })))
    }
}

fn condition_card(condition: &Value) -> Div
{
    div().min_w(px(290.)).flex_1().flex().flex_col().gap_2()
        .child(section_title(text(&condition["name"]).to_owned()))
        .child(label("solver-condition-selected-id", format!("조건 ID {}", text(&condition["id"]))))
        .child(label("solver-condition-source-revision", format!("조건의 입력 개정 {}", text(&condition["revision_id"]))))
}

fn condition_detail(condition: &Value, targets: &[Value], preview: Option<&MeshPreview>, edit_focus: Option<&FocusHandle>,
    cx: &mut Context<Workspace>) -> Div
{
    let settings = &condition["settings"];
    let mesh = &settings["mesh_policy"];
    let items = [
        ("최대 셀 크기", shown(&settings["grid_mm"], "mm")),
        ("공기 여유", shown(&settings["air_padding_mm"], "mm")),
        ("공기 격자 크기", shown(&mesh["air_cell_mm"], "mm")),
        ("공기 격자 성장률", shown(&mesh["growth_ratio"], "")),
        ("곡선 근사 허용오차", shown(&settings["curve_tolerance_mm"], "mm")),
        ("임계 구간 최소 분할", shown(&settings["feature_subdivisions"], "개")),
    ];
    let spacing = items.into_iter().enumerate().map(|(index, (title, value))|
        (format!("solver-condition-grid-{index}"), vec![title.to_owned(), value])).collect();
    let boundaries = FACES.iter().enumerate().map(|(index, title)| {
        let value = text(&settings["boundary_conditions"][index]);
        (format!("solver-condition-face-{index}"), vec![(*title).to_owned(), value.to_owned()])
    }).collect();
    condition_card(condition).child(div().flex().flex_wrap().gap_2().child(control("solver-preview-open", "격자 미리보기", 42)
            .on_click(cx.listener(|view, _, _, cx| view.start_solver_mesh_preview(cx))))
            .when_some(edit_focus, |row, focus| row.child(control("solver-grid-draft-open", "새 격자 조건 편집", 43)
                .track_focus(focus).on_click(cx.listener(|view, _, window, cx| view.open_grid_draft(window, cx))))))
        .when_some(preview, |card, preview| card.child(preview.render(Section::Grid, cx)))
        .child(section_title("격자"))
        .child(table_with_spans("solver-condition-grid", "저장 격자", &["수량", "저장 값"], &[2, 1], spacing))
        .child(section_title("경계"))
        .child(table_with_spans("solver-condition-faces", "저장 경계 여섯 면", &["경계면", "저장 조건"], &[2, 1], boundaries))
        .when(settings["symmetry_plane"].is_object(), |card| {
            let plane = &settings["symmetry_plane"];
            card.child(label("solver-condition-symmetry", format!("저장 대칭면 · {}축 {} · {}",
                text(&plane["axis"]).to_uppercase(), shown(&plane["position_mm"], "mm"), text(&plane["wall"]))))
        })
        .when(!rows(&settings["local_mesh"]).is_empty(), |card| card.child(local_mesh(settings, targets)))
}

fn local_mesh(settings: &Value, targets: &[Value]) -> Div
{
    let entries = rows(&settings["local_mesh"]).iter().enumerate().map(|(index, rule)| {
        let identity = text(&rule["object_id"]);
        let source = targets.iter().find(|row| row["kind"] == rule["kind"] && row["id"] == rule["object_id"]
            && row["opening_sha256"] == rule["opening_sha256"]);
        let object = source.map_or_else(|| identity.to_owned(), |row| format!("{} · {identity}", text(&row["name"])));
        let target = match rule["kind"].as_str()
        {
            Some("port" | "via") => object,
            Some("surface_opening") => format!("{object} · SHA-256 {}", text(&rule["opening_sha256"])),
            Some("gap") => format!("간극 · {}", text(&rule["name"])),
            _ => text(&rule["kind"]).to_owned(),
        };
        let widths = AXES.iter().filter(|(axis, _)| !rule["max_cell_mm"][axis].is_null())
            .map(|(axis, title)| format!("{title} {}", shown(&rule["max_cell_mm"][axis], "mm")))
            .collect::<Vec<_>>().join(" · ");
        (format!("solver-condition-local-{index}"), vec![target, widths, shown(&rule["priority"], "")])
    }).collect();
    div().flex().flex_col().gap_1().child(section_title("국부 격자"))
        .child(table_with_spans("solver-condition-local", "저장 국부 격자", &["대상", "최대 셀 폭", "우선순위"], &[3, 2, 1], entries))
}

fn text(value: &Value) -> &str
{
    value.as_str().filter(|value| !value.is_empty()).unwrap_or("미정")
}

fn shown(value: &Value, unit: &str) -> String
{
    if !value.is_number()
    {
        return "미정".to_owned();
    }
    if unit.is_empty()
    {
        return value.to_string();
    }
    format!("{value} {unit}")
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

fn uuid(value: &Value) -> Option<Uuid>
{
    Uuid::parse_str(value.as_str()?).ok()
}

impl Workspace
{
    /// @brief 저장된 개정의 해석 조건을 열고 화면 제목에 초점을 둔다.
    pub(super) fn open_solver_conditions(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::Conditions;
        let conditions = self.conditions.get_or_insert_with(|| Box::new(ConditionsView::new(&self.scroll, window, cx)));
        conditions.refresh(&self.project);
        self.scroll.set_offset(Default::default());
        conditions.focus.focus(window, cx);
        cx.notify();
    }

    fn page_solver_conditions(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(conditions) = &mut self.conditions
        {
            let count = rows(&conditions.report["saved"]).len();
            if forward && conditions.offset + PAGE < count
            {
                conditions.offset += PAGE;
            }
            if !forward
            {
                conditions.offset = conditions.offset.saturating_sub(PAGE);
            }
            if conditions.offset == 0
            {
                conditions.next.focus(window, cx);
            }
            else if conditions.offset + PAGE >= count
            {
                conditions.previous.focus(window, cx);
            }
            cx.notify();
        }
    }
}
