//! @brief 저장된 2D 기판과 S11을 그리고 사용자 동작을 프로젝트 코어에 연결한다.

use gpui::{
    Bounds, ClickEvent, Context, FocusHandle, Hsla, MouseButton, MouseMoveEvent, PathBuilder, Pixels, Point, Role, ScrollHandle, SharedString,
    Window, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use tracewave_core::{BoardDrawing, Catalog, HistoryRequest, MoveReceipt, MoveRequest, NetworkDataset, Project, Reflection, Result};
use uuid::Uuid;
use crate::board_scene::{Drawing, LayerVisibility, Viewport};
use crate::orbit::OrbitView;
use crate::output_view::OutputView;
use crate::result_view::ResultView;

mod adopted_copy;
mod board_edit;
mod board_focus;
pub(crate) use board_focus::f11_available;
mod board_tools;
mod commands;
mod compact_design;
mod design_panels;
mod focus_reveal;
pub(crate) use focus_reveal::FocusTarget;
mod physical_navigation;
mod draw_geometry;
mod geometry_properties;
mod input_review;
mod job_view;
mod literature;
mod object_name;
mod port_view;
pub(super) use job_view::job_state_label;
mod pcb_import;
mod problems_view;
mod rule_names;
mod project_bar;
pub(crate) use project_bar::saved_caption;
mod review_layout;
mod row_navigation;
mod solver_conditions;
mod solver_run;
mod stack_editor;
mod surface_editor;
mod scenario_editor;
mod installation_editor;
mod part_editor;
mod study_progress;
pub(super) use study_progress::state as study_state_label;
mod target_band;

use draw_geometry::Tool;
use target_band::{PendingTargetInput, TargetDeparture};

#[derive(Clone, Copy, PartialEq)]
enum Pane
{
    Design,
    Results,
    Output,
    Jobs,
    Problems,
    Cad,
    TargetBand,
    Conditions,
    SolverReview,
    GridStudy,
    StudyProgress,
}

pub struct Workspace
{
    project: Project,
    title: SharedString,
    length_unit: tracewave_core::LengthDisplayUnit,
    board: Rc<BoardDrawing>,
    drawing: Rc<Drawing>,
    visibility: LayerVisibility,
    board_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    board_edit: board_edit::BoardEdit,
    board_focus: board_focus::BoardFocus,
    compact_design: compact_design::CompactDesign,
    entity_focus: Option<design_panels::EntityRows>,
    stack_editor: Option<stack_editor::StackEditor>,
    surface_editor: Option<surface_editor::SurfaceEditor>,
    scenario_editor: Option<scenario_editor::ScenarioEditor>,
    installation_editor: Option<installation_editor::InstallationEditor>,
    part_editor: Option<part_editor::PartEditor>,
    object_name: Option<object_name::NameEdit>,
    name_menu: Option<object_name::menu::NameMenu>,
    name_list: Option<object_name::NameList>,
    name_list_focus: Option<FocusHandle>,
    port_view: Option<port_view::PortView>,
    /// @brief 속성 창을 닫아도 저장하기 전까지 적용한 급전의 비교표를 보존한다.
    pending_port: Option<port_view::PendingPort>,
    pending_name: Option<object_name::PendingName>,
    port_view_focus: Option<focus_reveal::FocusTarget>,
    board_name_focus: Option<FocusHandle>,
    board_save_focus: Option<focus_reveal::FocusTarget>,
    conductor_name_focus: Option<FocusTarget>,
    geometry_draft: Option<draw_geometry::Draft>,
    drawing_tool_focus: Option<board_tools::Toolbar>,
    physical_focus: Option<[FocusHandle; 5]>,
    viewport: Viewport,
    selected: Option<Uuid>,
    geometry_properties: Option<geometry_properties::GeometryProperties>,
    geometry_property_focus: Option<FocusHandle>,
    datasets: Vec<NetworkDataset>,
    solved: Vec<NetworkDataset>,
    solved_error: Option<String>,
    dataset_index: usize,
    series: Option<Rc<Reflection>>,
    chart_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    sample: Option<usize>,
    error: Option<String>,
    result_error: Option<String>,
    /// @brief 결과 화면을 열 때만 별도로 할당하고 본창 상태에서 수명을 관리한다.
    pub(crate) results: Option<Box<ResultView>>,
    results_tab_focus: Option<FocusHandle>,
    design_tab_focus: Option<FocusHandle>,
    cad_tab_focus: Option<FocusHandle>,
    output_tab_focus: Option<FocusHandle>,
    save_revision_focus: Option<FocusHandle>,
    target_band: Option<target_band::TargetBandView>,
    target_departure: Option<PendingTargetInput>,
    conditions: Option<Box<solver_conditions::ConditionsView>>,
    solver_execution: Option<solver_run::SolverExecution>,
    grid_study: Option<Box<solver_conditions::GridStudy>>,
    study_progress: Option<Box<study_progress::StudyProgress>>,
    study_watch: Option<Uuid>,
    rule_results: Option<target_band::RuleResults>,
    jobs: Option<job_view::JobView>,
    job_dock: job_view::JobDock,
    job_dock_generation: Uuid,
    problems: Option<problems_view::ProblemView>,
    pane: Pane,
    output: Option<OutputView>,
    pcb_import: Option<pcb_import::ImportView>,
    literature: Option<literature::LiteratureView>,
    pub(crate) scroll: ScrollHandle,
    pub(crate) orbit: Option<OrbitView>,
    mesh_error: Option<String>,
    previous: Option<adopted_copy::Original>,
}

impl Workspace
{
    /// @brief 미적용 목표·설계 입력이 있으면 이동 결정을 먼저 표시한다.
    fn request_navigation(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.results.as_deref().is_some_and(ResultView::registering_field_study)
        {
            return;
        }
        if pane == self.pane || !self.request_target_departure(TargetDeparture::Navigate(pane),window,cx)
        {
            self.navigate_main(pane,window,cx);
        }
    }

    /// @brief 본창의 작업 보기를 열고 기존 작업 및 저장 상태를 표시한다.
    fn navigate_main(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane == Pane::Results && pane != self.pane && let Some(results) = &mut self.results
        {
            results.end_export();
        }
        match pane
        {
            Pane::Design => self.show_design(cx),
            Pane::Results => self.show_result_list(window,cx),
            Pane::Output =>
            {
                if let Some(output) = &mut self.output
                {
                    output.refresh(&self.project);
                }
                else
                {
                    self.output = Some(OutputView::open(&self.project, &self.scroll, window,cx));
                }
                self.cancel_board_drag(cx);
                self.pane = Pane::Output;
                self.scroll.set_offset(Default::default());
                OutputView::watch(self,cx);
            }
            Pane::Jobs => self.open_jobs(window,cx),
            Pane::Problems => self.open_problems(window,cx),
            Pane::Cad => self.open_cad_view(window,cx),
            Pane::TargetBand => self.open_target_band(cx),
            Pane::Conditions => self.open_solver_conditions(window,cx),
            Pane::SolverReview => self.open_solver_review(window,cx),
            Pane::GridStudy =>
            {
                if self.grid_study.is_some()
                {
                    self.return_to_grid_study(window, cx);
                }
            }
            Pane::StudyProgress => self.open_study_progress(None, window, cx),
        }
        if matches!(pane,Pane::Design | Pane::Results | Pane::Output)
        {
            self.focus_opened(window,cx);
        }
        cx.notify();
    }

    /// @brief 차단 화면이 열려 있는 동안 본창 도구의 실행을 막는다.
    pub(crate) fn has_input_review(&self) -> bool
    {
        self.target_departure.is_some() || self.has_study_decision() || self.literature.is_some() || self.has_physical_editor()
            || self.results.as_deref().is_some_and(ResultView::registering_field_study)
    }

    /// @brief 적층과 외부 환경 대화상자를 표시하는 동안 본창 명령을 차단한다.
    fn has_physical_editor(&self) -> bool
    {
        self.stack_editor.is_some()
            || self.surface_editor.is_some()
            || self.scenario_editor.is_some()
            || self.installation_editor.is_some()
            || self.part_editor.is_some()
    }

    /// @brief Window 닫기 요청에서도 같은 입력 확인 뒤 작업자를 회수한다.
    pub(crate) fn prepare_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        !self.block_stack_close(window, cx)
            && !self.block_surface_close(window, cx)
            && !self.block_scenario_close(window, cx)
            && !self.block_installation_close(window, cx)
            && !self.block_part_close(window, cx)
            && !self.block_literature_close(true, window, cx)
            && !self.block_field_registration_close(window, cx)
            && !self.request_target_departure(TargetDeparture::CloseWindow, window, cx)
            && !self.block_editor_exit(false, window, cx)
            && self.stop_solver_for_close(cx)
    }

    /// @brief 창 닫기와 원래 프로젝트 복귀에서 출력 좌표와 연구 입력을 차례로 확인한다.
    fn block_editor_exit(&mut self, original: bool, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        if let Some(output) = self.output.as_mut()
            && let Some(focus) = output.pin_exit_focus(&self.scroll, cx)
        {
            self.navigate_main(Pane::Output, window, cx);
            focus.focus(window, cx);
            cx.notify();
            return true;
        }
        self.block_study_exit(original, window, cx)
    }

    /// @brief 직접 편집을 시작하기 전에 열려 있는 설계 초안을 검사한다.
    fn design_is_editing(&self) -> bool
    {
        self.has_physical_editor() || self.geometry_properties.is_some()
            || self.geometry_draft.is_some() || self.object_name.is_some()
            || self.port_view.as_ref().is_some_and(port_view::PortView::editing)
    }

    /// @brief 아직 확인할 결과가 있는 경우를 제외하고 2D 설계 보기로 돌아간다.
    fn show_design(&mut self, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.board_edit.clear_checked_location();
        self.pane = Pane::Design;
        if self.port_view.as_ref().is_some_and(port_view::PortView::showing_sources)
        {
            self.scroll.set_offset(Default::default());
        }
        else if !self.results.as_deref().is_some_and(ResultView::keep_state)
        {
            self.results = None;
        }
        cx.notify();
    }

    /// @brief 현재 프로젝트를 바꾸지 않고 제조업체 원문을 후보 문서에 연결한다.
    pub(crate) fn review_pcb_source(&self, source: &Value, catalog: &Catalog) -> Result<(Value,Value)>
    {
        let input = json!({"expected_revision":self.project.head(),"selection_id":Uuid::new_v4(),
            "specification":{"source":source,"materials":[]}});
        let review = self.review_pcb_input(&input,catalog)?;
        Ok((input,review))
    }

    /// @brief 같은 기준 개정에서 검토 중인 사용자 입력을 다시 검사한다.
    pub(crate) fn review_pcb_input(&self, input: &Value, catalog: &Catalog) -> Result<Value>
    {
        self.project.pcb_selection_preview(input,catalog)
    }

    /// @brief 적층이나 급전을 편집한 후보에서만 접면 차단 안내를 함께 받는다.
    pub(crate) fn review_pcb_changes(&self, input: &Value, catalog: &Catalog)
        -> Result<(Value, std::collections::BTreeMap<Uuid, [Option<f64>; 2]>)>
    {
        self.project.desktop_pcb_selection_preview(input, catalog)
    }

    /// @brief 현재 기록자가 보유한 기존 층 및 재료의 안정 ID를 조회한다.
    pub(crate) fn pcb_selection_context(&self) -> Result<Value>
    {
        self.project.pcb_selection_context()
    }

    /// @brief 제조업체 후보를 검토한 시점의 기판으로 급전 좌표 입력의 기준을 고정한다.
    pub(crate) fn pcb_reference_scene(&self, revision: Uuid) -> Result<Value>
    {
        self.project.design_scene(revision)
    }

    /// @brief 검토된 후보를 공용 프로젝트 기록자에 넘기고 본창의 미저장 상태를 갱신한다.
    pub(crate) fn apply_pcb_review(&mut self, input: &Value, hash: &str, command: Uuid, catalog: &Catalog,
        cx: &mut Context<Self>) -> Result<Uuid>
    {
        if self.design_is_editing() || self.has_input_review() || self.pcb_import_is_open()
            || self.conditions.as_ref().is_some_and(|view| view.editing_conditions())
            || self.target_band.as_ref().is_some_and(|band| band.has_draft())
            || self.results.as_ref().is_some_and(|view| view.has_edit_draft())
        {
            return Err(tracewave_core::Error::Schema("본창에서 열어 둔 편집을 마친 뒤 후보를 채택해 주세요."));
        }
        let applied = self.project.apply_pcb_review(input,hash,command,catalog)?;
        self.error = self.sync_design(false).err().map(|error| format!("기판 변경 적용 후 화면 갱신 실패 · {error}"));
        cx.notify();
        Ok(applied.new_revision)
    }

    pub fn open(path: &Path, cad_manifest: Option<&Path>) -> Result<Self>
    {
        Self::from_project(Project::open(path)?, cad_manifest)
    }

    pub(crate) fn from_project(project: Project, cad_manifest: Option<&Path>) -> Result<Self>
    {
        let saved = project.saved_revision();
        let document = project.read_revision(saved)?;
        let title = document["metadata"]["name"].as_str()
            .ok_or(tracewave_core::Error::Schema("프로젝트 이름이 필요합니다."))?;
        let board = project.board_drawing(saved)?;
        let drawing = describe_board(&project,saved,&board);
        let datasets = project.network_datasets(saved)?;
        let (solved, solved_error) = match project.openems_datasets()
        {
            Ok(solved) => (solved, None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        let mut orbit = None;
        let mut mesh_error = None;
        if let Some(manifest) = cad_manifest
        {
            match OrbitView::from_manifest(manifest, &project)
            {
                Ok(view) => orbit = Some(view),
                Err(error) => mesh_error = Some(error.to_string()),
            }
        }
        let pane = if orbit.is_some() { Pane::Cad } else { Pane::Design };
        let mut view = Self {
            project,
            title: title.to_owned().into(),
            length_unit: tracewave_core::LengthDisplayUnit::from_document(&document),
            board: Rc::new(board),
            drawing: Rc::new(drawing),
            visibility: LayerVisibility::default(),
            board_bounds: Rc::default(),
            board_edit: board_edit::BoardEdit::default(),
            compact_design: compact_design::CompactDesign::default(),
            board_focus: board_focus::BoardFocus::default(),
            entity_focus: None,
            stack_editor: None,
            surface_editor: None,
            scenario_editor: None,
            installation_editor: None,
            part_editor: None,
            object_name: None,
            name_menu: None,
            name_list: None,
            name_list_focus: None,
            port_view: None,
            pending_port: None,
            pending_name: None,
            port_view_focus: None,
            board_name_focus: None,
            board_save_focus: None,
            conductor_name_focus: None,
            geometry_draft: None,
            drawing_tool_focus: None,
            physical_focus: None,
            viewport: Viewport::default(),
            selected: None,
            geometry_properties: None,
            geometry_property_focus: None,
            datasets,
            solved,
            solved_error,
            dataset_index: 0,
            series: None,
            chart_bounds: Rc::default(),
            sample: None,
            error: None,
            result_error: None,
            results: None,
            results_tab_focus: None,
            design_tab_focus: None,
            cad_tab_focus: None,
            output_tab_focus: None,
            save_revision_focus: None,
            target_band: None,
            literature: None,
            target_departure: None,
            conditions: None,
            solver_execution: None,
            grid_study: None,
            study_progress: None,
            study_watch: None,
            rule_results: None,
            jobs: None,
            job_dock: job_view::JobDock::default(),
            job_dock_generation: Uuid::new_v4(),
            problems: None,
            pane,
            output: None,
            pcb_import: None,
            scroll: ScrollHandle::new(),
            orbit,
            mesh_error,
            previous: None,
        };
        view.load_curve();
        Ok(view)
    }

    fn load_curve(&mut self)
    {
        self.series = None;
        self.sample = None;
        self.result_error = None;
        if let Some((dataset, solved)) = self.selected_dataset()
        {
            let curve = if solved
            {
                self.project.openems_reflection(dataset.id)
            }
            else
            {
                self.project.reflection(self.project.saved_revision(), dataset.id)
            };
            match curve
            {
                Ok(curve) =>
                {
                    self.sample = Some(0);
                    self.series = Some(Rc::new(curve));
                }
                Err(error) =>
                {
                    let more = self.datasets.len() + self.solved.len() > 1;
                    self.result_error = Some(board_tools::feedback::curve_error(&error, more));
                }
            }
        }
    }

    fn selected_dataset(&self) -> Option<(&NetworkDataset, bool)>
    {
        let index = self.dataset_index;
        if index < self.datasets.len()
        {
            self.datasets.get(index).map(|dataset| (dataset, false))
        }
        else
        {
            self.solved.get(index - self.datasets.len()).map(|dataset| (dataset, true))
        }
    }

    fn save_move(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let unsaved = self.project.head() != self.project.saved_revision();
        let status = (|| -> Result<()> {
            if !unsaved
            {
                let Some(geometry_id) = self.selected else
                {
                    return Ok(());
                };
                self.project.move_conductor(&MoveRequest {
                    request_key: Uuid::new_v4(),
                    command_id: Uuid::new_v4(),
                    expected_revision: self.project.head(),
                    geometry_id,
                    dx_mm: 1.0,
                    dy_mm: 0.0,
                })?;
            }
            self.finish_edit()
        })();
        if unsaved && status.is_ok()
        {
            self.focus_saved_design(window, cx);
        }
        self.error = status.err().map(|error| board_tools::feedback::move_error(&error));
        cx.notify();
    }

    fn focus_saved_design(&self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(focus) = &self.board_edit.focus
        {
            focus.focus(window, cx);
        }
    }

    fn finish_edit(&mut self) -> Result<()>
    {
        self.sync_design(true)
    }

    /// @brief 결과 영역의 단축키와 저장 단추에서 같은 편집 개정을 저장한다.
    fn save_pending_revision(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let focus = self.target_constraints_save_focus();
        self.error = self.finish_edit().err().map(|error| error.to_string());
        if self.error.is_none()
        {
            if let Some(focus) = focus
            {
                focus.focus(window, cx);
            }
        }
        cx.notify();
    }

    /// @brief 적용한 이름을 먼저 표시하고 저장 명령은 기존 개정 경계에서 처리한다.
    fn sync_design(&mut self, save: bool) -> Result<()>
    {
        let head = self.project.head();
        let board = self.project.board_drawing(head)?;
        let drawing = describe_board(&self.project,head,&board);
        let datasets = self.project.network_datasets(head)?;
        let document = self.project.read_revision(head)?;
        let title = document["metadata"]["name"].as_str()
            .ok_or(tracewave_core::Error::Schema("프로젝트 이름이 필요합니다."))?;
        let selection = self.selected_dataset().map(|(data, solved)| (data.id, solved));
        if save
        {
            self.project.save(head)?;
        }
        self.title = title.to_owned().into();
        self.board = Rc::new(board);
        self.drawing = Rc::new(drawing);
        if let Some(list) = &mut self.name_list
        {
            list.refresh(self.project.desktop_rename_items(head)?);
        }
        self.clear_hidden_selection();
        if self.datasets.iter().map(|row| row.id).ne(datasets.iter().map(|row| row.id))
        {
            self.datasets = datasets;
            if let Some((previous, solved)) = selection
            {
                self.dataset_index = if solved
                {
                    self.solved.iter().position(|row| row.id == previous).map(|index| index + self.datasets.len()).unwrap_or(0)
                }
                else
                {
                    self.datasets.iter().position(|row| row.id == previous).unwrap_or(0)
                };
            }
            self.load_curve();
        }
        if save
        {
            if let Some(ports) = &mut self.port_view
            {
                ports.refresh(self.project.desktop_saved_ports(head)?, self.pending_port.as_ref());
            }
            self.pending_port = None;
            self.pending_name = None;
            self.update_saved_target_constraints()?;
        }
        Ok(())
    }

    /// @brief 프로젝트 편집 이력을 적용하고 패널이 사용하는 새 저장 개정을 읽는다.
    fn apply_history_edit(&mut self, undo: bool) -> Result<MoveReceipt>
    {
        let request = HistoryRequest {
            request_key: Uuid::new_v4(),
            command_id: Uuid::new_v4(),
            expected_revision: self.project.saved_revision(),
        };
        let receipt = if undo { self.project.undo(&request)? } else { self.project.redo(&request)? };
        if let Some(id) = receipt.changed_ids.iter().find(|id| self.drawing.has_entity(**id))
        {
            self.selected = Some(*id);
        }
        self.finish_edit()?;
        Ok(receipt)
    }

    fn history_command(&mut self, undo: bool, cx: &mut Context<Self>)
    {
        self.error = self.apply_history_edit(undo).err().map(|error| error.to_string());
        cx.notify();
    }

    fn point_at_sample(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        if let (Some(series), Some(bounds)) = (&self.series, self.chart_bounds.get())
        {
            let first = series.samples.first().expect("검증한 표본이 필요합니다.").frequency_hz;
            let last = series.samples.last().expect("검증한 표본이 필요합니다.").frequency_hz;
            let fraction = (f64::from(event.position.x - bounds.left()) / f64::from(bounds.size.width))
                .clamp(0.0, 1.0);
            let nearest = series.sample_index(first + fraction * (last - first));
            if nearest != self.sample
            {
                self.sample = nearest;
                cx.notify();
            }
        }
    }

    fn clear_hidden_selection(&mut self)
    {
        if self.selected.is_some_and(|id| !self.drawing.has_entity(id) || !self.drawing.shows_entity(id,&self.visibility))
        {
            self.selected = None;
        }
    }


    fn layer_panel(&self, cx: &mut Context<Self>) -> impl IntoElement
    {
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("2D 레이어 표시").text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD))
            .child(div().flex().flex_col().gap(px(1.)).text_size(px(13.)).line_height(px(18.))
                .when(self.drawing.has_board(), |layers| layers.child(
                    layer_control("board-outline".into(),"기판 외곽",!self.visibility.hide_board,36)
                        .bg(rgb(0xffffff)).border_color(gpui::rgba(0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.visibility.hide_board = !this.visibility.hide_board;
                            cx.notify();
                        })),
                ))
                .children(self.drawing.layers.iter().enumerate().map(|(index,layer)| {
                    let id = layer.id;
                    let visible = !self.visibility.hidden_layers.contains(&id);
                    layer_control(format!("board-layer-{id}").into(),&layer.name,visible,37 + index as isize)
                        .bg(rgb(0xffffff)).border_color(gpui::rgba(0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.visibility.hidden_layers.remove(&id)
                            {
                                this.visibility.hidden_layers.insert(id);
                            }
                            this.cancel_board_drag(cx);
                            this.clear_drawing_cursor(cx);
                            this.clear_hidden_selection();
                            cx.notify();
                        }))
                })))
    }

    fn board_panel(&self, height: Pixels, window: &Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        let drawing = self.drawing.clone();
        let visibility = self.visibility.clone();
        let dimensions = self.board_bounds.clone();
        let hitbox = Rc::new(Cell::new(None));
        let release_target = hitbox.clone();
        let (viewport, selected) = (self.viewport, self.selected);
        let unit = self.length_unit;
        let (symbol, _) = crate::core_display::unit_caption(unit);
        let line = self.board.conductors.iter().find(|line| Some(line.id) == selected);
        let selected_label = selected.map_or_else(|| "선택한 도형 없음".to_owned(), |id| {
            let identifier = id.to_string();
            let name = self.drawing.name(id).or_else(|| line.map(|line| line.name.as_str())).unwrap_or(&identifier);
            let label = if name == identifier {identifier} else {format!("{name} · {identifier}")};
            match line
            {
                Some(line) => format!("{label} · X {} → {} {symbol}",
                    crate::core_display::drawing_length(unit.from_mm(line.start_mm[0]), 3),
                    crate::core_display::drawing_length(unit.from_mm(line.end_mm[0]), 3)),
                None => label,
            }
        });
        let unsaved = self.project.head() != self.project.saved_revision();
        let history = self.project.history_status();
        let drawing_shape = self.geometry_draft.as_ref();
        let editing = self.design_is_editing();
        let snap = self.board_edit.snapping && self.geometry_properties.is_none();
        let preview = selected.and_then(|id| self.board_edit.preview(id));
        let draft_picture = drawing_shape.map(|draft| draft.picture());
        let checked_point = (!editing && !unsaved).then(|| self.board_edit.checked_location(self.project.saved_revision(), selected)).flatten();
        let shape_count = self.drawing.visible_shape_count(&self.visibility);
        let terminals = self.port_view.as_ref().and_then(port_view::PortView::draft_terminals)
            .map(|ids| drawing.terminal_preview(ids, &visibility));
        let mut description = format!("기판의 평면 도형 {shape_count}개 · 단위 {symbol}");
        let (legend, caption) = if let Some(pair) = &terminals
        {
            description.push_str(&format!(" · {}", pair.accessible_name()));
            (Some(pair.legend()), None)
        }
        else
        {
            (None, Some(label("selected-conductor", selected_label)))
        };
        description.push_str(" · 휠로 포인터 위치 확대와 축소 · 가운데 단추로 화면 이동");
        let key_hint = self.board_edit.key_hint(window, &mut description, self.can_type_geometry_coordinate());
        let board_title = self.drawing.board_name.as_deref().unwrap_or("기판");
        let action_bar = self.drawing_tools(cx);
        let area = div().w_full().relative();
        let (height, area) = self.board_focus.fit_height(height, area, cx);

        div().w_full().min_w_0().flex().flex_col().gap_2()
            .when(window.viewport_size().height < px(800.), |column| column.gap_1())
            .when(self.board_focus.active, |column| column.flex_1().min_h(px(350.)))
            .child(div().flex().items_center().justify_between().gap_2().min_w_0().flex_none()
                .child(section_title(format!("{board_title} · {symbol}")).min_w_0().truncate())
                .children(key_hint)
                .when_some(self.board_view_button(cx), |row, button| row.child(button)))
            .child(action_bar)
            // 단자 번호와 이름도 도구와 함께 먼저 배치해 실제 남은 높이만 도면에 할당한다.
            .children(legend)
            .child(area
                .when(self.board_focus.active, |area| area.flex().flex_col().flex_1().min_h(height))
                .child(div().id("board-drawing").accessibility_id("board-drawing").role(Role::Image)
                .aria_label(description)
                .w_full().h(height).overflow_hidden()
                .when(self.board_focus.active, |drawing| drawing.flex_1().min_h(height))
                .bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
                .map(|board| self.board_edit.track_canvas(board, cx))
                .when(self.board_edit.is_panning(), |board| board.cursor(gpui::CursorStyle::ClosedHand))
                .on_scroll(cx.listener(Self::zoom_board_at_pointer))
                .on_mouse_down(MouseButton::Middle, cx.listener(Self::begin_board_pan))
                .on_mouse_up(MouseButton::Middle, cx.listener(Self::end_board_pan))
                .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::release_outside_board))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::begin_board_drag))
                .on_click(cx.listener(|view, event: &ClickEvent, window, cx| {
                    if let ClickEvent::Mouse(mouse) = event && mouse.up.button == MouseButton::Left
                        && view.board_edit.accepts_click()
                    {
                        let picked = view.pick_port_terminal_at(mouse.up.position, window, cx);
                        if !picked && view.geometry_draft.is_some()
                        {
                            view.draw_click(mouse.up.position, window, cx);
                        }
                    }
                }))
                // @brief Space로 후보를 고를 때 키보드 전환을 포인터 이탈로 오인하지 않는다.
                .when(self.geometry_draft.is_some(), |board|
                {
                    board.hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
                })
                .on_hover(cx.listener(|view, hovered, _, cx| {
                    if !hovered
                    {
                        view.stop_board_pan(cx);
                        view.clear_drawing_cursor(cx);
                    }
                }))
                .on_mouse_move(cx.listener(Self::move_board_drag))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::end_board_drag))
                .on_mouse_up_out(MouseButton::Left, cx.listener(move |view, event, window, cx|
                {
                    view.release_after_key(event, release_target.take(), window, cx);
                }))
                .on_key_down(cx.listener(Self::board_key))
                .child(canvas(move |bounds, window, _|
                {
                    dimensions.set(Some(bounds));
                    hitbox.set(Some(window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal)));
                }, move |bounds, _, window, cx|
                {
                    let projection = viewport.projection(&drawing, bounds);
                    if snap
                    {
                        projection.paint_grid(window, bounds);
                    }
                    if let Some(pair) = &terminals
                    {
                        pair.paint(&drawing, &visibility, &projection, bounds, window, cx);
                    }
                    else
                    {
                        drawing.paint(window, &projection, selected, &visibility);
                    }
                    if let Some(picture) = &draft_picture
                    {
                        picture.paint(window, &projection);
                    }
                    if let Some(id) = selected.filter(|_| !editing && !unsaved)
                    {
                        drawing.paint_endpoints(window, &projection, id, preview);
                    }
                    if let Some(location) = checked_point
                    {
                        paint_checked_location(window, projection.apply(location));
                    }
                }).size_full())).children(self.board_feedback(unit)))
            .children(caption)
            .when_some(checked_point, |board, [x, y]| board.child(label("board-checked-location",
                format!("검사 위치 · X {:.4} {symbol} · Y {:.4} {symbol}", unit.from_mm(x), unit.from_mm(y)))))
            .children(self.drawing.omissions.iter().enumerate().map(|(index,message)| {
                let id = format!("board-scene-omission-{index}");
                div().id(id.clone()).accessibility_id(id).role(Role::Label).aria_value(message.clone()).child(message.clone())
            }))
            .child(div().flex().flex_wrap().gap_2()
                .when(!editing && (unsaved || line.is_some()), |actions| {
                    let text = if unsaved { "미저장 개정 저장" } else { "X +1 mm 이동 후 저장" };
                    let button = control("move-conductor", text, 5).on_click(cx.listener(Self::save_move));
                    if let Some(focus) = self.board_save_focus.as_ref().filter(|_| unsaved)
                    {
                        actions.child(focus.track(button))
                    }
                    else
                    {
                        actions.child(button)
                    }
                })
                .when(!editing, |actions| actions.when_some(self.port_view_focus.as_ref(), |actions, focus| {
                    actions.child(focus.track(control("ports-open", "급전 포트", 42)
                        .on_click(cx.listener(|view, _, window, cx| view.open_saved_ports(window, cx)))))
                }))
                .when(!editing && !unsaved, |actions| actions
                    .when_some(self.name_list_focus.as_ref(), |actions, focus| actions.child(control("object-names-open", "객체 이름", 43)
                        .track_focus(focus).on_click(cx.listener(|view, _, window, cx| view.open_name_list(window, cx)))))
                    .when_some(self.board_name_focus.as_ref().filter(|_| self.drawing.board_name.is_some()),
                        |actions, focus| actions.child(self.name_button(None, focus, cx)))
                    .when_some(self.conductor_name_focus.as_ref().zip(selected),
                        |actions, (focus, id)| actions.child(focus.track_input(self.name_button(Some(id), &focus.handle(), cx)))))
                .when(!editing && !unsaved && history.can_undo, |actions| actions.child(
                    control("undo-conductor", "실행 취소", 14)
                        .on_click(cx.listener(|view, _, _, cx| view.history_command(true, cx))),
                ))
                .when(!editing && !unsaved && history.can_redo, |actions| actions.child(
                    control("redo-conductor", "다시 실행", 15)
                        .on_click(cx.listener(|view, _, _, cx| view.history_command(false, cx))),
                )))
    }

    /// @brief 현재 저장 개정의 선택된 도형에 같은 속성 편집 진입점을 제공한다.
    fn geometry_property_button(&self, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>>
    {
        let editable = !self.design_is_editing() && self.project.head() == self.project.saved_revision()
            && self.selected.is_some();
        self.geometry_property_focus.as_ref().filter(|_| editable).map(|focus| {
            let button = board_tools::panel_command("open-geometry-properties", "속성 편집", 46)
                .flex().items_center().gap(px(5.))
                .child(crate::tool_icons::icon(crate::tool_icons::Icon::Edit, cx)).child("속성 편집");
            crate::tool_icons::hint(button, "속성 편집", "선택한 도형의 이름과 편집 가능한 치수를 확인합니다.", None)
                .track_focus(focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_geometry_properties(window,cx)))
        })
    }

    fn chart_panel(&self, cx: &mut Context<Self>) -> impl IntoElement
    {
        let entry = self.selected_dataset();
        let descriptor = entry.map_or_else(
            || "저장된 복소 자료 없음".to_owned(),
            |(entry, solved)| {
                if solved
                {
                    format!("{} · openEMS 실행 {} · 생성 개정 {}", entry.name, entry.id, entry.created_revision)
                }
                else
                {
                    format!("{} · 생성 개정 {}", entry.name, entry.created_revision)
                }
            },
        );
        let sample_text = self.series.as_ref().zip(self.sample).map(|(curve, index)| {
            let sample = &curve.samples[index];
            let value = sample.value.map_or_else(
                || sample.status.clone(),
                |[real, imag]| format!("{real:.12} {imag:+.12}j"),
            );
            format!("{:.9} GHz · {value}", sample.frequency_hz / 1e9)
        });
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(section_title("S11 · dB").text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD))
            .child(label("s11-dataset", descriptor))
            .when(self.datasets.len() + self.solved.len() > 1, |panel| panel.child(
                control("next-result", "다음 결과", 6).on_click(cx.listener(|this, _, _, cx| {
                    this.dataset_index = (this.dataset_index + 1) % (this.datasets.len() + this.solved.len());
                    this.load_curve();
                    cx.notify();
                })),
            ));
        if let Some(curve) = &self.series
        {
            let frame = self.chart_bounds.clone();
            let selected = self.sample;
            let shown = curve.clone();
            let change_sample = |forward| cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let (Some(curve), Some(index)) = (&this.series, this.sample)
                {
                    this.sample = Some(if forward { (index + 1).min(curve.samples.len() - 1) } else { index.saturating_sub(1) });
                    cx.notify();
                }
            });
            panel = panel.child(div().w_full().h(px(260.)).border_1().border_color(rgb(0xd0d8e3))
                .bg(rgb(0xffffff)).on_mouse_move(cx.listener(Self::point_at_sample))
                .child(canvas(move |bounds, _, _| {
                    frame.set(Some(chart_area(bounds)));
                }, move |bounds, _, window, _| {
                    paint_curve(window, chart_area(bounds), &shown, selected);
                }).size_full()))
                .child(label("s11-plane", format!("기준면 {}", curve.reference_plane.as_deref().unwrap_or("미정"))))
                .when_some(sample_text, |panel, text| panel.child(label("s11-sample", text)))
                .child(div().flex().gap_2()
                    .child(control("previous-sample", "이전 표본", 7).on_click(change_sample(false)))
                    .child(control("next-sample", "다음 표본", 8).on_click(change_sample(true))));
        }
        panel
            .when_some(self.result_error.clone(), |panel, error| {
                panel.child(div().id("result-error").accessibility_id("result-error")
                    .role(Role::Alert).aria_label(error.clone()).text_color(rgb(0x842b12)).child(error))
            })
            .when_some(self.solved_error.clone(), |panel, error| {
                panel.child(div().id("run-list-error").role(Role::Alert).aria_label(error.clone()).child(error))
            })
    }
}

