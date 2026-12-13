//! @brief 결과 원본을 선택하고 봉인된 전력과 효율을 읽기 전용으로 표시한다.

mod radiation;
mod pattern;
mod power;
mod field;
mod network;
mod smith;
mod comparison;
mod export;
mod import;
mod measurement;
mod target_assessment;
mod advanced;
mod study;
mod sweep;
mod matching;
mod transform;
mod empty;

use gpui::{
    ClickEvent, Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, px, rgb,
};
use serde_json::{Value, json};
use tracewave_core::Project;
use uuid::Uuid;

use crate::workspace::{Workspace, control, section_title};
use radiation::RadiationView;
use pattern::PatternView;
use field::FieldView;
use network::NetworkView;
use smith::SmithView;
use comparison::ComparisonView;
use export::ExportView;
use import::ImportView;
use measurement::MeasurementView;
use target_assessment::TargetAssessmentView;
use advanced::AdvancedView;
use study::StudyView;
use sweep::SweepView;
use matching::MatchingView;
use transform::TransformView;

const PAGE_SIZE: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope
{
    Current,
    Revisions,
    Solver,
    Sweep { study: Uuid },
    Archived { revision: Uuid, snapshot: Option<Uuid> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab
{
    Network,
    Smith,
    Power,
    Polarization,
    Pattern,
    Field,
    Compare,
    Studies,
    Sweep,
    Import,
    Measurement,
    Targets,
    Advanced,
    Matching,
}

pub(crate) enum PortResultReference<'a>
{
    NoResult,
    Unmatched,
    Matching { result: &'a Value, plane: &'a Value, z0: String, frequency: &'a Value, variable: bool,
        revision_title: &'static str },
}

pub(crate) struct ResultView
{
    scope: Scope,
    page: Value,
    detail: Value,
    metrics: Value,
    frequency: usize,
    tab: Tab,
    network: NetworkView,
    smith: SmithView,
    power: power::PowerView,
    radiation: RadiationView,
    pattern: PatternView,
    field: FieldView,
    comparison: ComparisonView,
    study: StudyView,
    sweep: SweepView,
    export: ExportView,
    import: ImportView,
    measurement: MeasurementView,
    target_assessment: TargetAssessmentView,
    advanced: AdvancedView,
    matching: MatchingView,
    transform: TransformView,
    revisions_focus: FocusHandle,
    back_focus: FocusHandle,
    previous_page: FocusHandle,
    next_page: FocusHandle,
    previous_frequency: FocusHandle,
    next_frequency: FocusHandle,
    frequency_anchor: ScrollAnchor,
    _frequency_scroll: [Subscription; 2],
    error: Option<String>,
}

impl ResultView
{
    /// @brief 현재 프로젝트의 결과 목록을 첫 페이지에서 연다.
    pub(crate) fn open(project: &Project, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Box<Self>
    {
        let previous_frequency = cx.focus_handle().tab_index(33).tab_stop(true);
        let next_frequency = cx.focus_handle().tab_index(34).tab_stop(true);
        let frequency_anchor = ScrollAnchor::for_handle(scroll.clone());
        let frequency_scroll = [
            crate::workspace::scroll_focus_if(&previous_frequency, &frequency_anchor, Window::last_input_was_keyboard, window, cx),
            crate::workspace::scroll_focus_if(&next_frequency, &frequency_anchor, Window::last_input_was_keyboard, window, cx),
        ];
        let mut view = Self {
            scope: Scope::Current,
            page: Value::Null,
            detail: Value::Null,
            metrics: Value::Null,
            frequency: 0,
            tab: Tab::Network,
            network: NetworkView::new(scroll, window, cx),
            smith: SmithView::new(scroll, window, cx),
            power: power::PowerView::new(scroll, window, cx),
            radiation: RadiationView::new(scroll, window, cx),
            pattern: PatternView::new(scroll, window, cx),
            field: FieldView::new(scroll, window, cx),
            comparison: ComparisonView::new(scroll, window, cx),
            study: StudyView::new(scroll, window, cx),
            sweep: SweepView::new(cx),
            export: ExportView::new(scroll, window, cx),
            import: ImportView::new(cx),
            measurement: MeasurementView::new(cx),
            target_assessment: TargetAssessmentView::new(scroll, window, cx),
            advanced: AdvancedView::new(scroll, window, cx),
            matching: MatchingView::new(window, cx),
            transform: TransformView::new(cx),
            revisions_focus: cx.focus_handle().tab_index(22).tab_stop(true),
            back_focus: cx.focus_handle().tab_index(24).tab_stop(true),
            previous_page: cx.focus_handle().tab_index(31).tab_stop(true),
            next_page: cx.focus_handle().tab_index(32).tab_stop(true),
            previous_frequency,
            next_frequency,
            frequency_anchor,
            _frequency_scroll: frequency_scroll,
            error: None,
        };
        view.read_list(project, 0, Value::Null);
        Box::new(view)
    }

    /// @brief 설계 보기 전환 후에도 진행 중인 편집이나 스윕 후보의 선택을 유지한다.
    pub(crate) fn keep_state(&self) -> bool
    {
        self.has_edit_draft() || self.sweep.has_selection()
    }

    pub(crate) fn has_edit_draft(&self) -> bool
    {
        self.import.has_draft() || self.measurement.has_draft() || self.comparison.has_draft()
            || self.target_assessment.has_draft() || self.matching.has_draft() || self.transform.has_draft()
            || self.sweep.has_adoption()
    }

    pub(crate) fn clear_sweep_adoption(&mut self)
    {
        self.sweep.clear_adoption();
    }

    /// @brief 설계 작업에서도 같은 외부 정합망 작업공간을 연다.
    pub(crate) fn open_matching(&mut self, project: &Project, cx: &gpui::App) -> FocusHandle
    {
        self.tab = Tab::Matching;
        self.matching.open(project);
        self.matching.entry_focus(cx)
    }

    /// @brief 결과에서 사용자가 이미 선택한 복소 자료를 유지하고 회로망 탭을 연다.
    pub(crate) fn open_port_network(&mut self, project: &Project)
    {
        self.tab = Tab::Network;
        if self.scope == Scope::Revisions && self.detail.is_null()
        {
            self.open_scope(project, Scope::Current);
        }
        self.load_view(project);
    }

    /// @brief 봉인한 결과의 포트 UUID가 일치할 때 첫 표본의 기준 임피던스와 입력 개정을 반환한다.
    pub(crate) fn port_result_reference(&self, port: Uuid, saved_revision: &Value) -> PortResultReference<'_>
    {
        if self.detail.is_null()
        {
            return PortResultReference::NoResult;
        }
        let descriptor = &self.detail["descriptor"];
        let key = port.to_string();
        let Some(index) = array(&descriptor["port_ids"]).iter().position(|value| value == &key) else
        {
            return PortResultReference::Unmatched;
        };
        let revision_title = match self.detail["source_document_role"].as_str()
        {
            Some("calculation_snapshot") if self.detail["source_revision"]["id"] != *saved_revision => "과거 결과의 입력 개정",
            Some("calculation_snapshot") => "결과 입력 개정",
            Some("library_anchor") => "결과 보관 개정",
            _ => "결과 원본 개정",
        };
        PortResultReference::Matching {
            result: &self.detail, plane: &descriptor["reference_planes"][index],
            z0: network::impedance(&descriptor["z0_ohm"][index]), frequency: &descriptor["frequency_min_hz"],
            variable: descriptor["z0_frequency_dependent"] == true, revision_title,
        }
    }

    /// @brief 작업 목록에서 선택한 완료 해석의 실제 원본을 결과 화면에 고정한다.
    pub(crate) fn open_completed_job(&mut self, project: &Project, run: Uuid) -> Option<String>
    {
        self.tab = Tab::Network;
        self.open_scope(project, Scope::Solver);
        self.select(project, json!({"kind":"solver","artifact_id":run}));
        self.error.clone()
    }

    /// @brief 설계에서 결과로 돌아올 때 연구와 새 현재 개정의 관계를 다시 확인한다.
    pub(crate) fn refresh_active_sweep(&mut self, project: &Project)
    {
        if self.tab == Tab::Sweep
        {
            self.sweep.list(project);
        }
    }

    fn open_scope(&mut self, project: &Project, scope: Scope)
    {
        self.scope = scope;
        self.export.reset();
        self.transform.reset_selection();
        self.page = Value::Null;
        self.detail = Value::Null;
        self.metrics = Value::Null;
        self.frequency = 0;
        self.network.reset();
        self.smith.reset();
        self.radiation.reset();
        self.pattern.reset();
        self.field.reset();
        self.target_assessment.reset();
        self.read_list(project, 0, Value::Null);
        if self.tab == Tab::Measurement
        {
            self.measurement.open(project, scope);
        }
    }

    fn read_list(&mut self, project: &Project, offset: usize, hash: Value)
    {
        let mut input = json!({"offset":offset,"limit":PAGE_SIZE,"catalog_hash":hash});
        let output = match self.scope
        {
            Scope::Revisions => project.result_revisions(&input),
            Scope::Current =>
            {
                input["kind"] = json!("all");
                project.result_sources(&input)
            }
            Scope::Solver =>
            {
                input["kind"] = json!("solver");
                project.result_sources(&input)
            }
            Scope::Sweep { study } =>
            {
                input["kind"] = json!("sweep");
                input["study_id"] = json!(study);
                project.result_sources(&input)
            }
            Scope::Archived { revision, snapshot } =>
            {
                input["kind"] = json!("network");
                input["revision_id"] = json!(revision);
                input["snapshot_id"] = json!(snapshot);
                project.result_sources(&input)
            }
        };
        match output
        {
            Ok(page) =>
            {
                self.page = page;
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// @brief 표의 원본과 고정 식별자를 코어에 보내고 기록된 관측값만 읽는다.
    fn select(&mut self, project: &Project, source: Value)
    {
        self.export.reset();
        self.transform.reset_selection();
        self.detail = Value::Null;
        self.metrics = Value::Null;
        self.frequency = 0;
        self.network.reset();
        self.smith.reset();
        self.radiation.reset();
        self.pattern.reset();
        self.field.reset();
        self.target_assessment.reset();
        self.error = None;
        match project.describe_result(&source)
        {
            Ok(detail) =>
            {
                self.detail = detail;
                self.transform.set_source(project,&self.detail);
                self.load_view(project);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn load_view(&mut self, project: &Project)
    {
        if self.tab == Tab::Studies
        {
            self.study.list(project);
            return;
        }
        if self.tab == Tab::Sweep
        {
            self.sweep.list(project);
            return;
        }
        if self.tab == Tab::Matching
        {
            self.matching.open(project);
            return;
        }
        if self.tab == Tab::Measurement
        {
            self.measurement.open(project, self.scope);
            return;
        }
        if !self.detail.is_object()
        {
            return;
        }
        self.error = None;
        match self.tab
        {
            Tab::Network =>
            {
                self.network.open(project, &self.detail);
                return;
            }
            Tab::Smith =>
            {
                self.smith.open(project, &self.detail);
                return;
            }
            Tab::Field =>
            {
                self.field.open(project, &self.detail);
                return;
            }
            Tab::Compare | Tab::Studies | Tab::Sweep | Tab::Import | Tab::Measurement | Tab::Targets | Tab::Advanced | Tab::Matching => return,
            _ => {}
        }
        if self.metrics.is_null()
        {
            match project.read_pinned_metrics(&self.detail["source"], &self.detail["pin"])
            {
                Ok(metrics) => self.metrics = metrics,
                Err(error) =>
                {
                    self.error = Some(error.to_string());
                    return;
                }
            }
        }
        self.load_radiation(project);
    }

    fn load_radiation(&mut self, project: &Project)
    {
        if self.detail["available_views"]["radiation"] != true
        {
            return;
        }
        match self.tab
        {
            Tab::Power | Tab::Field | Tab::Network | Tab::Smith | Tab::Compare | Tab::Studies | Tab::Sweep | Tab::Import | Tab::Measurement | Tab::Targets | Tab::Advanced | Tab::Matching => {}
            Tab::Polarization => self.radiation.read(project, &self.detail, self.frequency),
            Tab::Pattern => self.pattern.read(project, &self.detail, self.frequency),
        }
    }

    pub(crate) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(dialog) = self.transform.dialog(cx)
        {
            return dialog;
        }
        if let Some(dialog) = self.sweep.dialog(cx)
        {
            return dialog;
        }
        div().w_full().flex().flex_col().gap_3()
            .child(div().flex().gap_4()
                .child(div().flex_none().flex().flex_col().gap_3()
                    .when(!matches!(self.tab, Tab::Studies | Tab::Sweep | Tab::Matching), |side| side.child(self.sources(cx)))
                    .when(self.tab == Tab::Studies, |side| side.child(self.study.render_list(cx)))
                    .when(self.tab == Tab::Sweep, |side| side.child(self.sweep.render_list(cx)))
                    .when(self.tab == Tab::Matching, |side| side.child(self.matching.render_list(cx)))
                    .when(self.tab == Tab::Targets, |side| side.child(self.target_assessment.list(&self.detail,cx))))
                .child(self.result(project,cx)))
            .when_some(self.error.as_ref(), |panel, error| panel.child(
                div().id("results-error").accessibility_id("results-error").role(Role::Alert)
                    .aria_label(error.clone()).child(error.clone()),
            ))
    }

    fn sources(&self, cx: &mut Context<Workspace>) -> Div
    {
        let active = match self.scope
        {
            Scope::Archived { .. } => Scope::Revisions,
            scope => scope,
        };
        let choices = [("results-current", "현재 개정", Scope::Current),
            ("results-revisions", "보존 개정", Scope::Revisions),
            ("results-solver", "완료 해석", Scope::Solver)];
        let scopes = choices.into_iter().enumerate().map(|(index, (id, title, scope))| {
            control(id, title, 21 + index as isize).aria_selected(scope == active)
                .when(scope == active, |tab| tab.border_color(rgb(0x125ca5)).bg(rgb(0xe5eefc)))
                .when(scope == Scope::Revisions, |tab| tab.track_focus(&self.revisions_focus))
                .on_click(action(cx, move |view, project| view.open_scope(project, scope)))
        });
        let rows = array(&self.page["items"]);
        let mut panel = div().w(px(326.)).flex_none().flex().flex_col().gap_2()
            .child(section_title("결과 원본"))
            .child(div().flex().flex_wrap().gap_2().children(scopes))
            .when(matches!(self.scope, Scope::Archived { .. }), |panel| panel.child(
                control("results-back-revisions", "보존 개정으로 돌아가기", 24)
                    .track_focus(&self.back_focus)
                    .on_click(action_with_focus(cx, |view, project| {
                        view.open_scope(project, Scope::Revisions);
                        Some(view.revisions_focus.clone())
                    })),
            ));
        for (index, item) in rows.iter().enumerate()
        {
            let id = format!("result-source-{index}");
            if let Some(name) = item["revision_label"].as_str()
            {
                if let (Ok(revision), Ok(snapshot)) = (
                    serde_json::from_value(item["revision_id"].clone()), serde_json::from_value(item["snapshot_id"].clone()),
                )
                {
                    let kind = if item["snapshot_id"].is_null() { "저장 개정" } else { "보존 스냅샷" };
                    let description = item["description"].as_str().unwrap_or_default();
                    let title = [name, kind, description].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
                    panel = panel.child(source_button(id, title, index, false)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.open_scope(project, Scope::Archived { revision, snapshot });
                            Some(view.back_focus.clone())
                        })));
                }
                continue;
            }
            let source = item["source"].clone();
            let title = item["label"].as_str().unwrap_or("결과").to_owned();
            if item["has_dataset"] == true
            {
                panel = panel.child(source_button(id, title, index, source == self.detail["source"])
                    .on_click(action(cx, move |view, project| view.select(project, source.clone()))));
            }
            else
            {
                panel = panel.child(status(id, format!("{title} · 복소 자료 미기록")));
            }
        }
        if self.page.is_null()
        {
            return panel;
        }
        if rows.is_empty()
        {
            return panel.child(status("results-count", "이 목록에 저장된 결과가 없습니다.".to_owned()));
        }
        let offset = self.page["offset"].as_u64().unwrap_or(0) as usize;
        let count = self.page["total"].as_u64().unwrap_or(0);
        let next = self.page["next_offset"].as_u64();
        panel.child(status("results-count", format!("{}–{} / {count}건", offset + 1, offset + rows.len())))
            .child(div().flex().gap_2()
                .when(offset > 0, |buttons| buttons.child(
                    control("results-list-prev", "이전 목록", 31).track_focus(&self.previous_page)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.read_list(project, offset.saturating_sub(PAGE_SIZE), view.page["catalog_hash"].clone());
                            (view.page["offset"] == 0).then(|| view.next_page.clone())
                        })),
                ))
                .when_some(next, |buttons, next| buttons.child(
                    control("results-list-next", "다음 목록", 32).track_focus(&self.next_page)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.read_list(project, next as usize, view.page["catalog_hash"].clone());
                            view.page["next_offset"].is_null().then(|| view.previous_page.clone())
                        })),
                )))
    }

    /// @brief 선택한 자료의 봉인 식별자와 입력 당시의 기준면을 표시한다.
    fn source_identity(&self) -> Div
    {
        let revision = &self.detail["source_revision"];
        let revision_id = revision["id"].as_str().unwrap_or_default();
        let revision_status = if self.detail["is_current_design"] == true
        {
            "현재 설계"
        }
        else
        {
            "과거 설계"
        };
        let planes = array(&self.detail["descriptor"]["reference_planes"]).iter()
            .filter_map(Value::as_str).collect::<Vec<_>>();
        div().flex().flex_col().gap_2()
            .child(status("result-selection", self.detail["label"].as_str().unwrap_or_default().to_owned()))
            .child(status("result-revision", format!("입력 개정 {revision_id} · {revision_status}")))
            .when_some(self.detail["source"]["snapshot_id"].as_str(), |panel, id|
                panel.child(status("result-snapshot", format!("보존 스냅샷 {id}"))))
            .child(status("result-dataset-digest", format!("자료 SHA-256 {}",
                self.detail["pin"]["dataset_sha256"].as_str().unwrap_or_default())))
            .when(!planes.is_empty(), |panel| panel.child(status("result-plane", format!("기준면 {}", planes.join(", ")))))
    }

    fn result(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        let heading = match self.tab
        {
            Tab::Network => "네트워크 결과",
            Tab::Smith => "Smith 차트",
            Tab::Power => "전력과 손실",
            Tab::Polarization => "편파와 방사 수치",
            Tab::Pattern if self.pattern.show_surface => "3D 방사 패턴",
            Tab::Pattern if self.pattern.show_surface => "3D 방사 패턴",
            Tab::Pattern => "방사 절단면",
            Tab::Field => "필드 단면",
            Tab::Compare if self.comparison.has_record() => "측정 비교",
            Tab::Compare => "결과와 후보 비교",
            Tab::Studies => "수렴 연구 보고서",
            Tab::Sweep => "설계 스윕 후보",
            Tab::Import => "측정 자료 가져오기",
            Tab::Measurement => "시료와 교정 기록",
            Tab::Targets => "목표 평가",
            Tab::Advanced => "고급 분석 지원 범위",
            Tab::Matching => "외부 정합망",
        };
        let tabs = [("results-tab-network", "네트워크", Tab::Network),
            ("results-tab-smith", "Smith", Tab::Smith),
            ("results-tab-power", "전력 / 손실", Tab::Power),
            ("results-tab-polarization", "편파 / 수치 표", Tab::Polarization),
            ("results-tab-pattern", "방사 패턴", Tab::Pattern),
            ("results-tab-field", "필드", Tab::Field),
            ("results-tab-compare", "비교", Tab::Compare),
            ("results-tab-studies", "수렴 연구", Tab::Studies),
            ("results-tab-import", "가져오기", Tab::Import),
            ("results-tab-measurement", "측정 기록", Tab::Measurement),
            ("results-tab-targets", "목표 평가", Tab::Targets),
            ("results-tab-advanced", "고급 분석", Tab::Advanced),
            ("results-tab-matching", "외부 정합망", Tab::Matching),
            ("results-tab-sweep", "설계 스윕", Tab::Sweep)];
        let mut panel = div().flex_1().min_w_0().flex().flex_col().gap_2()
            .child(div().id("results-view-tabs").tab_group().tab_index(18).flex().flex_wrap().gap_2()
                .children(tabs.into_iter().enumerate().map(|(index, (id, text, tab))| {
                control(id, text, index as isize).aria_selected(tab == self.tab)
                    .when(tab == self.tab, |control| control.bg(rgb(0xe5eefc)))
                    .when(tab == Tab::Studies, |control| control.track_focus(self.study.tab_focus()))
                    .when(tab == Tab::Sweep, |control| control.track_focus(self.sweep.tab_focus()))
                    .on_click(action(cx, move |view, project| {
                        view.tab = tab;
                        view.load_view(project);
                    }))
            })))
            .child(section_title(heading));
        if self.tab == Tab::Compare
        {
            return panel.child(self.comparison.render(&self.detail, cx));
        }
        if self.tab == Tab::Studies
        {
            return panel.child(self.study.render_report(cx));
        }
        if self.tab == Tab::Sweep
        {
            return panel.child(self.sweep.render_candidates(cx));
        }
        if self.tab == Tab::Import
        {
            if self.measurement.has_import_draft()
            {
                return panel.child(control("measurement-import-resume","가져오기와 측정 기록 검토로 돌아가기",45)
                    .on_click(cx.listener(|workspace, _, window, cx| measurement::editor::resume_import(workspace,window,cx))));
            }
            return panel.child(self.import.render(cx));
        }
        if self.tab == Tab::Measurement
        {
            return panel.child(self.measurement.render(&self.detail, &self.comparison, cx));
        }
        if self.tab == Tab::Targets
        {
            return panel.child(self.target_assessment.render(&self.detail, self.source_identity(), cx));
        }
        if self.tab == Tab::Advanced
        {
            return panel.child(self.advanced.render(&self.detail, cx));
        }
        if self.tab == Tab::Matching
        {
            return panel.child(self.matching.render(cx));
        }
        if self.detail.is_null()
        {
            return panel.child(self.unselected(project,cx));
        }
        if self.tab == Tab::Network
        {
            return panel.children(self.study.return_to_report(&self.detail["source"], cx))
                .children(self.sweep.return_to_candidates(&self.detail["source"], cx))
                .child(self.network.render(&self.detail, self.source_identity(), cx))
                .child(self.export.render(&self.detail, self.network.has_fixed_markers(), cx))
                .child(self.transform.actions(&self.detail,cx));
        }
        if self.tab == Tab::Smith
        {
            return panel.child(self.transform.actions(&self.detail,cx))
                .child(self.smith.render(&self.detail, self.source_identity(), cx));
        }
        if self.tab == Tab::Power
        {
            return panel.child(self.power.render(self, cx));
        }
        if self.tab == Tab::Field
        {
            let conditions = source_conditions("field", &self.detail, self.source_identity(),
                power::reference(&self.detail["descriptor"]));
            return panel.child(self.field.render(conditions, cx));
        }
        let pattern = self.tab == Tab::Pattern;
        panel = panel.when(!pattern, |panel| panel.child(self.source_identity()));
        if self.metrics["status"] == "unavailable"
        {
            let message = match self.tab
            {
                Tab::Polarization => "방사 편파 미기록",
                Tab::Pattern => "방사 패턴 미기록",
                Tab::Power | Tab::Field | Tab::Network | Tab::Smith | Tab::Compare | Tab::Studies | Tab::Sweep | Tab::Import | Tab::Measurement | Tab::Targets | Tab::Advanced | Tab::Matching => unreachable!(),
            };
            return panel.when(pattern, |panel| panel.child(self.source_identity()))
                .child(empty::recording_status("result-power-state",message)).child(warnings(&self.metrics));
        }
        let samples = array(&self.metrics["rows"]);
        let Some(sample) = samples.get(self.frequency) else
        {
            return panel.child(status("result-power-state", "기록 주파수 미정".to_owned()));
        };
        let Some(frequency) = sample["frequency_hz"].as_f64() else
        {
            return panel.child(status("result-power-state", "기록 주파수 미정".to_owned()));
        };
        panel = panel.child(self.frequency_controls(samples.len(), frequency, cx));
        match self.tab
        {
            Tab::Polarization =>
            {
                let conditions = source_conditions("polarization", &self.detail, div(),
                    power::reference(&self.detail["descriptor"]));
                panel.child(self.radiation.render(&self.detail, conditions, &self.export, cx))
            }
            Tab::Pattern =>
            {
                let scope = if self.pattern.show_surface { "surface" } else { "cut" };
                let conditions = source_conditions(scope, &self.detail, self.source_identity(),
                    power::reference(&self.detail["descriptor"]));
                panel.child(self.pattern.render(conditions, cx))
            }
            Tab::Power | Tab::Field | Tab::Network | Tab::Smith | Tab::Compare | Tab::Studies | Tab::Sweep | Tab::Import | Tab::Measurement | Tab::Targets | Tab::Advanced | Tab::Matching => unreachable!(),
        }
    }

    /// @brief 원본에 봉인된 관측 주파수를 선택하고 이동 버튼 초점을 유지한다.
    fn frequency_controls(&self, count: usize, frequency: f64, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().id("result-frequency-controls").anchor_scroll(Some(self.frequency_anchor.clone()))
            .flex().flex_wrap().items_center().gap_2()
            .child(status("result-frequency", format!("관측 주파수 {:.9} GHz", frequency / 1e9)))
            .when(self.frequency > 0, |line| line.child(
                control("result-frequency-prev", "이전 주파수", 33).track_focus(&self.previous_frequency)
                    .on_click(action_with_focus(cx, |view, project| {
                        view.frequency = view.frequency.saturating_sub(1);
                        view.load_radiation(project);
                        (view.frequency == 0).then(|| view.next_frequency.clone())
                    })),
            ))
            .when(self.frequency + 1 < count, |line| line.child(
                control("result-frequency-next", "다음 주파수", 34).track_focus(&self.next_frequency)
                    .on_click(action_with_focus(cx, |view, project| {
                        view.frequency += 1;
                        view.load_radiation(project);
                        (view.frequency + 1 == array(&view.metrics["rows"]).len())
                            .then(|| view.previous_frequency.clone())
                    })),
            ))
    }
}