impl Render for Workspace
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        self.observe_canvas_window(window, cx);
        if self.pane != Pane::Cad && let Some(orbit) = &mut self.orbit
        {
            orbit.reset_pointer();
        }
        self.prepare_board_focus(window, cx);
        use physical_navigation::Page;
        if let Some(panel) = self.grid_study.as_ref().and_then(|study| study.decision_panel(cx))
        {
            return panel;
        }
        if let Some(editor) = &self.stack_editor
        {
            return self.physical_page(Page::Stack, editor.render(window, cx), cx);
        }
        if let Some(editor) = &self.surface_editor
        {
            return self.physical_page(Page::Surface, editor.render(window, cx), cx);
        }
        if let Some(editor) = &self.scenario_editor
        {
            return self.physical_page(Page::Scenario, editor.render(window, cx), cx);
        }
        if let Some(editor) = &self.installation_editor
        {
            return self.physical_page(Page::Installation, editor.render(window, cx), cx);
        }
        if let Some(editor) = &self.part_editor
        {
            return self.physical_page(Page::Part, editor.render(window, cx), cx);
        }
        let viewport = window.viewport_size();
        let compact = self.update_design_layout(viewport.width, window, cx);
        self.results_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(17).tab_stop(true));
        self.design_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(16).tab_stop(true));
        self.output_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(21).tab_stop(true));
        self.cad_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(23).tab_stop(true));
        self.save_revision_focus.get_or_insert_with(|| cx.focus_handle().tab_index(19).tab_stop(true));
        if let Some(review) = &self.target_departure
        {
            return div().id("project-target-input-review").accessibility_id("project-target-input-review")
                .role(gpui::Role::Group).aria_label(review.accessible_title()).w_full().flex_1().min_h_0()
                .flex().items_center().justify_center().p_3().bg(rgb(0xe3e9f1)).child(review.render(self, cx));
        }
        if let Some(import) = &self.pcb_import
        {
            return div().id("project-pcb-import").w_full().flex().flex_col().flex_1().min_h_0().child(import.render(&self.project,cx));
        }
        if let Some(literature) = &self.literature
        {
            let compact = viewport.height < window.rem_size() * 48. || viewport.width < window.rem_size() * 55.;
            return div().id("project-literature").w_full().flex().flex_col().flex_1().min_h_0()
                .child(literature.surface(compact, cx));
        }
        if let Some(editor) = self.results.as_deref().and_then(|view| view.field_registration(viewport.width, cx))
        {
            return editor;
        }
        let secondary = self.previous.is_some() || self.pane == Pane::Design;
        let view = div().w_full().min_w_0().flex_1().min_h_0()
            .id("project-workspace").accessibility_id("project-workspace")
            .role(Role::Group).aria_label("작업 영역").overflow_y_scroll().track_scroll(&self.scroll)
            .flex().flex_col().gap_2().p_2()
            .when(self.pane == Pane::Design && viewport.height < px(800.), |view| view.gap_1().p_1())
            .when(matches!(self.pane, Pane::Design | Pane::Conditions | Pane::SolverReview | Pane::GridStudy | Pane::StudyProgress | Pane::Jobs),
                |view| view.text_size(px(14.)).line_height(px(21.)))
            .when(secondary, |view| view.child(div().flex().flex_wrap().items_center().gap_2()
                .when_some(self.previous.as_ref(), |row, previous| row.child(previous.button(cx)))
                .when(self.pane == Pane::Design, |row| row.child(
                    control("show-literature", "문헌 후보", 32)
                        .on_click(cx.listener(|workspace, _, window, cx|
                        {
                            if !workspace.request_target_departure(TargetDeparture::Literature, window, cx)
                            {
                                workspace.open_literature(window, cx);
                            }
                        })),
                ).child(
                    control("show-matching", "외부 정합망", 18)
                        .on_click(cx.listener(|workspace, _, window, cx|
                        {
                            if !workspace.request_target_departure(TargetDeparture::Matching, window, cx)
                            {
                                workspace.open_matching(window, cx);
                            }
                        })),
                ))
                .when(self.pane == Pane::Design, |row| row.child(
                    control("show-pcb-import", "PCB 및 CAM 원문 가져오기", 24)
                        .on_click(cx.listener(|workspace, _, window, cx| workspace.request_pcb_import(window, cx)))
                        .on_key_down(cx.listener(|workspace, event: &gpui::KeyDownEvent, window, cx|
                        {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space")
                            {
                                cx.stop_propagation();
                                workspace.request_pcb_import(window, cx);
                            }
                        })),
                ))));
        let preferences = crate::preferences::current(cx);
        let view = view.when(preferences.keyboard_hints, |view| {
            use crate::preferences::ShortcutCommand::{Region, Rename};
            let region = Region.shortcut(preferences.shortcuts);
            let hints = match self.pane
            {
                Pane::Design => format!("{region} 영역 이동 · Ctrl+S 저장 · {} 도체 이름 · Esc 입력 취소", Rename.shortcut(preferences.shortcuts)),
                Pane::Conditions | Pane::SolverReview | Pane::Results | Pane::Output => format!("{region} 영역 이동 · Ctrl+S 저장 · Tab 초점 이동"),
                _ => format!("{region} 영역 이동 · Tab 다음 · Shift+Tab 이전"),
            };
            view.child(label("workspace-keyboard-hints", hints))
        });
        if self.pane == Pane::TargetBand
        {
            let saved = self.project.saved_revision();
            if self.target_band.as_ref().is_none_or(|band| band.revision() != saved && !band.has_draft())
            {
                let target = self.target_band.as_ref().and_then(target_band::TargetBandView::selection_after_save);
                let section = self.target_band.as_ref().map_or(target_band::TargetSection::Band, |band| band.section);
                let next = target_band::TargetBandView::open(&self.project, target, section, cx);
                self.target_band = Some(next);
            }
            if let Some(results) = self.rule_results.as_ref().filter(|results| results.is_open())
            {
                return self.studio_shell(view.child(results.render(&self.project, cx)), cx);
            }
            if let Some(band) = &mut self.target_band
            {
                band.prepare_evidence(&self.project, window, cx);
            }
            let history = (self.project.head() == saved).then(|| self.project.history_status());
            let band = self.target_band.as_ref().expect("목표 보기가 초기화됐습니다.");
            return self.studio_shell(view.child(band.render(history.as_ref(), viewport.width, cx)), cx);
        }
        if let Some(study) = self.study_progress.as_mut().filter(|_| self.pane == Pane::StudyProgress)
        {
            let (body, inspector) = study.render(&self.project, self.grid_study.is_some(), window, cx);
            let view = view.on_key_down(cx.listener(Self::study_progress_key));
            let contents = self.review_layout(view.child(body), inspector, compact, viewport.width < px(890.), cx);
            return self.studio_shell(contents, cx);
        }
        if let Some(study) = self.grid_study.as_mut().filter(|_| self.pane == Pane::GridStudy)
        {
            let revision = (self.project.head() == self.project.saved_revision()).then(|| self.project.saved_revision());
            let stacked = viewport.width < px(890.);
            let (body, inspector) = study.render(revision, stacked, cx);
            let contents = self.review_layout(view.child(body), inspector, compact, stacked, cx);
            return self.studio_shell(contents, cx);
        }
        if let Some(conditions) = self.conditions.as_mut().filter(|_| matches!(self.pane, Pane::Conditions | Pane::SolverReview))
        {
            if conditions.revision() != Some(self.project.saved_revision())
            {
                conditions.refresh(&self.project);
            }
            let saved_is_current = self.project.head() == self.project.saved_revision();
            let view = view.on_key_down(cx.listener(|workspace, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.control && event.keystroke.key == "s"
                    && workspace.project.head() != workspace.project.saved_revision()
                {
                    cx.stop_propagation();
                    workspace.save_solver_conditions(window, cx);
                }
            }));
            let stacked = viewport.width < px(890.);
            let (contents, inspector, actions) = if self.pane == Pane::SolverReview
            {
                let (body, inspector) = conditions.render_solver_review(
                    &self.title, saved_is_current, self.solver_execution.as_ref(), stacked, window, cx,
                );
                (view.child(body), inspector, None)
            }
            else
            {
                let (body, inspector, actions) = conditions.render(saved_is_current, self.solver_execution.as_ref(), window, cx);
                (view.child(body), inspector, actions)
            };
            let contents = self.review_layout(contents, inspector, compact, stacked, cx);
            let contents = if let Some(actions) = actions
            {
                div().id("solver-conditions-editor").flex().flex_col().flex_1().min_h_0().w_full()
                    .child(contents).child(actions)
            }
            else
            {
                contents
            };
            return self.studio_shell(contents, cx);
        }
        if self.pane == Pane::Cad
        {
            let contents = view.on_key_down(cx.listener(Self::cad_focus_key))
                .when_some(self.orbit.as_mut(), |panel, orbit|
                {
                    panel.child(orbit.render(self.project.saved_revision(), self.project.head(), &self.drawing,
                        self.error.clone(), window, cx))
                })
                .when_some(self.mesh_error.clone(), |panel, error| {
                    panel.child(div().id("mesh-error").role(Role::Alert).aria_label(error.clone()).child(error))
                })
                .when(self.orbit.is_none() && self.mesh_error.is_none(), |panel| {
                    panel.child(label("cad-empty", "완료한 CAD 형상이 없습니다.".to_owned()))
                });
            return self.studio_shell(contents, cx);
        }
        if let Some(problems) = self.problems.as_ref().filter(|_| self.pane == Pane::Problems)
        {
            let (body, inspector) = problems.render(&self.project, &self.drawing, &self.visibility, cx);
            let contents = view.when_some(self.error.clone(), |panel, error|
            {
                panel.child(div().id("project-error").accessibility_id("project-error").role(Role::Alert)
                    .aria_label(error.clone()).p_2().bg(rgb(0xfff2eb)).text_color(rgb(0x842b12)).child(error))
            }).child(body);
            let contents = self.review_layout(contents, inspector, compact, viewport.width < px(890.), cx);
            return self.studio_shell(contents, cx);
        }
        if let Some(jobs) = self.jobs.as_ref().filter(|_| self.pane == Pane::Jobs)
        {
            let stacked = viewport.width < px(890.);
            let (body, inspector) = jobs.render(&self.project, stacked, cx);
            let contents = view.when_some(self.error.clone(), |panel, error|
            {
                panel.child(div().id("project-error").role(Role::Alert).aria_label(error.clone()).child(error))
            }).child(body);
            if let Some(inspector) = inspector
            {
                let layout = self.review_layout(contents, inspector, compact, stacked, cx);
                return self.studio_shell(layout, cx);
            }
            return self.studio_shell(contents, cx);
        }
        if let Some(output) = self.output.as_mut().filter(|_| self.pane == Pane::Output)
        {
            output.prepare_review_visit(window, cx);
            let contents = output.render_workspace(&self.project, view, viewport.width, cx)
                .when_some(self.error.clone(), |panel, error|
            {
                panel.child(div().id("project-error").role(Role::Alert).aria_label(error.clone()).child(error))
            });
            return self.studio_shell(contents, cx);
        }
        if let Some(results) = self.results.as_mut().filter(|_| self.pane == Pane::Results)
        {
            results.prepare_import(&self.project, window);
            results.prepare_comparison_history(window, cx);
            let contents = view.on_key_down(cx.listener(|workspace, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.control && event.keystroke.key == "s"
                    && workspace.project.head() != workspace.project.saved_revision()
                {
                    cx.stop_propagation();
                    workspace.save_pending_revision(window, cx);
                }
            }));
            let contents = results.render_workspace(&self.project, contents, viewport.width, cx).when_some(self.error.clone(), |panel, error|
            {
                panel.child(div().id("project-error").role(Role::Alert).aria_label(error.clone()).child(error))
            });
            return self.studio_shell(contents, cx);
        }
        if let Some(properties) = self.geometry_properties.as_ref().filter(|editor| editor.showing_source())
        {
            return self.studio_shell(view.child(properties.render(cx)), cx);
        }
        self.geometry_property_focus.get_or_insert_with(|| cx.focus_handle().tab_index(46).tab_stop(true));
        self.entity_focus.get_or_insert_with(|| design_panels::EntityRows::new(window, cx));
        self.physical_focus.get_or_insert_with(|| [47, 48, 49, 50, 51]
            .map(|index| cx.focus_handle().tab_index(index).tab_stop(true)));
        self.drawing_tool_focus.get_or_insert_with(|| board_tools::Toolbar::new(window, cx));
        self.board_save_focus.get_or_insert_with(|| focus_reveal::FocusTarget::new(5, window, cx));
        self.name_list_focus.get_or_insert_with(|| cx.focus_handle().tab_index(43).tab_stop(true));
        self.port_view_focus.get_or_insert_with(|| focus_reveal::FocusTarget::new(42, window, cx));
        self.board_name_focus.get_or_insert_with(|| cx.focus_handle().tab_index(44).tab_stop(true));
        self.conductor_name_focus.get_or_insert_with(|| FocusTarget::new(45, window, cx));
        let detail = if let Some(name) = self.object_name.as_ref()
        {
            name.render(self.error.as_deref(), cx).into_any_element()
        }
        else if let Some(draft) = self.geometry_draft.as_ref()
        {
            draft.render(&self.drawing, &self.visibility, cx)
                .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape"
                    {
                        view.cancel_geometry_draft(window, cx);
                        cx.stop_propagation();
                    }
                })).into_any_element()
        }
        else if let Some(properties) = self.geometry_properties.as_ref()
        {
            properties.render(cx).into_any_element()
        }
        else if let Some(ports) = &mut self.port_view
        {
            ports.prepare_reference(&self.project, self.results.as_deref(), window, cx);
            ports.render(&self.project, self.results.as_deref(), self.selected, self.pending_port.as_ref(), cx).into_any_element()
        }
        else if let Some(list) = &self.name_list
        {
            list.render(self.project.head() == self.project.saved_revision(), cx).into_any_element()
        }
        else if compact || self.board_focus.active
        {
            div().into_any_element()
        }
        else
        {
            self.chart_panel(cx).into_any_element()
        };
        let view = view.on_key_down(cx.listener(Self::board_view_key));
        let contents = view.on_key_down(cx.listener(|workspace, event: &gpui::KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.control && event.keystroke.key == "s"
                && workspace.object_name.is_none() && workspace.project.head() != workspace.project.saved_revision()
            {
                workspace.error = workspace.finish_edit().err().map(|error| error.to_string());
                if workspace.error.is_none()
                {
                    workspace.focus_saved_design(window, cx);
                }
                cx.stop_propagation();
                cx.notify();
            }
        })).child(if self.pending_port.is_none() && self.port_view.as_ref().is_some_and(port_view::PortView::reference_page)
            {
                detail
            }
            else if self.board_focus.active
            {
                self.board_panel(px(210.), window, cx).into_any_element()
            }
            else if compact
            {
                self.compact_board(viewport,detail,window,cx).into_any_element()
            }
            else
            {
                self.wide_board(viewport, detail, window, cx).into_any_element()
            })
            .when_some(self.error.clone().filter(|_| self.object_name.is_none()), |panel, error| {
                panel.child(div().id("project-error").accessibility_id("project-error")
                    .role(Role::Alert).aria_label(error.clone()).p_2().bg(rgb(0xfff2eb)).text_color(rgb(0x842b12)).child(error))
            });
        self.studio_shell(contents, cx)
            .when_some(self.name_menu.as_ref(), |panel, menu| panel.child(menu.render(cx)))
    }
}

impl Workspace
{
    /// @brief 마우스와 키보드에서 같은 설계 입력 확인을 거쳐 원문 가져오기를 연다.
    fn request_pcb_import(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::PcbImport, window, cx)
        {
            self.open_pcb_import(window, cx);
        }
    }

    /// @brief 설계 입력 확인이 끝나면 기존 결과 보기의 외부 정합망으로 초점을 옮긴다.
    fn open_matching(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let results = self.results.get_or_insert_with(|| ResultView::open(&self.project, &self.scroll, window, cx));
        let focus = results.open_matching(&self.project, cx);
        self.pane = Pane::Results;
        self.scroll.set_offset(Default::default());
        focus.focus(window, cx);
        cx.notify();
    }

    fn show_result_list(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.results
        {
            results.refresh_active_sweep(&self.project);
            results.refresh_unselected_sources(&self.project);
        }
        else
        {
            self.results = Some(ResultView::open(&self.project, &self.scroll, window, cx));
        }
        self.cancel_board_drag(cx);
        self.pane = Pane::Results;
        self.scroll.set_offset(Default::default());
    }

    /// @brief 급전 출처에서 결과 원본과 복소 회로망 표본을 선택하도록 이동한다.
    fn open_port_reference_results(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.show_result_list(window, cx);
        if let Some(results) = &mut self.results
        {
            results.open_port_network(&self.project);
        }
        if let Some(focus) = &self.results_tab_focus
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 다른 작업으로 전환하거나 입력 확인 창이 뜨면 이전 결과 단추가 작업을 바꾸지 못하게 한다.
    pub(crate) fn visible_results(&self) -> Option<(&ResultView, &Project)>
    {
        if self.pane != Pane::Results || self.has_input_review()
        {
            return None;
        }
        self.results.as_deref().map(|view| (view, &self.project))
    }

    /// @brief 결과 보기 동작을 본창이 보유한 동일 프로젝트의 읽기 경로에 전달한다.
    pub(crate) fn update_results<T>(&mut self, update: impl FnOnce(&mut ResultView, &Project) -> T) -> Option<T>
    {
        self.results.as_mut().map(|results| update(results, &self.project))
    }

    /// @brief 보존 중인 초안에서 뒤늦게 도착한 경로로 파일을 만들거나 저장 안내를 띄우지 않는다.
    pub(crate) fn update_export<T>(&mut self, update: impl FnOnce(&mut ResultView, &Project) -> T) -> Option<T>
    {
        if self.pane != Pane::Results
        {
            if let Some(results) = &mut self.results
            {
                results.end_export();
            }
            return None;
        }
        self.update_results(update)
    }

    /// @brief 명시한 결과 가져오기 등록을 본창에 연결된 단일 기록자로 실행한다.
    pub(crate) fn edit_results<T>(&mut self, update: impl FnOnce(&mut ResultView, &mut Project) -> T) -> Option<T>
    {
        self.results.as_mut().map(|results| update(results, &mut self.project))
    }

    /// @brief 확인 창이나 다른 작업 아래에 숨은 출력 보기의 게시 단추는 실행하지 않는다.
    pub(crate) fn visible_output(&self) -> Option<&OutputView>
    {
        if self.pane != Pane::Output || self.has_input_review()
        {
            return None;
        }
        self.output.as_ref()
    }

    /// @brief 출력 보기가 자체 기록자 없이 현재 본창의 프로젝트를 사용하게 한다.
    pub(crate) fn edit_output<T>(&mut self, update: impl FnOnce(&mut OutputView, &mut Project) -> T) -> Option<T>
    {
        self.output.as_mut().map(|output| update(output,&mut self.project))
    }

    /// @brief 시작 화면에서 진입한 뒤 현재 작업 화면 탭에 초점을 둔다.
    pub(crate) fn focus_opened(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let focus = match self.pane
        {
            Pane::Output => self.output_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(21).tab_stop(true)),
            Pane::Cad => self.cad_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(23).tab_stop(true)),
            Pane::Results => self.results_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(17).tab_stop(true)),
            _ => self.design_tab_focus.get_or_insert_with(|| cx.focus_handle().tab_index(16).tab_stop(true)),
        };
        focus.focus(window, cx);
    }

    /// @brief 3D 면을 열 때 필요한 첫 메시만 완료 작업에서 확인하고 기존 보기 상태를 유지한다.
    fn open_cad_view(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        if self.orbit.is_none()
        {
            match self.project.desktop_latest_geometry_mesh().and_then(|mesh|
                mesh.map(|mesh| OrbitView::new(mesh, &self.project)).transpose())
            {
                Ok(orbit) =>
                {
                    self.orbit = orbit;
                    self.mesh_error = None;
                }
                Err(error) => self.mesh_error = Some(error.to_string()),
            }
        }
        self.pane = Pane::Cad;
        self.error = None;
        self.scroll.set_offset(Default::default());
        self.focus_opened(window, cx);
        cx.notify();
    }

    /// @brief 작업을 접수하지 않고 최근 완료한 봉인 메시를 읽어 표시 중인 실행과 대조한다.
    pub(crate) fn refresh_cad_mesh(&mut self, _: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane == Pane::Cad && let Some(view) = &mut self.orbit
        {
            view.recheck(self.project.desktop_latest_geometry_mesh());
            cx.notify();
        }
    }

    /// @brief 봉인할 당시와 같은 원본 도체가 남아 있을 때 2D 설계에서 해당 객체를 선택한다.
    pub(crate) fn locate_cad_source(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(orbit) = &self.orbit else
        {
            return;
        };
        let read = (|| {
            if self.design_is_editing() || self.project.head() != self.project.saved_revision()
            {
                return Err(tracewave_core::Error::Conflict(
                    "2D 설계에서 진행 중인 편집을 마치고 저장하거나 복구한 뒤 원본을 찾으십시오."));
            }
            orbit.verify_source(&self.project, id)?;
            let original = self.project.read_revision(orbit.revision())?;
            let current = self.project.read_revision(self.project.head())?;
            let name = id.to_string();
            let original = geometry_in(&original, &name).ok_or(tracewave_core::Error::Integrity("CAD에 연결한 도체 원본을 찾을 수 없습니다."))?;
            if geometry_in(&current, &name) != Some(original)
            {
                return Err(tracewave_core::Error::Conflict("현재 설계에서 CAD의 원본 도체가 바뀌었습니다."));
            }
            if !self.drawing.shows_entity(id, &self.visibility)
            {
                return Err(tracewave_core::Error::Conflict("2D 설계에서 해당 도체의 레이어를 표시하십시오."));
            }
            Ok(())
        })();
        if let Some(view) = &mut self.orbit
        {
            view.set_source_error(read.as_ref().err().map(ToString::to_string));
        }
        if read.is_ok()
        {
            self.locate_board_entity(id, window, cx);
        }
        else
        {
            cx.notify();
        }
    }

    /// @brief 종료 전에 접수한 출력이 있으면 같은 프로젝트로 연결하고 작업 상태를 복구한다.
    pub(crate) fn resume_output(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        match self.project.desktop_output()
        {
            Ok(Some(_)) =>
            {
                self.output = Some(OutputView::open(&self.project, &self.scroll, window, cx));
                if self.pane != Pane::Cad
                {
                    self.pane = Pane::Output;
                }
                OutputView::watch(self,cx);
            }
            Ok(None) => (),
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

fn geometry_in<'a>(document: &'a Value, id: &str) -> Option<&'a Value>
{
    document["geometry"].as_array()?.iter().find(|item| item["id"].as_str() == Some(id))
}

/// @brief 레이어의 화면 표시를 체크 상자와 접근성의 토글 상태로 제공한다.
pub(crate) fn layer_control(id: SharedString, title: &str, visible: bool, tab_index: isize) -> gpui::Stateful<gpui::Div>
{
    let toggled = if visible { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False };
    let check = div().flex().items_center().justify_center().size(px(16.)).flex_none().rounded(px(3.))
        .border_1().border_color(rgb(0x125ca5)).text_xs().text_color(rgb(0xffffff))
        .when(visible, |check| check.bg(rgb(0x125ca5)).child("✓"));
    div().id(id.clone()).accessibility_id(id).role(Role::CheckBox).aria_label(format!("{title} 표시")).aria_toggled(toggled)
        .tab_index(tab_index).flex().items_center().gap_2().px_2().py_1().rounded(px(4.)).border_1().border_color(rgb(0x8298aa))
        .focus(|style| style.border_color(rgb(0x125ca5))).hover(|style| style.bg(rgb(0xdceaf8)))
        .bg(rgb(0xf8fafc)).cursor_pointer().child(check).child(title.to_owned())
}

pub(crate) fn control(id: &'static str, title: &'static str, tab_index: isize) -> gpui::Stateful<gpui::Div>
{
    named_control(id, title, tab_index)
}

/// @brief 새 프로젝트와 복구 대화상자에서 버튼의 경계를 진하게 표시하고 초점을 밑줄로도 구분한다.
pub(crate) fn dialog_control(id: &'static str, title: &'static str, tab_index: isize) -> gpui::Stateful<gpui::Div>
{
    control(id, title, tab_index).border_color(rgb(0x647b92))
        .focus(|style| style.border_color(rgb(0x0b2545)).underline())
}

/// @brief 현재 위치를 이름과 배경으로 알리고 Windows의 버튼 실행 동작을 유지한다.
/// @details 선택 가능 속성을 버튼에 붙이면 AccessKit이 실행 동작을 노출하지 않는다.
fn navigation_control(id: impl Into<gpui::SharedString>, title: &str, order: isize, current: bool)
    -> gpui::Stateful<gpui::Div>
{
    named_control(id, title.to_owned(), order).when(current, |button|
    {
        button.aria_label(format!("{title} · 선택됨")).bg(rgb(0xdceaf8))
    })
}

/// @brief 자료에 따라 이름과 식별자가 달라지는 버튼을 같은 형식으로 만든다.
pub(crate) fn named_control(
    id: impl Into<gpui::SharedString>, title: impl Into<gpui::SharedString>, tab_index: isize,
) -> gpui::Stateful<gpui::Div>
{
    let title = title.into();
    named_control_frame(id, title.clone(), tab_index).child(title)
}

/// @brief 사용자 지정 내용에도 공통 버튼의 접근성 이름과 키보드 동작을 적용한다.
pub(crate) fn named_control_frame(
    id: impl Into<gpui::SharedString>, title: impl Into<gpui::SharedString>, tab_index: isize,
) -> gpui::Stateful<gpui::Div>
{
    control_frame_base(id, title, tab_index)
        .border_1().border_color(rgb(0x8298aa))
        .focus(|style| style.border_color(rgb(0x125ca5)))
        .hover(|style| style.bg(rgb(0xdceaf8))).bg(rgb(0xf8fafc))
}

/// @brief 상호작용 색상을 적용하기 전에 버튼의 크기와 접근성 의미를 만든다.
pub(crate) fn control_frame_base(
    id: impl Into<gpui::SharedString>, title: impl Into<gpui::SharedString>, tab_index: isize,
) -> gpui::Stateful<gpui::Div>
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Button).aria_label(title)
        .tab_index(tab_index).px_2().py_1().rounded(px(4.)).cursor_pointer()
}