fn action(
    cx: &mut Context<Workspace>,
    handler: impl Fn(&mut ResultView, &Project) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static
{
    action_with_focus(cx, move |view, project| {
        handler(view, project);
        None
    })
}

fn action_with_focus(
    cx: &mut Context<Workspace>,
    handler: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static
{
    cx.listener(move |workspace, _, window, cx| {
        if let Some(focus) = workspace.update_results(&handler).flatten()
        {
            focus.focus(window, cx);
        }
        cx.notify();
    })
}

fn array(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// @brief 차트 곁에 같은 봉인 자료와 선택 포트의 조건을 표시한다.
fn source_conditions(scope: &'static str, detail: &Value, identity: Div, reference: String) -> Stateful<Div>
{
    let source = match detail["source"]["kind"].as_str()
    {
        Some("solver") => "완료 해석 원본",
        Some("sweep") => "설계 스윕 후보",
        _ if detail["source"]["snapshot_id"].is_string() => "보존 스냅샷 자료",
        _ => "저장 개정 자료",
    };
    let states = &detail["states"];
    let id = format!("{scope}-result-conditions");
    let validation = advanced::validation_state;
    div().id(id.clone()).accessibility_id(id).role(Role::Group).aria_label("선택한 결과 조건")
        .w(px(234.)).max_w_full().flex_none().flex().flex_col().gap_2().p_2()
        .bg(rgb(0xf8fafc)).border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3))
        .child(section_title("결과 조건"))
        .child(status(format!("{scope}-result-origin"), source.to_owned()))
        .child(identity)
        .child(status(format!("{scope}-result-reference"), reference))
        .when(detail["descriptor"]["z0_frequency_dependent"] == true, |panel| {
            panel.child(status(format!("{scope}-result-variable-reference"),
                "기준 임피던스는 선택 표본의 주파수에 해당합니다.".to_owned()))
        })
        .child(status(format!("{scope}-result-validation"), format!("수치 {} · 물리 {}",
            validation(&states["numerical"]), validation(&states["physics"]))))
        .child(status(format!("{scope}-result-physical-evidence"), format!("제작 {} · 측정 {}",
            validation(&states["manufacturing"]), validation(&states["measurement"]))))
}

fn status(id: impl Into<gpui::SharedString>, text: String) -> Stateful<Div>
{
    let id: gpui::SharedString = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Label).aria_value(text.clone())
        .text_sm().text_color(rgb(0x425970)).child(text)
}

fn source_button(id: String, title: String, index: usize, selected: bool) -> Stateful<Div>
{
    div().id(id.clone()).accessibility_id(id).role(Role::Button)
        .aria_label(title.clone()).aria_selected(selected).tab_index(25 + index as isize)
        .px_2().py_1().border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3))
        .focus(|style| style.border_color(rgb(0x125ca5))).hover(|style| style.bg(rgb(0xe5eefc)))
        .when(selected, |entry| entry.border_color(rgb(0x125ca5)).bg(rgb(0xe5eefc)))
        .cursor_pointer().text_sm().child(title)
}