/// @brief 입력 초점이 바뀌면 연결한 영역을 스크롤 뷰에 표시한다.
pub(crate) fn scroll_focus(
    handle: &FocusHandle, anchor: &gpui::ScrollAnchor, window: &mut Window, cx: &mut Context<Workspace>,
) -> gpui::Subscription
{
    scroll_focus_if(handle, anchor, |_| true, window, cx)
}

/// @brief 지정한 입력 방식에서만 초점 위치를 스크롤 뷰에 표시한다.
pub(crate) fn scroll_focus_if(
    handle: &FocusHandle, anchor: &gpui::ScrollAnchor, reveal: fn(&Window) -> bool, window: &mut Window, cx: &mut Context<Workspace>,
) -> gpui::Subscription
{
    let anchor = anchor.clone();
    cx.on_focus(handle, window, move |_, window, cx| {
        if reveal(window)
        {
            anchor.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
            cx.notify();
        }
    })
}

pub(crate) fn label(id: impl Into<gpui::SharedString>, text: String) -> gpui::Stateful<gpui::Div>
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Label).aria_value(text.clone())
        .text_sm().text_color(rgb(0x425970)).child(text)
}

pub(crate) fn section_title(name: impl Into<SharedString>) -> gpui::Stateful<gpui::Div>
{
    let name = name.into();
    div().id(name.clone()).role(Role::Heading).aria_level(2).aria_label(name.clone()).text_lg().child(name)
}

fn describe_board(project: &Project, revision: Uuid, board: &BoardDrawing) -> Drawing
{
    match project.design_scene(revision)
    {
        Ok(scene) => Drawing::from_scene(&scene),
        Err(error) => Drawing::from_board(board,error.to_string()),
    }
}

fn chart_area(bounds: Bounds<Pixels>) -> Bounds<Pixels>
{
    Bounds::new(bounds.origin + point(px(16.), px(16.)), size(
        (bounds.size.width - px(32.)).max(px(1.)), (bounds.size.height - px(32.)).max(px(1.)),
    ))
}

fn paint_curve(window: &mut Window, bounds: Bounds<Pixels>, curve: &Reflection, selected: Option<usize>)
{
    let first = &curve.samples[0];
    let last = &curve.samples[curve.samples.len() - 1];
    let range = (last.frequency_hz - first.frequency_hz).max(1.0);
    let at_x = |f| bounds.left() + bounds.size.width * ((f - first.frequency_hz) / range) as f32;
    let (lowest, highest) = curve.samples.iter().filter_map(|sample| sample.magnitude_db())
        .fold((0.0_f64, 0.0_f64), |(min, max), db| (min.min(db), max.max(db)));
    let span = (highest - lowest).max(1.0);
    let mut previous = None;
    for sample in &curve.samples
    {
        let current = sample.magnitude_db().map(|db| {
            point(at_x(sample.frequency_hz), bounds.top() + bounds.size.height * ((highest - db) / span) as f32)
        });
        if let Some(location) = current
        {
            window.paint_quad(fill(Bounds::new(location - point(px(2.), px(2.)), size(px(4.), px(4.))),
                rgb(0x0866d8)));
        }
        if let (Some(a), Some(b)) = (previous, current)
        {
            stroke(window, [a, b].into_iter(), px(1.5), rgb(0x0866d8).into());
        }
        previous = current;
    }
    if let Some(index) = selected
    {
        let x = at_x(curve.samples[index].frequency_hz);
        stroke(window, [point(x, bounds.top()), point(x, bounds.bottom())].into_iter(),
            px(1.), rgb(0xb46417).into());
    }
}

/// @brief 코어가 반환한 검사 위치를 기판 도면에 표시한다.
fn paint_checked_location(window: &mut Window, center: Point<Pixels>)
{
    let radius = px(7.);
    let horizontal = [point(center.x - radius, center.y), point(center.x + radius, center.y)];
    let vertical = [point(center.x, center.y - radius), point(center.x, center.y + radius)];
    for (width, color) in [(5., 0xffffff), (2.5, 0xa84900)]
    {
        for line in [horizontal, vertical]
        {
            stroke(window, line.into_iter(), px(width), rgb(color).into());
        }
    }
}

/// @brief 같은 창의 도면과 결과 그래프에 연속 선을 그린다.
pub(crate) fn stroke(window: &mut Window, mut points: impl Iterator<Item = Point<Pixels>>, width: Pixels, color: Hsla)
{
    if let Some(start) = points.next()
    {
        let mut path = PathBuilder::stroke(width);
        path.move_to(start);
        for vertex in points
        {
            path.line_to(vertex);
        }
        if let Ok(path) = path.build()
        {
            window.paint_path(path, color);
        }
    }
}