pub(crate) fn power_table(items: &[&Value]) -> Stateful<Div>
{
    table("result-power-table", "전력과 효율 표", &["성분", "기록 값", "기준", "상태"],
        items.iter().map(|row| power_row(row)).collect())
}

fn power_row(row: &Value) -> (String, Vec<String>)
{
    let key = row["key"].as_str().unwrap_or_default();
    let title = row["label"].as_str().unwrap_or_default().to_owned();
    let unit = match row["unit"].as_str()
    {
        Some("W*s^2") => "W·s²",
        Some(unit) => unit,
        None => "",
    };
    let value = row["value"].as_f64().map_or_else(|| "—".to_owned(), |number| {
        if unit == "W·s²"
        {
            format!("{number:.8e} {unit}")
        }
        else
        {
            format!("{number:.8} {unit}")
        }
    });
    let basis = match row["denominator"].as_str()
    {
        Some("accepted") => "수용 전력",
        Some("incident") => "입사 전력",
        _ => "—",
    };
    let state = match row["state"].as_str()
    {
        Some("computed_unvalidated") => "계산 · 미검증",
        Some("overflow") => "표현 범위 초과",
        _ => "미기록",
    };
    (format!("result-power-{key}"), vec![title, value, basis.to_owned(), state.to_owned()])
}

fn table(
    id: &'static str, title: &'static str, columns: &[&'static str], rows: Vec<(String, Vec<String>)>,
) -> Stateful<Div>
{
    table_with_spans(id,title,columns,&[],rows)
}

pub(crate) fn table_with_spans(
    id: &'static str, title: &'static str, columns: &[&'static str], spans: &[u16], rows: Vec<(String, Vec<String>)>,
) -> Stateful<Div>
{
    let span = |index| spans.get(index).copied().unwrap_or(1);
    let width = (0..columns.len()).map(span).sum();
    let header = div().id(format!("{id}-header")).role(Role::Row).aria_row_index(0)
        .grid().grid_cols(width).gap_2().px_2().py_1().bg(rgb(0xe8edf4))
        .children(columns.iter().copied().enumerate().map(|(index, text)|
            div().id(format!("{id}-header-{index}")).col_span(span(index)).role(Role::ColumnHeader).aria_column_index(index)
                .aria_label(text).child(text)));
    div().id(id).accessibility_id(id).role(Role::Table)
        .aria_label(title).aria_row_count(rows.len() + 1).aria_column_count(columns.len())
        .text_sm().border_1().border_color(rgb(0xd0d8e3)).child(header)
        .children(rows.into_iter().enumerate().map(|(index, (id, cells))| {
            div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(index + 1)
                .grid().grid_cols(width).gap_2().px_2().py_1()
                .bg(rgb(if index % 2 == 0 { 0xffffff } else { 0xf4f6f9 }))
                .children(cells.into_iter().enumerate().map(|(column, text)| {
                    let cell = format!("{id}-{column}");
                    div().id(cell.clone()).col_span(span(column)).accessibility_id(cell).role(Role::Cell).aria_column_index(column)
                        .aria_label(text.clone()).child(text)
                }))
        }))
}

fn warnings(metrics: &Value) -> Div
{
    div().flex().flex_col().gap_1()
        .children(array(&metrics["warnings"]).iter().filter_map(Value::as_str).enumerate()
            .map(|(index, text)| status(format!("result-power-warning-{index}"), text.to_owned())))
}
