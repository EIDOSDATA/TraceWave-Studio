//! @brief 프로젝트 단일 기록자와 불변 개정 파일을 관리한다.

use crate::archive::{ARCHIVE_EXPORT_PROFILE, ArchiveBuildRequest, Publication};
use crate::cadrun::CadTask;
use crate::canonical::{canonical_bytes, canonical_hash, sha256};
use crate::history::{Direction, Edit, EditTarget, HISTORY_LIMIT, History, HistoryRequest, HistoryStatus};
use crate::jobs::{CadPurpose, Job, JobRequest, MAX_JOBS, MAX_QUEUE, Operation};
use crate::solver::SolverTask;
use crate::translate::{MoveReceipt, MoveRequest, translate};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tempfile::NamedTempFile;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

mod cad_jobs;
mod cancellation;
pub(crate) mod canvas_edit;
mod canvas_scene;
mod canvas_public;
mod constraints;
mod contact_graph;
pub(crate) use constraints::{sketch,smart};
mod editor_read;
mod metadata_edit;
mod parameter_edit;
mod footprint_metadata;
mod design_edit;
pub(crate) use design_edit::{DesignKind, apply_design_archive, archived_geometry_ids, board_history_ids};
pub(crate) use design_edit::copper::{archived_ids as copper_history_ids, archive_source as copper_archive_source};
pub(crate) use metadata_edit::{MetadataKind, metadata_archive_commands};
pub(crate) use parameter_edit::{ParameterKind, apply_parameter_archive, is_parameter_archive, parameter_history_ids};
pub use design_sweep::check_expression_baseline;
pub use editor_read::DesktopNameCheck;
pub(crate) use editor_read::PROFILE as EDITOR_PROFILE;
pub(crate) use canvas_public::{CANVAS_PROFILE, CANVAS_PAGE_PROFILE, EDIT_VIEW_BYTES, EDIT_VIEW_TRANSPORT, PAGE_ROWS};
mod design_validation;
mod design_rule_view;
mod desktop_physical;
pub use desktop_physical::DesktopStepReview;
mod desktop_recent;
mod desktop_recovery;
mod desktop_rf;
mod display_unit;
pub use desktop_recent::{DesktopRecentProject, DesktopRecentStatus};
pub use desktop_recovery::{DesktopEditAuthority, DesktopRecoveredEdit, DesktopRecoveryCandidate, DesktopRecoveryJob, DesktopRecoveryPreview, DesktopRecoveryWork, DesktopRequestSource};
pub use desktop_rf::{DesktopReferenceSource, DesktopRfSource};
pub use display_unit::LengthDisplayUnit;
pub use design_rule_view::DesktopRuleInput;
pub(crate) use design_rule_view::{APPLY as DESIGN_RULES_APPLY, CHECK as DESIGN_RULES_CHECK, GET as DESIGN_RULES_GET,
    PROFILE as DESIGN_RULES_PROFILE};
mod drawing;
mod step_mesh;
pub(crate) use design_validation::{DesignPurpose, PROFILE as DESIGN_VALIDATION_PROFILE};
mod export_registry;
mod handoff_evidence;
pub(crate) mod project_evidence;
mod output_work;
mod output_copy;
mod job_monitor;
pub(crate) mod pcb_features;
pub(crate) mod precision;
pub(crate) mod route;
pub(crate) mod target_editor;
mod pcb_import;
pub use pcb_import::SelectedPcbSources;
pub(crate) use pcb_import::{PCB_IMPORT_CHUNK_BYTES, PCB_IMPORT_PROFILE, PCB_IMPORT_WORKSPACE_LIMIT, PcbTransfer,
    archive_pcb_import_commands, pcb_import_capabilities};
mod desktop_solver;
mod solver_jobs;
mod solver_view;
pub(crate) mod checkpoint_sources;
pub(crate) mod solver_preview;
#[cfg(test)]
mod recorded_fixture;
#[cfg(test)]
mod solver_review_fixture;
pub use desktop_solver::{DesktopSolverPlan, DesktopSolverPreparation};
pub use solver_preview::PreparedSolverPreview;
pub(crate) use canvas_scene::labels as native_geometry_labels;
pub(crate) use design_validation::native_segment_gap;
mod solver_condition_comparison;
mod solver_condition_settings;
pub(crate) mod solver_conditions;
pub use solver_conditions::{DesktopGradedAir, DesktopGridSettings, DesktopPecPlane};
pub(crate) mod solver_evidence;
mod solver_evidence_history;
mod solver_evidence_sources;
mod result_pages;
mod installation_inputs;
mod installation_observations;
mod installation_comparison;
pub use installation_comparison::InstallationComparison;
mod result_conditions;
mod result_metrics;
mod result_radiation;
pub use result_radiation::{RadiationObservable, RadiationPattern, RadiationSample, RadiationSurfacePoint};
mod result_catalog;
pub(crate) mod large_results;
pub(crate) mod project_activity;
pub(crate) mod field_refinement;
mod network_page;
mod network_math;
mod network_import;
mod measurement_history;
mod measurement_form;
mod measurement_record;
mod measurement_review;
pub(crate) use measurement_review::{measurement_archive_commands, validate_measurement_draft};
mod measurement_context;
mod measurement_quantity;
mod measurement_attachment;
mod measurement_compare;
pub(crate) use measurement_attachment::MAX_MEASUREMENT_ATTACHMENT_BYTES;
pub use measurement_attachment::SelectedMeasurementAttachment;
pub(crate) use measurement_history::MEASUREMENT_PROFILE;
mod study;
pub use study::{DesktopStudyAction, DesktopStudyInput, DesktopStudyPlan};
mod rf_validation;
pub(crate) mod template;
mod design_sweep;
mod selection_recovery;
pub use network_page::{ComparisonPoint, ComplexComparison};
pub use network_import::{NetworkFileFormat, SelectedCsvColumns, SelectedNetworkFile, SelectedNetworkReview, SelectedTouchstone};
pub use output_work::DesktopOutputRequest;
pub use result_pages::{ComparisonQuery, FieldQuery, PinnedResultQuery, PreparedResultExport, TargetAssessmentQuery};
pub(crate) use network_import::{IMPORT_PROFILE as NETWORK_IMPORT_PROFILE, MAX_IMPORT_BYTES as MAX_NETWORK_IMPORT_BYTES, NETWORK_LIBRARY};
pub(crate) use study::{StudyControl, StudyCreate};
pub(crate) use rf_validation::{MUTATIONS as RF_VALIDATION_MUTATIONS, READS as RF_VALIDATION_READS,
    RF_VALIDATION_PROFILE, RfValidationRequest};
pub(crate) use design_sweep::{DESIGN_SWEEP_PROFILE, MAX_PROCESS_CSV_BYTES};
pub(crate) use drawing::{DRAWING_BUILD_FORMATS, DRAWING_PROFILE};
pub(crate) use drawing::pcb_board::{BOARD_FORMAT, BOARD_PROFILE, FOOTPRINT_FORMAT, FOOTPRINT_PROFILE, KiCadFormat};
pub(crate) use drawing::pcb_board::cam::{CAM_FORMAT, CAM_PROFILE};
pub(crate) use drawing::annotations::{ANNOTATION_COMMAND, ANNOTATION_EXTENSION, archive_commands as drawing_annotation_archive_commands};
pub(crate) use handoff_evidence::{EVIDENCE_METHOD, EVIDENCE_PROFILE, HANDOFF_PROFILE, PACKAGE_BUILD, PACKAGE_LIST, PACKAGE_PREVIEW,
    PACKAGE_READ, PACKAGE_RECEIPT};
pub use handoff_evidence::{DesktopPackageKind, PreparedPackageCopy};
pub use job_monitor::{DesktopSolverAttempt, PreparedJobDiagnostics};
pub(crate) use design_sweep::{selection_archive_commands, validate_selection};

const MAX_DOCUMENT_BYTES: u64 = 24 * 1024 * 1024;
const STATE_FILE: &str = "state.json";
const WRITE_LOCK_FILE: &str = ".write.lock";
const STATE_VERSION: &str = "tracewave.native-project/0.1";
pub(crate) const RETENTION_SECONDS: i64 = 7 * 24 * 60 * 60;
pub(crate) const MAX_RECEIPTS: usize = 2048;

/// @brief 저장한 원본의 식별자, 파일 해시와 바이트 수다.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Revision
{
    pub id: Uuid,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct ReceiptRecord
{
    request_hash: String,
    pub command_id: Uuid,
    pub receipt: MoveReceipt,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_action: Option<HistoryAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_command: Option<NativeCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public: Option<PublicRecord>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NativeCommand
{
    PcbSelection,
    PcbImport {upload_id: Uuid,review_hash: String,mapping: Value,acknowledged_losses: Value,reason: String},
    PcbFeatures {
        forward: Value,
        inverse: Value,
        editor: Value,
        selection: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
    },
    Precision {
        forward: Value,
        inverse: Value,
        editor: Value,
        selection_ids: Value,
        origin_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
    },
    TargetEditor {
        forward: Value,
        inverse: Value,
        metadata: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
    },
    PhysicalSetup { reason: String },
    NetworkImport { record_id: Uuid, engine: Value },
    NetworkAssessment { record_id: Uuid, engine: Value },
    Measurement { metadata: Value, dataset_id: Value },
    SweepSelection { copies: Value },
    DrawingAnnotations,
    Design {
        forward: Value,
        inverse: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        design_rules_editor: Option<Value>,
    },
    Parameter {
        forward: Value,
        inverse: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
    },
    Metadata {
        kind: MetadataKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
    },
    Template {
        instance: Uuid,
        preview_hash: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_migration: Option<Value>,
    },
}

/// @brief 취소·다시 실행이 참조한 명령을 보존한다.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct HistoryAction
{
    pub direction: Direction,
    pub target_revision: Uuid,
    pub target_command: Option<Uuid>,
}

#[derive(Clone, Deserialize, Serialize)]
struct PublicRecord
{
    expires_at: i64,
    history: HistoryStatus,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct ResponseReceipt
{
    pub digest: String,
    pub expires_at: i64,
    pub response: Value,
}

/// @brief 새 편집 사본과 동시에 게시하는 원래 프로젝트의 접수 영수증이다.
#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct SelectionReceipt
{
    pub source_project: Uuid,
    #[serde(flatten)]
    pub delivery: ResponseReceipt,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(crate) struct RequestEpoch
{
    pub id: Uuid,
    pub expires_at: i64,
}

struct PendingEdit
{
    request_key: Uuid,
    request_hash: String,
    command_id: Uuid,
    revision_id: Uuid,
    changed_ids: Vec<Uuid>,
    invalidation_set: Option<Vec<String>>,
    history_action: Option<HistoryAction>,
    native_command: Option<NativeCommand>,
    public_expires_at: Option<i64>,
}

pub(crate) enum PublicEdit
{
    Move { geometry_id: Uuid, dx_mm: f64, dy_mm: f64 },
    Route {values: Value},
    Canvas {operation:String,values:Value},
    History(Direction),
    PcbSelection { input: Value, preview_hash: String, catalog: crate::Catalog },
    PhysicalSetup { input: Value, cad: crate::physical_setup::StepAdmission },
    InstallationConditions { input: Value },
    NetworkEdit { input: Value },
    Measurement { input: Value },
    DrawingAnnotations { recipe: Value },
    Metadata { kind: MetadataKind, payload: Value },
    Editor { selection: Value, values: Value },
    DesignRulesEditor { input: Value },
    SolverConditions { input: Value },
    Parameter { kind: ParameterKind, payload: Value },
    Design { kind: DesignKind, payload: Value },
    TemplateApply { input: Value },
}

pub(crate) struct PublicRequest
{
    pub epoch: Uuid,
    pub key: String,
    pub digest: String,
    pub command: Uuid,
    pub expected: Uuid,
    pub edit: PublicEdit,
}

#[derive(Clone, Deserialize, Serialize)]
struct State
{
    version: String,
    project_id: Uuid,
    head: Uuid,
    saved: Uuid,
    revisions: BTreeMap<Uuid, Revision>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    quarantined_revisions: BTreeSet<Uuid>,
    #[serde(default)]
    receipts: BTreeMap<Uuid, ReceiptRecord>,
    #[serde(default)]
    history: Option<History>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    epoch: Option<RequestEpoch>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    jobs: BTreeMap<Uuid, Job>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    cancellations: BTreeMap<Uuid, ResponseReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    publications: BTreeMap<Uuid, Publication>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    archive_receipts: BTreeMap<Uuid, ResponseReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    studies: BTreeMap<Uuid, study::Study>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    design_sweeps: BTreeMap<Uuid, design_sweep::SavedDesignSweep>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    study_receipts: BTreeMap<Uuid, ResponseReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rf_validations: BTreeMap<Uuid, rf_validation::Campaign>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rf_validation_receipts: BTreeMap<Uuid, ResponseReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    measurement_attachments: BTreeMap<Uuid, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    measurement_receipts: BTreeMap<Uuid, ResponseReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pcb_imports: BTreeMap<Uuid, pcb_import::Upload>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pcb_import_receipts: BTreeMap<Uuid, ResponseReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    selection_receipts: BTreeMap<Uuid, SelectionReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    latest_cad_job: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    latest_geometry_job: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    latest_solver_job: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desktop_output: Option<output_work::DesktopOutput>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    large_results: BTreeMap<Uuid, large_results::Record>,
}

/// @brief 폴더의 잠금을 보유하는 동안 프로젝트를 편집할 수 있다.
pub struct Project
{
    pub(crate) root: PathBuf,
    state: State,
    original_path: Option<String>,
    archived_commands: BTreeSet<Uuid>,
    active_cad: Option<(Uuid, CadTask)>,
    active_solver: Option<(Uuid, SolverTask)>,
    active_large: Option<(Uuid, large_results::LargeTask)>,
    _lock: File,
}

/// @brief 기록자 잠금을 열기 전에 작업 영역에서 소유 프로젝트와 접수 위치를 찾는다.
pub(crate) struct ProjectLocation
{
    pub project_id: Uuid,
    pub jobs: BTreeSet<Uuid>,
    pub requests: BTreeSet<Uuid>,
    pub selection_receipts: BTreeMap<Uuid, SelectionReceipt>,
    pub pcb_import_count: usize,
    pub exchange_pending: bool,
    pub pcb_reading: bool,
}

#[derive(Deserialize)]
struct IndexedJob
{
    id: Uuid,
    #[serde(default)]
    operation: IndexedOperation,
    #[serde(default)]
    events: Vec<IndexedEvent>,
}

#[derive(Default, Deserialize)]
struct IndexedOperation
{
    operation: String,
    #[serde(default)]
    purpose: CadPurpose,
}

#[derive(Deserialize)]
struct IndexedEvent
{
    state: String,
}

impl IndexedJob
{
    /// @brief 다른 소유 프로젝트가 점유한 작업 슬롯을 저장된 작업 종류와 마지막 상태에서 구한다.
    fn active_exchange(&self) -> Option<&str>
    {
        let state = self.events.last()?.state.as_str();
        if !matches!(state,"queued" | "running" | "cancel_requested")
        {
            return None;
        }
        let kind = self.operation.operation.as_str();
        match kind
        {
            "cad" if self.operation.purpose == CadPurpose::Step => Some(kind),
            "cad_verify" | "drawing_build" | "drawing_verify" | "pcb_board_build" | "pcb_board_verify"
            | "pcb_footprint_build" | "pcb_footprint_verify" | "pcb_cam_build" | "pcb_cam_verify" | "pcb_import_parse" => Some(kind),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct IndexedProject
{
    version: String,
    project_id: Uuid,
    #[serde(default)]
    jobs: BTreeMap<Uuid, IndexedJob>,
    #[serde(default)]
    receipts: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    cancellations: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    archive_receipts: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    study_receipts: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    rf_validation_receipts: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    measurement_receipts: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    selection_receipts: BTreeMap<Uuid, SelectionReceipt>,
    #[serde(default)]
    pcb_imports: BTreeMap<Uuid, serde::de::IgnoredAny>,
    #[serde(default)]
    pcb_import_receipts: BTreeMap<Uuid, serde::de::IgnoredAny>,
}

pub(crate) fn project_location(path: &Path) -> Result<Option<ProjectLocation>>
{
    let raw = match read_bounded(&path.join(STATE_FILE))
    {
        Ok(raw) => raw,
        Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let state: IndexedProject = serde_json::from_slice(&raw)?;
    if state.version != STATE_VERSION
    {
        return Err(Error::Version("지원하지 않는 작업 영역 프로젝트 저장 형식입니다."));
    }
    let jobs = state.jobs.values().map(|job| job.id).collect();
    let exchange_pending = state.jobs.values().any(|job| job.active_exchange().is_some());
    let pcb_reading = state.jobs.values().any(|job| job.active_exchange() == Some("pcb_import_parse"));
    let requests = state.receipts.into_keys().chain(state.jobs.into_keys()).chain(state.cancellations.into_keys())
        .chain(state.archive_receipts.into_keys()).chain(state.study_receipts.into_keys())
        .chain(state.rf_validation_receipts.into_keys())
        .chain(state.measurement_receipts.into_keys()).chain(state.pcb_import_receipts.into_keys())
        .chain(state.selection_receipts.keys().copied()).collect();
    Ok(Some(ProjectLocation {project_id:state.project_id, jobs, requests, selection_receipts:state.selection_receipts,
        pcb_import_count:state.pcb_imports.len(),exchange_pending,pcb_reading}))
}

impl Project
{
    /// @brief 제공한 설계 원본을 새 경로의 최초 저장 개정으로 기록한다.
    pub fn create(path: &Path, document: &Value) -> Result<Self>
    {
        let (project_id, revision_id) = document_ids(document)?;
        let (revision, raw) = encode_revision(revision_id, document)?;
        match fs::create_dir(path)
        {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists =>
            {
                return Err(Error::Conflict("프로젝트 경로가 이미 존재합니다."));
            }
            Err(error) => return Err(error.into()),
        }
        let root = path.canonicalize()?;
        let lock = lock(&root)?;
        let state = State {
            version: STATE_VERSION.to_owned(),
            project_id,
            head: revision_id,
            saved: revision_id,
            revisions: BTreeMap::from([(revision_id, revision)]),
            quarantined_revisions: BTreeSet::new(),
            receipts: BTreeMap::new(),
            history: Some(History::default()),
            epoch: None,
            jobs: BTreeMap::new(),
            cancellations: BTreeMap::new(),
            publications: BTreeMap::new(),
            archive_receipts: BTreeMap::new(),
            studies: BTreeMap::new(),
            design_sweeps: BTreeMap::new(),
            study_receipts: BTreeMap::new(),
            rf_validations: BTreeMap::new(),
            rf_validation_receipts: BTreeMap::new(),
            measurement_attachments: BTreeMap::new(),
            measurement_receipts: BTreeMap::new(),
            pcb_imports: BTreeMap::new(),
            pcb_import_receipts: BTreeMap::new(),
            selection_receipts: BTreeMap::new(),
            latest_cad_job: None,
            latest_geometry_job: None,
            latest_solver_job: None,
            desktop_output: None,
            large_results: BTreeMap::new(),
        };
        write_revision(&root, revision_id, &raw)?;
        write_state(&root, &state)?;
        Ok(Self {
            root,
            state,
            original_path: None,
            archived_commands: BTreeSet::new(),
            active_cad: None,
            active_solver: None,
            active_large: None,
            _lock: lock,
        })
    }

    /// @brief 단일 기록자 잠금을 얻고 현재 개정과 저장 개정의 무결성을 확인한다.
    pub fn open(path: &Path) -> Result<Self>
    {
        Self::open_checked(path, |_| Ok(()))
    }

    /// @brief 기록자 잠금 안에서 열기 전제 조건을 검사한 뒤 프로젝트를 초기화한다.
    fn open_checked(path: &Path, check: impl FnOnce(&State) -> Result<()>) -> Result<Self>
    {
        let root = path.canonicalize()?;
        let state_path = root.join(STATE_FILE);
        if !fs::metadata(&state_path)?.is_file()
        {
            return Err(Error::Schema("선택한 위치에 저장 상태 파일이 없습니다."));
        }
        let lock = lock(&root)?;
        let state: State = serde_json::from_slice(&read_bounded(&state_path)?)?;
        if state.version != STATE_VERSION
        {
            return Err(Error::Version("지원하지 않는 네이티브 저장 형식입니다."));
        }
        check(&state)?;
        let (original_path, archived_commands) = crate::archive::archive_origin(&root)?;
        let mut project = Self {
            root,
            state,
            original_path,
            archived_commands,
            active_cad: None,
            active_solver: None,
            active_large: None,
            _lock: lock,
        };
        project.read_revision(project.head())?;
        if project.head() != project.saved_revision()
        {
            project.read_revision(project.saved_revision())?;
        }
        if project.state.history.is_none()
        {
            project.state.history = Some(project.recover_previous_history()?);
        }
        let history = project.edit_history();
        if history.undo.len() + history.redo.len() > HISTORY_LIMIT
            || history.undo.iter().chain(&history.redo).any(|edit| {
                !project.state.revisions.contains_key(&edit.before)
                    || !project.state.revisions.contains_key(&edit.after)
            })
        {
            return Err(Error::Integrity("저장 이력과 등록 개정이 다릅니다."));
        }
        project.park_studies(time::OffsetDateTime::now_utc().unix_timestamp())?;
        project.park_design_sweeps(time::OffsetDateTime::now_utc().unix_timestamp())?;
        #[cfg(windows)]
        project.reclaim_solver_stages();
        Ok(project)
    }

    /// @brief 프로젝트 원본의 ID를 반환한다.
    pub fn id(&self) -> Uuid
    {
        self.state.project_id
    }

    /// @brief 마지막으로 접수한 편집의 개정을 반환한다.
    pub fn head(&self) -> Uuid
    {
        self.state.head
    }

    /// @brief 마지막으로 저장한 개정을 반환한다.
    pub fn saved_revision(&self) -> Uuid
    {
        self.state.saved
    }

    /// @brief 이 프로젝트에 게시된 개정의 파일 참조를 반환한다.
    pub fn revision(&self, id: Uuid) -> Result<&Revision>
    {
        self.state
            .revisions
            .get(&id)
            .ok_or(Error::Schema("프로젝트에 등록되지 않은 개정입니다."))
    }

    pub(crate) fn revision_ids(&self) -> impl Iterator<Item = Uuid> + '_
    {
        self.state.revisions.keys().copied().filter(|id| !self.revision_is_quarantined(*id))
    }

    pub(crate) fn edit_receipts(&self) -> impl Iterator<Item = &ReceiptRecord>
    {
        self.state.receipts.values().filter(|record| !self.revision_is_quarantined(record.receipt.new_revision))
    }

    /// @brief 복구 때 별도로 보존한 손상 개정인지 확인한다.
    pub(crate) fn revision_is_quarantined(&self, id: Uuid) -> bool
    {
        self.state.quarantined_revisions.contains(&id)
    }

    pub(crate) fn snapshots(&self) -> impl Iterator<Item = &Value>
    {
        self.state.jobs.values().filter_map(|job| {
            if matches!(job.operation, Operation::Snapshot { .. }) && job.state() == "completed"
            {
                return job.events.last().and_then(|event| event.get("operation_result"));
            }
            None
        }).chain(self.state.studies.values().map(|study| &study.snapshot))
            .chain(self.state.design_sweeps.values().map(|sweep| &sweep.snapshot))
            .chain(self.state.rf_validations.values().map(|campaign| &campaign.snapshot))
    }

    /// @brief 이전 개정도 파일 해시와 식별자를 검증한 후 읽는다.
    pub fn read_revision(&self, id: Uuid) -> Result<Value>
    {
        if self.revision_is_quarantined(id)
        {
            return Err(Error::Integrity("복구 때 격리한 손상 개정입니다."));
        }
        read_verified_revision(&self.root, self.id(), id, self.revision(id)?)
    }

    /// @brief 평행 이동을 적용하고 적용 결과와 영수증을 함께 게시한다.
    pub fn move_conductor(&mut self, request: &MoveRequest) -> Result<MoveReceipt>
    {
        request.offsets_m()?;
        let request_hash = canonical_hash(&serde_json::to_value(request)?)?;
        self.move_with_receipt(request, request_hash, None)
    }

    fn move_with_receipt(&mut self, request: &MoveRequest, request_hash: String, expires: Option<i64>) -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(
            request.request_key, request.command_id, request.expected_revision, &request_hash,
        )?
        {
            return Ok(receipt);
        }
        let mut document = self.read_revision(self.head())?;
        if let Some(proposal) = canvas_edit::linked_translation(&document,request)?
        {
            let edit = PendingEdit {request_key:request.request_key,request_hash,command_id:request.command_id,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires};
            return self.store_canvas(edit,request.expected_revision,&document,proposal);
        }
        if let Some(geometry) = precision::linked_move(&document,request)?
        {
            let edit = PendingEdit {request_key:request.request_key,request_hash,command_id:request.command_id,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires};
            return self.commit_design(edit,request.expected_revision,DesignKind::Set(design_edit::Entity::Geometry),&json!({"geometry":geometry}),None);
        }
        translate(&mut document, request)?;
        constraints::validate(&document)?;
        let revision_id = Uuid::new_v4();
        let mut history = self.edit_history().clone();
        history.record(Edit {
            before:self.head(), after:revision_id, command_id:Some(request.command_id),
            target:EditTarget::Conductor {geometry_id:request.geometry_id},
        });
        self.commit_edit(document, PendingEdit {
            request_key: request.request_key,
            request_hash,
            command_id: request.command_id,
            revision_id,
            changed_ids: vec![request.geometry_id],
            invalidation_set: None,
            history_action: None,
            native_command: None,
            public_expires_at: expires,
        }, history)
    }

    /// @brief 마지막 적용 변경을 되돌린 원본을 새 개정으로 게시한다.
    pub fn undo(&mut self, request: &HistoryRequest) -> Result<MoveReceipt>
    {
        self.history_action(request, Direction::Undo)
    }

    /// @brief 가장 최근에 취소한 변경의 기하를 새 개정으로 다시 적용한다.
    pub fn redo(&mut self, request: &HistoryRequest) -> Result<MoveReceipt>
    {
        self.history_action(request, Direction::Redo)
    }

    /// @brief 현재 개정의 취소·다시 실행 가능 여부를 알려 준다.
    pub fn history_status(&self) -> HistoryStatus
    {
        self.edit_history().status()
    }

    pub(crate) fn edit_history(&self) -> &History
    {
        self.state.history.as_ref().expect("개정 이력은 프로젝트를 열 때 복원됩니다.")
    }

    fn replay_or_check(&self, key: Uuid, command: Uuid, expected: Uuid, hash: &str) -> Result<Option<MoveReceipt>>
    {
        if let Some(record) = self.state.receipts.get(&key)
        {
            if record.request_hash != hash
            {
                return Err(Error::IdempotencyConflict("다른 편집 요청에 사용한 키입니다."));
            }
            return Ok(Some(record.receipt.clone()));
        }
        if expected != self.head()
        {
            return Err(Error::Conflict("기준 개정이 현재 개정과 다릅니다."));
        }
        if self.archived_commands.contains(&command)
            || self.state.receipts.values().any(|record| record.command_id == command)
        {
            return Err(Error::Conflict("이미 사용한 명령 ID입니다."));
        }
        if self.receipt_count() >= MAX_RECEIPTS
            || self.archived_commands.len() + self.state.receipts.len() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("명령 이력 상한에 도달했습니다."));
        }
        Ok(None)
    }

    fn history_action(&mut self, request: &HistoryRequest, direction: Direction) -> Result<MoveReceipt>
    {
        let request_hash = canonical_hash(&serde_json::json!({"direction": direction, "request": request}))?;
        self.history_with_receipt(request, direction, request_hash, None)
    }

    fn history_with_receipt(&mut self, request: &HistoryRequest, direction: Direction, request_hash: String, expires: Option<i64>) -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(
            request.request_key, request.command_id, request.expected_revision, &request_hash,
        )?
        {
            return Ok(receipt);
        }
        let mut history = self.edit_history().clone();
        let edit = history.advance(direction).ok_or(Error::Conflict("취소하거나 다시 실행할 변경이 없습니다."))?;
        let (archive_basis, overlaid) = match direction
        {
            Direction::Undo => (edit.after, edit.before),
            Direction::Redo => (edit.before, edit.after),
        };
        let mut source = self.read_revision(overlaid)?;
        let mut current = self.read_revision(self.head())?;
        let (changed_ids, invalidation_set) = match edit.target
        {
            EditTarget::Conductor { geometry_id } =>
            {
                let id = geometry_id.to_string();
                let geometry = source["geometry"].as_array().and_then(|rows| rows.iter()
                    .find(|row| row["id"].as_str() == Some(&id)))
                    .ok_or(Error::Integrity("이전 변경의 도체를 찾을 수 없습니다."))?;
                let target = current["geometry"].as_array_mut().and_then(|rows| rows.iter_mut()
                    .find(|row| row["id"].as_str() == Some(&id)))
                    .ok_or(Error::Integrity("현재 개정에서 변경의 도체를 찾을 수 없습니다."))?;
                *target = geometry.clone();
                (vec![geometry_id], None)
            }
            EditTarget::Archive { changed_ids, undo_changed_ids, undo_invalidation, redo_invalidation } =>
            {
                let mut prior = self.read_revision(archive_basis)?;
                let schema = template::history_schema(&source,&prior).or_else(|| metadata_edit::metadata_history_schema(&source,&prior));
                let schema = schema.or_else(|| precision::history_schema(&source,&prior)).or(parameter_edit::parameter_history_schema(&source,&prior)?)
                    .or(design_edit::design_history_schema(&source,&prior)?);
                if let Some(schema) = schema
                {
                    source["schema_version"] = schema.clone();
                    prior["schema_version"] = schema;
                }
                let updated_targets = design_edit::target::revised_in_history(&source, &prior, &changed_ids);
                design_edit::target::align_existing_revisions(&mut prior, &current);
                if editable_archive_hash(&current)? != editable_archive_hash(&prior)?
                {
                    return Err(Error::Conflict("현재 편집값이 보존 명령의 기준 원본과 다릅니다."));
                }
                let modified_at = current["metadata"]["modified_at"].clone();
                design_edit::target::renew_changed_revisions(&mut source, &current, &updated_targets);
                current = source;
                current["metadata"]["modified_at"] = modified_at;
                let invalidation = match direction
                {
                    Direction::Undo => undo_invalidation,
                    Direction::Redo => redo_invalidation,
                };
                let invalidation_set = (!invalidation.is_empty()).then_some(invalidation);
                let changed_ids = match direction
                {
                    Direction::Undo => undo_changed_ids.unwrap_or(changed_ids),
                    Direction::Redo => changed_ids,
                };
                (changed_ids, invalidation_set)
            }
        };
        self.commit_edit(current, PendingEdit {
            request_key: request.request_key,
            request_hash,
            command_id: request.command_id,
            revision_id: Uuid::new_v4(),
            changed_ids,
            invalidation_set,
            history_action: Some(HistoryAction {
                direction, target_revision:edit.after, target_command:edit.command_id,
            }),
            native_command: None,
            public_expires_at: expires,
        }, history)
    }

    fn recover_previous_history(&self) -> Result<History>
    {
        let applied: BTreeMap<_, _> = self.state.receipts.values().filter_map(|record| {
            record.receipt.changed_ids.first().map(|id| (record.receipt.new_revision, (*id, record.command_id)))
        }).collect();
        let mut history = History::default();
        let mut head = self.head();
        while let Some((geometry_id, command_id)) = applied.get(&head)
        {
            if history.undo.len() == HISTORY_LIMIT
            {
                break;
            }
            let document = self.read_revision(head)?;
            let parent: Uuid = serde_json::from_value(document["parent_revision_ids"][0].clone())?;
            if parent == head || history.undo.iter().any(|edit| edit.after == parent)
            {
                return Err(Error::Integrity("이전 저장 개정의 부모 연결에 순환이 있습니다."));
            }
            self.revision(parent)?;
            history.undo.push_front(Edit {
                before:parent, after:head, command_id:Some(*command_id), target:EditTarget::Conductor {geometry_id:*geometry_id},
            });
            head = parent;
        }
        Ok(history)
    }

    fn commit_edit(&mut self, document: Value, edit: PendingEdit, history: History) -> Result<MoveReceipt>
    {
        self.commit_edit_with_publication(document, edit, history, |project, id, raw, state|
        {
            write_revision(&project.root, id, raw)?;
            write_state(&project.root, state)
        })
    }

    /// @brief 개정·영수증을 한 번 구성하고 파일 게시가 모두 끝난 뒤 메모리의 상태를 교체한다.
    fn commit_edit_with_publication(&mut self, mut document: Value, edit: PendingEdit, history: History,
        publish: impl FnOnce(&Self, Uuid, &[u8], &State) -> Result<()>) -> Result<MoveReceipt>
    {
        let id = edit.revision_id;
        let modified_at = document["metadata"]["modified_at"]
            .as_str()
            .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
            .ok_or(Error::Schema("유효한 수정 시각이 필요합니다."))?;
        let timestamp = OffsetDateTime::now_utc().max(modified_at)
            .format(&Rfc3339)
            .map_err(|_| Error::Schema("수정 시각을 기록할 수 없습니다."))?;
        document["parent_revision_ids"] = serde_json::json!([self.head()]);
        document["revision_id"] = serde_json::json!(id);
        document["metadata"]["modified_at"] = Value::String(timestamp);
        let receipt = MoveReceipt {
            project_id: self.id(),
            new_revision: id,
            revision_hash: canonical_hash(&document)?,
            changed_ids: edit.changed_ids,
            invalidation_set: edit.invalidation_set,
        };
        let (revision, raw) = encode_revision(id, &document)?;
        let public = edit.public_expires_at.map(|expires_at| PublicRecord {
            expires_at,
            history: history.status(),
        });
        let mut state = self.state.clone();
        if let Some(NativeCommand::PcbImport {upload_id,..}) = &edit.native_command
        {
            let upload = state.pcb_imports.get_mut(upload_id).ok_or(Error::Integrity("적용 명령의 봉인 원문을 찾지 못했습니다."))?;
            if upload.applied_revision.replace(id).is_some()
            {
                return Err(Error::Conflict("이 PCB 원문은 이미 설계에 반영했습니다."));
            }
        }
        state.head = id;
        state.revisions.insert(id, revision);
        state.receipts.insert(edit.request_key, ReceiptRecord {
            request_hash: edit.request_hash,
            command_id: edit.command_id,
            receipt: receipt.clone(),
            history_action: edit.history_action,
            native_command: edit.native_command,
            public,
        });
        state.history = Some(history);
        publish(self, id, &raw, &state)?;
        self.state = state;
        Ok(receipt)
    }

    /// @brief 현재 발급 epoch를 반환하고 만료됐으면 새 값을 먼저 게시한다.
    pub(crate) fn issue_epoch(&mut self, now: i64) -> Result<RequestEpoch>
    {
        if let Some(epoch) = self.state.epoch.filter(|epoch| epoch.expires_at > now)
        {
            return Ok(epoch);
        }
        let epoch = RequestEpoch { id: Uuid::new_v4(), expires_at: now + RETENTION_SECONDS };
        let mut state = self.state.clone();
        state.epoch = Some(epoch);
        write_state(&self.root, &state)?;
        self.state = state;
        Ok(epoch)
    }

    /// @brief 상위 작업 영역의 발급 epoch를 프로젝트 작업의 기록자에 연결한다.
    pub(crate) fn adopt_epoch(&mut self, epoch: RequestEpoch) -> Result<()>
    {
        if self.state.epoch.is_some_and(|current| current.id == epoch.id && current.expires_at == epoch.expires_at)
        {
            return Ok(());
        }
        let mut state = self.state.clone();
        state.epoch = Some(epoch);
        self.publish_state(state)
    }

    /// @brief 공개 요청의 해시·만료·응답 이력을 실제 편집과 한 번에 게시한다.
    pub(crate) fn public_edit(&mut self, request: PublicRequest, now: i64) -> Result<(MoveReceipt, HistoryStatus)>
    {
        let key = external_key(request.epoch, &request.key)?;
        self.reject_other_response_key(key, &request.digest, now)?;
        if let Some(job) = self.state.jobs.get(&key)
        {
            check_cached_request(job.expires_at, &job.request_digest, &request.digest, now)?;
            return Err(Error::Integrity("편집 응답과 작업 접수 응답의 종류가 다릅니다."));
        }
        if let Some(record) = self.state.receipts.get(&key)
        {
            let public = record.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at, &record.request_hash, &request.digest, now)?;
            return Ok((record.receipt.clone(), public.history.clone()));
        }
        self.check_epoch(request.epoch, now)?;
        let expires = Some(now + RETENTION_SECONDS);
        let receipt = match request.edit
        {
            PublicEdit::Move { geometry_id, dx_mm, dy_mm } =>
            {
                let command = MoveRequest {
                    request_key: key,
                    command_id: request.command,
                    expected_revision: request.expected,
                    geometry_id,
                    dx_mm,
                    dy_mm,
                };
                command.offsets_m()?;
                self.move_with_receipt(&command, request.digest, expires)?
            }
            PublicEdit::Route {values} => self.commit_route(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,&values)?,
            PublicEdit::Canvas {operation,values} => self.commit_canvas(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,&operation,&values)?,
            PublicEdit::History(direction) =>
            {
                let command = HistoryRequest { request_key: key, command_id: request.command, expected_revision: request.expected };
                self.history_with_receipt(&command, direction, request.digest, expires)?
            }
            PublicEdit::PcbSelection {input, preview_hash, catalog} => self.apply_pcb_selection(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:Some(NativeCommand::PcbSelection),
                public_expires_at:expires,
            }, request.expected, &input, &preview_hash, &catalog)?,
            edit @ (PublicEdit::PhysicalSetup { .. } | PublicEdit::InstallationConditions { .. }) =>
            {
                if let Some(receipt) = self.replay_or_check(key, request.command, request.expected, &request.digest)?
                {
                    return Ok((receipt, self.history_status()));
                }
                let before = self.read_revision(request.expected)?;
                if before["schema_version"] != "rfad.project/0.6"
                {
                    return Err(Error::Version("현재 저장 형식의 개정에서 물리 구성을 편집할 수 있습니다."));
                }
                let update = match edit
                {
                    PublicEdit::PhysicalSetup { input, cad } =>
                    {
                        crate::physical_setup::prepare(&before, &input, cad)?
                    }
                    PublicEdit::InstallationConditions { input } =>
                    {
                        crate::physical_setup::conditions::prepare(&before, &input)?
                    }
                    _ =>
                    {
                        unreachable!("물리 구성 변경 분기에서 다른 편집 종류를 받았습니다.")
                    }
                };
                let revision = Uuid::new_v4();
                let mut history = self.edit_history().clone();
                history.record(Edit {
                    before: request.expected, after: revision, command_id: Some(request.command),
                    target: EditTarget::Archive {changed_ids: update.changed_ids.clone(),undo_changed_ids:None,
                        undo_invalidation: update.invalidation.clone(), redo_invalidation: update.invalidation.clone()},
                });
                self.commit_edit(update.document, PendingEdit {
                    request_key: key, request_hash: request.digest, command_id: request.command, revision_id: revision,
                    changed_ids: update.changed_ids, invalidation_set: Some(update.invalidation), history_action: None,
                    native_command: Some(NativeCommand::PhysicalSetup {reason: update.reason}), public_expires_at: expires,
                }, history)?
            }
            PublicEdit::NetworkEdit {input} => self.commit_network_edit(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            }, &input)?,
            PublicEdit::Measurement {input} => self.commit_measurement_record(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            }, &input)?,
            PublicEdit::TemplateApply {input} => self.commit_template(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            }, request.expected, &input)?,
            PublicEdit::Design {kind,payload} => self.commit_design(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,kind,&payload,None)?,
            PublicEdit::Parameter {kind,payload} => self.commit_parameter(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,kind,&payload)?,
            PublicEdit::Metadata {kind,payload} => self.commit_metadata(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,kind,&payload)?,
            PublicEdit::Editor {selection, values} => self.commit_editor(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,&selection,&values)?,
            PublicEdit::DesignRulesEditor {input} =>
            {
                self.commit_rule_editor(PendingEdit {
                    request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                    changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
                },request.expected,&input)?
            }
            PublicEdit::SolverConditions {input} => self.commit_solver_condition(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,&input)?,
            PublicEdit::DrawingAnnotations {recipe} => self.commit_drawing_annotations(PendingEdit {
                request_key:key,request_hash:request.digest,command_id:request.command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:expires,
            },request.expected,&recipe)?,
        };
        Ok((receipt, self.history_status()))
    }

    /// @brief 속성 편집의 요청 재전송에서도 원래 저장 형식 이관 정보를 유지한다.
    pub(crate) fn committed_editor_migration(&self, epoch: Uuid, key: &str) -> Result<Option<Value>>
    {
        let key = external_key(epoch, key)?;
        let record = self.state.receipts.get(&key).ok_or(Error::Integrity("속성 변경 영수증을 찾을 수 없습니다."))?;
        match &record.native_command
        {
            Some(NativeCommand::Metadata {schema_migration,..} | NativeCommand::Parameter {schema_migration,..}
                | NativeCommand::Design {schema_migration,..}) => Ok(schema_migration.clone()),
            _ => Err(Error::Integrity("속성 변경 영수증의 명령 유형이 다릅니다.")),
        }
    }

    /// @brief 이미 접수한 규칙의 선택 결과와 원래 형식 이관 정보를 같은 영수증에서 읽는다.
    pub(crate) fn committed_rule_selection(&self, epoch: Uuid, key: &str) -> Result<(Value, Option<Value>)>
    {
        let key = external_key(epoch, key)?;
        let record = self.state.receipts.get(&key).ok_or(Error::Integrity("규칙 변경 영수증을 찾을 수 없습니다."))?;
        let Some(NativeCommand::Design {design_rules_editor:Some(editor),schema_migration,..}) = &record.native_command else
        {
            return Err(Error::Integrity("규칙 변경 영수증의 명령 유형이 다릅니다."));
        };
        Ok((editor["result_selection"].clone(), schema_migration.clone()))
    }

    /// @brief 같은 프로젝트 기록자로 검토된 UI 후보를 적용한다. 저장은 별도 동작이다.
    pub fn apply_pcb_review(&mut self, input: &Value, preview_hash: &str, command_id: Uuid, catalog: &crate::Catalog) -> Result<MoveReceipt>
    {
        if !crate::archive::valid_digest(preview_hash)
        {
            return Err(Error::Schema("PCB 후보의 검토 SHA-256이 필요합니다."));
        }
        let expected = serde_json::from_value(input["expected_revision"].clone())?;
        let request_key = Uuid::new_v5(&command_id, b"tracewave-pcb-selection-review");
        let request_hash = canonical_hash(&serde_json::json!({"request":"pcb.selection.apply","input":input,"preview_hash":preview_hash}))?;
        self.reject_other_response_key(request_key, &request_hash, OffsetDateTime::now_utc().unix_timestamp())?;
        self.apply_pcb_selection(PendingEdit {request_key,request_hash,command_id,revision_id:Uuid::new_v4(),
            changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:Some(NativeCommand::PcbSelection),
            public_expires_at:None}, expected,input,preview_hash,catalog)
    }

    /// @brief 적용 전 검토와 출처를 다시 확인하고 기존 편집 기록자로 원자적으로 게시한다.
    fn apply_pcb_selection(&mut self, mut edit: PendingEdit, expected: Uuid, input: &Value, preview_hash: &str,
        catalog: &crate::Catalog) -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let before = self.read_revision(expected)?;
        if before["schema_version"] != "rfad.project/0.6"
        {
            return Err(Error::Version("현재 형식의 개정에서 PCB 후보를 적용할 수 있습니다."));
        }
        let prepared = self.prepare_pcb_selection(input, catalog)?;
        if prepared.preview["preview_hash"] != preview_hash
        {
            return Err(Error::Conflict("검토한 PCB 미리보기와 적용 조건이 다릅니다."));
        }
        if prepared.preview["can_apply"] != true
        {
            return Err(Error::Schema("PCB 후보에 적용을 차단하는 검토 사항이 있습니다."));
        }
        use crate::pcb_selection::{selection_changed_ids, selection_payload};
        edit.changed_ids = selection_changed_ids(self.id(), &selection_payload(&before), &selection_payload(&prepared.document))?;
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:edit.revision_id,command_id:Some(edit.command_id),target:EditTarget::Archive {
            changed_ids:edit.changed_ids.clone(),undo_changed_ids:None,undo_invalidation:Vec::new(),redo_invalidation:Vec::new(),
        }});
        self.commit_edit(prepared.document, edit, history)
    }

    fn check_epoch(&self, id: Uuid, now: i64) -> Result<()>
    {
        if !self.state.epoch.is_some_and(|epoch| epoch.id == id && epoch.expires_at > now)
        {
            return Err(Error::IdempotencyExpired("알 수 없거나 만료된 발급 epoch입니다."));
        }
        Ok(())
    }

    pub(crate) fn api_path(&self) -> Result<String>
    {
        if let Some(path) = &self.original_path
        {
            return Ok(path.clone());
        }
        let name = self.root.file_name().and_then(|value| value.to_str())
            .ok_or(Error::Schema("공개 프로젝트 경로에는 UTF-8 이름이 필요합니다."))?;
        Ok(format!("projects/{name}"))
    }

    fn protected_workspace(&self) -> &Path
    {
        self.root.parent().filter(|parent| parent.file_name().and_then(|part| part.to_str())
            .is_some_and(|part| part.eq_ignore_ascii_case("projects"))).and_then(Path::parent).unwrap_or(&self.root)
    }

    /// @brief 프로젝트 상대 경로의 각 구성 요소가 실제 소유 디렉터리인지 확인한다.
    fn owned_subfolder(&self, relative: &str) -> Result<PathBuf>
    {
        crate::archive::validate_path(relative)?;
        let mut path = self.root.clone();
        for segment in relative.split('/')
        {
            path.push(segment);
            match fs::create_dir(&path)
            {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error.into()),
            }
            if !fs::symlink_metadata(&path)?.file_type().is_dir() || path.canonicalize()? != path
            {
                return Err(Error::Conflict("산출물의 경로가 프로젝트 안의 일반 폴더와 다릅니다."));
            }
        }
        Ok(path)
    }

    /// @brief 파일을 먼저 봉인한 뒤 발행 목록과 요청 영수증을 한 번에 게시한다.
    pub(crate) fn publish_archive(&mut self, request: ArchiveBuildRequest<'_>, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch, request.key)?;
        if let Some(record) = self.state.archive_receipts.get(&key)
        {
            check_cached_request(record.expires_at, &record.digest, &request.digest, now)?;
            return Ok(record.response.clone());
        }
        self.reject_other_response_key(key, &request.digest, now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(request.epoch, now)?;
        if request.expected != self.head()
        {
            return Err(Error::Conflict("보존 ZIP의 검토 기준 개정이 변경되었습니다."));
        }
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("발행 영수증 보존 상한에 도달했습니다."));
        }
        let publication = Publication::build(self, &request, &self.state.publications)?;
        let response = serde_json::to_value(&publication)?;
        let mut state = self.state.clone();
        state.publications.insert(publication.package_id, publication);
        state.archive_receipts.insert(key, ResponseReceipt {
            digest:request.digest, expires_at:now + RETENTION_SECONDS, response:response.clone(),
        });
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 현재 소유 프로젝트에 게시된 보존 묶음을 고정 순서로 반환한다.
    pub(crate) fn archive_publications(&self) -> Value
    {
        self.publication_list(ARCHIVE_EXPORT_PROFILE)
    }

    pub(crate) fn archive_chunk(&self, id: Uuid, sha256: &str, offset: u64) -> Result<Value>
    {
        self.publication_chunk(ARCHIVE_EXPORT_PROFILE,id,sha256,offset)
    }

    pub(crate) fn archive_receipt(&self, epoch: Uuid, key: &str, now: i64) -> Result<Value>
    {
        self.publication_receipt(ARCHIVE_EXPORT_PROFILE,epoch,key,now)
    }

    pub(crate) fn publication_list(&self, profile: &str) -> Value
    {
        json!({"profile":profile,"project_id":self.id(),
            "items":self.state.publications.values().filter(|record| record.profile == profile).collect::<Vec<_>>()})
    }

    pub(crate) fn publication_chunk(&self, profile: &str, id: Uuid, sha256: &str, offset: u64) -> Result<Value>
    {
        self.state.publications.get(&id).filter(|record| record.profile == profile)
            .ok_or(Error::Conflict("해당 프로젝트와 형식에 게시된 ZIP을 찾을 수 없습니다."))?
            .read(self,sha256,offset)
    }

    pub(crate) fn publication_receipt(&self, profile: &str, epoch: Uuid, key: &str, now: i64) -> Result<Value>
    {
        let key = external_key(epoch, key)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
            || self.state.cancellations.contains_key(&key) || self.state.study_receipts.contains_key(&key)
            || self.state.measurement_receipts.contains_key(&key)
            || self.state.selection_receipts.contains_key(&key) || self.state.pcb_import_receipts.contains_key(&key)
            || self.state.rf_validation_receipts.contains_key(&key)
        {
            return Err(Error::Conflict("다른 기능에서 발급한 영수증입니다."));
        }
        let (status, response) = match self.state.archive_receipts.get(&key)
        {
            Some(record) if record.response["profile"] != profile => return Err(Error::Conflict("다른 발행 형식의 영수증입니다.")),
            Some(record) if record.expires_at > now => ("found", Some(&record.response)),
            Some(_) => ("expired", None),
            None => ("unresolved", None),
        };
        Ok(json!({"status":status,"authoritative":true,"may_resubmit":false,"response":response}))
    }

    /// @brief 저장·열기·스냅샷 작업의 접수 영수증과 대기열을 같은 상태로 게시한다.
    pub(crate) fn admit_job(&mut self, request: JobRequest, now: i64) -> Result<Value>
    {
        self.admit_job_with_output(request,now,None)
    }

    fn admit_job_with_output(&mut self, request: JobRequest, now: i64, desktop: Option<output_work::DesktopOutput>) -> Result<Value>
    {
        self.admit_job_with_state(request, now, |state, _|
        {
            if let Some(desktop) = desktop
            {
                state.desktop_output = Some(desktop);
            }
        })
    }

    /// @brief 작업과 해당 작업을 소유하는 상태 변경을 하나의 게시로 처리한다.
    fn admit_job_with_state(&mut self, request: JobRequest, now: i64, update: impl FnOnce(&mut State, &mut Job)) -> Result<Value>
    {
        let key = external_key(request.epoch, &request.key)?;
        if let Some(ack) = self.replay_job(request.epoch, &request.key, &request.digest, now)?
        {
            return Ok(ack);
        }
        self.check_epoch(request.epoch, now)?;
        if request.expected.is_some_and(|id| id != self.head())
        {
            return Err(Error::Conflict("작업의 기준 개정이 현재 개정과 다릅니다."));
        }
        if request.operation.uses_cad_worker() && self.has_cad_work()
        {
            return Err(Error::Resource("이미 이 프로젝트의 CAD 작업을 실행 중입니다."));
        }
        if request.operation.uses_exchange_slot() && self.has_pcb_import_work()
        {
            return Err(Error::Resource("이미 이 프로젝트에서 PCB 원문을 읽고 있습니다."));
        }
        if matches!(request.operation, Operation::SolverRun { .. }) && (self.has_solver_work() || self.has_study_work())
        {
            return Err(Error::Resource("이미 이 프로젝트의 openEMS 작업을 실행 중입니다."));
        }
        if self.state.jobs.len() >= MAX_JOBS || self.receipt_count() >= MAX_RECEIPTS
            || self.state.jobs.values().filter(|job| job.state() == "queued").count() >= MAX_QUEUE
        {
            return Err(Error::Resource("작업 보존 또는 대기열 상한에 도달했습니다."));
        }
        let mut job = Job::accept(request.digest, request.expected, request.operation, now);
        let mut state = self.state.clone();
        update(&mut state, &mut job);
        let ack = job.ack();
        state.jobs.insert(key, job);
        self.publish_state(state)?;
        Ok(ack)
    }

    pub(crate) fn replay_job(&self, epoch: Uuid, request_key: &str, digest: &str, now: i64) -> Result<Option<Value>>
    {
        let key = external_key(epoch, request_key)?;
        self.reject_other_response_key(key, digest, now)?;
        if let Some(job) = self.state.jobs.get(&key)
        {
            check_cached_request(job.expires_at, &job.request_digest, digest, now)?;
            return Ok(Some(job.ack()));
        }
        if let Some(receipt) = self.state.receipts.get(&key)
        {
            let public = receipt.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at, &receipt.request_hash, digest, now)?;
            return Err(Error::Integrity("작업 접수 응답과 편집 응답의 종류가 다릅니다."));
        }
        Ok(None)
    }

    pub(crate) fn job_status(&self, id: Uuid, cursor: usize) -> Result<Value>
    {
        self.state.jobs.values().find(|job| job.id == id).and_then(|job| job.status(cursor))
            .ok_or(Error::Schema("작업 또는 cursor를 찾을 수 없습니다."))
    }

    /// @brief 시작 전 자료 작업의 취소 상태와 응답을 같은 상태 파일에 저장한다.
    pub(crate) fn cancel_job(&mut self, epoch: Uuid, request_key: &str, digest: String, id: Uuid,
        reason: &str, now: i64) -> Result<Value>
    {
        let key = external_key(epoch, request_key)?;
        if let Some(record) = self.state.cancellations.get(&key)
        {
            check_cached_request(record.expires_at, &record.digest, &digest, now)?;
            return Ok(record.response.clone());
        }
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
            || self.response_receipt(key).is_some()
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(epoch, now)?;
        self.recover_before_cancel(id, now)?;
        let mut state = self.state.clone();
        let (owner, job) = state.jobs.iter_mut().find(|(_, job)| job.id == id)
            .ok_or(Error::Schema("취소할 작업을 찾을 수 없습니다."))?;
        let owner = *owner;
        let worker_requested = if job.operation.uses_native_worker() && matches!(job.state(), "preparing" | "running" | "postprocessing")
        {
            job.add_event("cancel_requested", now, Some(("reason", reason.into())));
            Some(Instant::now())
        }
        else
        {
            None
        };
        let response = if worker_requested.is_some()
        {
            json!({"job_id":id,"state":job.state(),"events_cursor":job.events.len()})
        }
        else
        {
            job.cancel_queued(reason, now)
        };
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("작업 취소 영수증 보존 상한에 도달했습니다."));
        }
        state.cancellations.insert(key, ResponseReceipt {digest, expires_at:now + RETENTION_SECONDS, response:response.clone()});
        self.publish_state(state)?;
        if let (Some((active, task)), Some(requested)) = (&mut self.active_cad, worker_requested)
        {
            if *active == owner
            {
                task.request_cancel(requested);
            }
        }
        if let (Some((active, task)), Some(requested)) = (&mut self.active_solver, worker_requested)
        {
            if *active == owner
            {
                task.request_cancel(requested);
            }
        }
        Ok(response)
    }

    fn reject_other_response_key(&self, key: Uuid, digest: &str, now: i64) -> Result<()>
    {
        if let Some(record) = self.response_receipt(key)
        {
            check_cached_request(record.expires_at, &record.digest, digest, now)?;
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        Ok(())
    }

    /// @brief 이 프로젝트에서 즉시 응답과 함께 기록한 공개 요청의 접수 영수증을 찾는다.
    fn response_receipt(&self, key: Uuid) -> Option<&ResponseReceipt>
    {
        self.state.cancellations.get(&key).or_else(|| self.state.archive_receipts.get(&key))
            .or_else(|| self.state.study_receipts.get(&key)).or_else(|| self.state.measurement_receipts.get(&key))
            .or_else(|| self.state.selection_receipts.get(&key).map(|receipt| &receipt.delivery))
            .or_else(|| self.state.pcb_import_receipts.get(&key)).or_else(|| self.state.rf_validation_receipts.get(&key))
    }

    fn receipt_count(&self) -> usize
    {
        self.state.receipts.len() + self.state.jobs.len() + self.state.cancellations.len() + self.state.archive_receipts.len()
            + self.state.study_receipts.len() + self.state.measurement_receipts.len() + self.state.selection_receipts.len()
            + self.state.pcb_import_receipts.len() + self.state.rf_validation_receipts.len()
    }

    /// @brief 중단 상태를 기록하고 접수한 자료 작업을 원자적으로 완료한다.
    pub(crate) fn run_pending(&mut self, now: i64) -> Result<()>
    {
        self.run_pending_matching(now, |_| true)
    }

    fn run_pending_matching(&mut self, now: i64, matches_job: impl Fn(&Job) -> bool) -> Result<()>
    {
        while let Some((key, job)) = self.state.jobs.iter()
            .filter(|(_, job)| !job.operation.uses_native_worker() && matches!(job.state(), "queued" | "running"))
            .filter(|(_, job)| matches_job(job))
            .min_by_key(|(_, job)| job.accepted_at)
        {
            let key = *key;
            let operation = job.clone();
            let mut state = self.state.clone();
            let pending = state.jobs.get_mut(&key).expect("접수한 작업이 필요합니다.");
            let repeatable = matches!(operation.operation,
                Operation::SolverPlan { .. } | Operation::SolverPrepare { .. } | Operation::CadPreview { .. }
                    | Operation::DrawingBuild { .. } | Operation::DrawingVerify { .. }
                    | Operation::PcbBoardBuild { .. } | Operation::PcbBoardVerify { .. }
                    | Operation::PcbFootprintBuild { .. } | Operation::PcbFootprintVerify { .. }
                    | Operation::PcbCamBuild { .. } | Operation::PcbCamVerify { .. } | Operation::PcbImportParse { .. });
            let campaign_step = state.rf_validations.values().any(|record| record.owns_job(key));
            if operation.state() == "running" && (!repeatable || campaign_step)
            {
                let error = matches!(operation.operation,Operation::DesignValidate {..}).then(|| {
                    ("error",json!({"domain_code":"E_CONFLICT","message":"이전 프로세스가 완료 전에 종료되었습니다."}))
                });
                pending.add_event("interrupted", now, error);
                self.publish_state(state)?;
                continue;
            }
            if operation.state() != "running"
            {
                pending.add_event("running", now, None);
                self.publish_state(state)?;
            }
            let mut finished = self.state.clone();
            let result = self.execute_job(&mut finished, &operation, now);
            let job = finished.jobs.get_mut(&key).expect("접수한 작업이 필요합니다.");
            match result
            {
                Ok(mut value) =>
                {
                    let artifacts = value.as_object_mut().and_then(|object| object.remove("prepared_artifacts"));
                    job.add_event("completed", now, Some(("operation_result", value)));
                    if let Some(Value::Array(artifacts)) = artifacts
                    {
                        job.artifacts = artifacts;
                    }
                }
                Err(error) =>
                {
                    let error = if matches!(operation.operation,Operation::DesignValidate {..})
                    {
                        design_validation::job_error(&error)
                    }
                    else
                    {
                        json!({"code":error.to_string().split_whitespace().next().unwrap_or("E_DISK"),"message_ko":error.to_string()})
                    };
                    job.add_event("failed",now,Some(("error",error)));
                }
            }
            self.publish_state(finished)?;
        }
        Ok(())
    }

    fn execute_job(&self, state: &mut State, job: &Job, now: i64) -> Result<Value>
    {
        match &job.operation
        {
            Operation::CadPreview { preview } => return Ok(preview.clone()),
            Operation::DrawingBuild { input } => return self.publish_drawing(job.run_id,input),
            Operation::DrawingVerify { original_job_id, manifest_sha256 } =>
                return self.inspect_drawing(job.run_id,*original_job_id,manifest_sha256),
            Operation::PcbBoardBuild { input } => return self.publish_kicad(job.run_id,KiCadFormat::Board,input),
            Operation::PcbFootprintBuild { input } => return self.publish_kicad(job.run_id,KiCadFormat::Footprint,input),
            Operation::PcbBoardVerify { original_job_id, manifest_sha256 }
                | Operation::PcbFootprintVerify { original_job_id, manifest_sha256 } =>
                return self.verify_kicad(job.run_id,*original_job_id,manifest_sha256),
            Operation::PcbCamBuild { input } => return self.publish_cam(job.run_id,input),
            Operation::PcbCamVerify { original_job_id, manifest_sha256 } =>
                return self.verify_cam(job.run_id,*original_job_id,manifest_sha256),
            Operation::PcbImportParse { upload_id,runtime } =>
                return self.execute_pcb_import_parse(job,*upload_id,runtime),
            Operation::SolverPlan { plan } => return self.publish_solver_plan(job.run_id, plan),
            Operation::SolverPrepare { analysis_plan, prepared_id, budget_seconds } =>
                return self.publish_solver_preparation(job.run_id, analysis_plan, *prepared_id, *budget_seconds, job.output_limit_bytes),
            _ => (),
        }
        let current = job.revision.unwrap_or_else(|| self.head());
        let current_doc = self.read_revision(current)?;
        let revision = self.revision(current)?;
        let artifact = |folder: &str| serde_json::json!({
            "uri": format!("{folder}/project.json"), "sha256": revision.sha256, "bytes": revision.bytes,
        });
        match &job.operation
        {
            Operation::Open { summary } => self.open_document(current_doc, revision, self.saved_revision(), *summary),
            Operation::DesignValidate { purpose } => design_validation::validate(&current_doc, *purpose),
            Operation::Create { .. } => Err(Error::Integrity("생성 작업은 작업 영역의 기록자에서 실행해야 합니다.")),
            Operation::Cad { .. } | Operation::CadVerify { .. } =>
                Err(Error::Integrity("CAD 작업은 작업자 기록자에서 실행해야 합니다.")),
            Operation::SolverRun { .. } => Err(Error::Integrity("openEMS 실행은 해석 작업자 기록자에서 실행해야 합니다.")),
            Operation::LargeRegister { .. } | Operation::LargeTransfer { .. } =>
                Err(Error::Integrity("대용량 결과는 전용 I/O 작업에서 실행해야 합니다.")),
            Operation::CadPreview { .. } => unreachable!("STEP 미리보기 자료 요청을 먼저 처리했습니다."),
            Operation::DrawingBuild { .. } | Operation::DrawingVerify { .. } => unreachable!("기술 도면 요청을 먼저 처리했습니다."),
            Operation::PcbBoardBuild { .. } | Operation::PcbBoardVerify { .. }
                | Operation::PcbFootprintBuild { .. } | Operation::PcbFootprintVerify { .. } =>
                unreachable!("KiCad 요청을 먼저 처리했습니다."),
            Operation::PcbCamBuild { .. } | Operation::PcbCamVerify { .. } => unreachable!("CAM 요청을 먼저 처리했습니다."),
            Operation::PcbImportParse { .. } => unreachable!("PCB 원문 읽기 요청을 먼저 처리했습니다."),
            Operation::SolverPlan { .. } | Operation::SolverPrepare { .. } => unreachable!("해석 입력 게시 요청을 먼저 처리했습니다."),
            Operation::Save =>
            {
                if current != self.head()
                {
                    return Err(Error::Conflict("접수 후 현재 개정이 바뀌었습니다."));
                }
                state.saved = current;
                Ok(serde_json::json!({
                    "saved_revision":current,"checksum":revision.sha256,
                    "artifact":artifact(&format!("revisions/{current}")),
                }))
            }
            Operation::Snapshot { description, snapshot_id } =>
            {
                let snapshot = self.snapshot_reference(current,&current_doc,*snapshot_id,description,now)?;
                self.seal_snapshot(&snapshot,&current_doc)?;
                Ok(snapshot)
            }
        }
    }

    fn snapshot_reference(&self, revision: Uuid, document: &Value, id: Uuid, description: &str, now: i64) -> Result<Value>
    {
        let source = self.revision(revision)?;
        Ok(json!({"snapshot_id":id,"project_id":self.id(),"revision_id":revision,"schema_version":document["schema_version"],
            "canonical_version":"rfad.canonical/1.0","content_hash":canonical_hash(document)?,"sealed_at":now,
            "description":description,"artifact":{"uri":format!("snapshots/{revision}/{id}/project.json"),
                "sha256":source.sha256,"bytes":source.bytes},"validation_state":"not_evaluated"}))
    }

    fn seal_snapshot(&self, snapshot: &Value, document: &Value) -> Result<()>
    {
        let revision: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        let id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        write_immutable(&self.root.join(format!("snapshots/{revision}/{id}/project.json")),&canonical_bytes(document)?)
    }

    pub(crate) fn open_revision_result(&self, id: Uuid, saved: Uuid, summary: bool) -> Result<Value>
    {
        let revision = self.revision(id)?;
        self.open_document(self.read_revision(id)?, revision, saved, summary)
    }

    fn open_document(&self, document: Value, revision: &Revision, saved: Uuid, summary: bool) -> Result<Value>
    {
        if !summary && revision.bytes > 512 * 1024
        {
            return Err(Error::Resource("큰 원본은 summary로 여십시오."));
        }
        let targets = document["targets"].as_array().into_iter().flatten().map(target_input_status).collect::<Vec<_>>();
        let mut result = json!({
            "project_id":self.id(),"revision_id":revision.id,"revision_hash":revision.sha256,
            "saved_revision":saved,"diagnostics":[],"target_input_statuses":targets,
        });
        if !summary
        {
            result["document"] = document;
        }
        Ok(result)
    }

    fn publish_state(&mut self, state: State) -> Result<()>
    {
        write_state(&self.root, &state)?;
        self.state = state;
        Ok(())
    }

    /// @brief 현재 개정을 저장 기준점으로 게시하며 재저장에는 개정을 추가하지 않는다.
    pub fn save(&mut self, expected: Uuid) -> Result<&Revision>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("저장할 개정이 현재 개정과 다릅니다."));
        }
        self.read_revision(expected)?;
        if self.state.saved != expected
        {
            let mut state = self.state.clone();
            state.saved = expected;
            write_state(&self.root, &state)?;
            self.state = state;
        }
        self.revision(expected)
    }

    /// @brief 과거 개정의 봉인된 복소 결과 원본, 정규 데이터 또는 HDF5를 읽는다.
    pub fn read_network_artifact(&self, revision: Uuid, dataset: Uuid, kind: &str) -> Result<Vec<u8>>
    {
        if !matches!(kind, "raw" | "dataset" | "normalized_hdf5")
        {
            return Err(Error::Schema("지원하지 않는 복소 자료 파일 종류입니다."));
        }
        let document = self.read_revision(revision)?;
        let records = document["extensions"]["rfad.network-library"]["datasets"]
            .as_array()
            .ok_or(Error::Schema("이 개정에 복소 자료가 없습니다."))?;
        let id = dataset.to_string();
        let record = records.iter().find(|record| record["id"].as_str() == Some(&id))
            .ok_or(Error::Schema("이 개정에 등록되지 않은 복소 자료입니다."))?;
        let reference = &record[kind];
        match self.read_artifact_reference(reference, 8 * 1024 * 1024)
        {
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound && self.original_path.is_some()
                && crate::archive::artifact_was_omitted(&self.root, reference)? =>
            {
                Err(Error::MissingArtifact("이 복소 결과의 원문은 보존 ZIP에서 빠져 있습니다. 원래 프로젝트에서 확인하십시오."))
            }
            result => result,
        }
    }

    /// @brief 프로젝트 상대 참조의 바이트 수와 SHA-256을 검증한다.
    pub(crate) fn read_artifact_reference(&self, reference: &Value, limit: u64) -> Result<Vec<u8>>
    {
        let length = reference["bytes"].as_u64()
            .filter(|length| *length > 0 && *length <= limit)
            .ok_or(Error::Resource("산출물 참조의 크기가 상한을 벗어났습니다."))?;
        let uri = reference["uri"]
            .as_str()
            .ok_or(Error::Schema("산출물에 경로 참조가 필요합니다."))?;
        let relative = Path::new(uri);
        if !uri.starts_with("projects/")
            || uri.contains(['\\', ':'])
            || uri.split('/').any(|part| matches!(part, "" | "." | ".."))
            || !relative.components().all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(Error::Schema("프로젝트 기준의 상대 경로가 필요합니다."));
        }
        let path = self.root.join(relative).canonicalize()?;
        if !path.starts_with(&self.root)
        {
            return Err(Error::Schema("산출물 경로가 프로젝트 밖을 가리킵니다."));
        }
        let raw = read_limited(&path, length).map_err(|error| match error
        {
            Error::Resource(_) => Error::Integrity("산출물 파일이 봉인된 크기를 초과했습니다."),
            error => error,
        })?;
        if reference["sha256"].as_str() != Some(&sha256(&raw)) || length != raw.len() as u64
        {
            return Err(Error::Integrity("산출물 파일의 해시나 크기가 다릅니다."));
        }
        Ok(raw)
    }
}

pub(crate) fn external_key(epoch: Uuid, key: &str) -> Result<Uuid>
{
    let digest = canonical_hash(&serde_json::json!([epoch, key]))?;
    let value = u128::from_str_radix(&digest[..32], 16)
        .map_err(|_| Error::Integrity("요청 키 해시 형식이 다릅니다."))?;
    Ok(Uuid::from_u128(value))
}

pub(crate) fn check_cached_request(expires: i64, stored: &str, received: &str, now: i64) -> Result<()>
{
    if expires <= now
    {
        return Err(Error::IdempotencyExpired("접수 기록 보존 기간이 지났습니다."));
    }
    if stored != received
    {
        return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
    }
    Ok(())
}

fn document_ids(document: &Value) -> Result<(Uuid, Uuid)>
{
    if !matches!(document["schema_version"].as_str(), Some(
        "rfad.project/0.1" | "rfad.project/0.2" | "rfad.project/0.3"
        | "rfad.project/0.4" | "rfad.project/0.5" | "rfad.project/0.6"
    ))
    {
        return Err(Error::Version("지원하지 않는 프로젝트 원본 형식입니다."));
    }
    Ok((
        serde_json::from_value(document["project_id"].clone())?,
        serde_json::from_value(document["revision_id"].clone())?,
    ))
}

/// @brief 프로젝트 열기에서 목표의 입력만 표시하고 해석과 판정 상태를 변경하지 않는다.
fn target_input_status(target: &Value) -> Value
{
    let numeric = |value: &Value| !value["value_si"].is_null();
    let criteria = target["criteria"].as_array().into_iter().flatten().collect::<Vec<_>>();
    let metrics: serde_json::Map<String, Value> = ["s11_db", "radiation_efficiency", "total_efficiency", "fractional_bandwidth"]
        .into_iter().map(|metric| {
            let entered = criteria.iter().any(|criterion| criterion["metric"] == metric && !criterion["limit"]["value"].is_null());
            (metric.to_owned(), json!(if entered { "not_evaluated" } else { "missing_target" }))
        }).collect();
    let missing = [("port_id", target["port_id"].is_null()), ("reference_impedance", !numeric(&target["reference_impedance"])),
        ("reference_plane", target["reference_plane"].is_null()), ("band.reference", !numeric(&target["band"]["reference"]))]
        .into_iter().filter_map(|(name, missing)| missing.then_some(name)).collect::<Vec<_>>();
    json!({"id":target["id"], "revision_id":target["revision_id"], "metrics":metrics,
        "missing_conditions":missing, "evaluation_status":"not_evaluated"})
}

pub(crate) fn editable_archive_hash(document: &Value) -> Result<String>
{
    let mut content = document.clone();
    let root = content.as_object_mut().ok_or(Error::Schema("보존 개정 원본 객체가 필요합니다."))?;
    root.remove("revision_id");
    root.remove("parent_revision_ids");
    content["metadata"].as_object_mut().ok_or(Error::Schema("보존 개정의 메타데이터가 필요합니다."))?
        .remove("modified_at");
    canonical_hash(&content)
}

pub(crate) fn register_archive_state(root: &Path, project_id: Uuid, head: Uuid, saved: Uuid,
    revisions: BTreeMap<Uuid, Revision>, history: History) -> Result<()>
{
    write_state(root, &State {
        version:STATE_VERSION.to_owned(), project_id, head, saved, revisions, history:Some(history),
        quarantined_revisions:BTreeSet::new(), receipts:BTreeMap::new(), epoch:None, jobs:BTreeMap::new(), cancellations:BTreeMap::new(),
        publications:BTreeMap::new(), archive_receipts:BTreeMap::new(), studies:BTreeMap::new(), design_sweeps:BTreeMap::new(),
        study_receipts:BTreeMap::new(), rf_validations:BTreeMap::new(), rf_validation_receipts:BTreeMap::new(),
        measurement_attachments:BTreeMap::new(), measurement_receipts:BTreeMap::new(), selection_receipts:BTreeMap::new(),
        pcb_imports:BTreeMap::new(), pcb_import_receipts:BTreeMap::new(),
        latest_cad_job:None, latest_geometry_job:None, latest_solver_job:None,
        desktop_output:None, large_results:BTreeMap::new(),
    })
}

pub(crate) fn lock(root: &Path) -> Result<File>
{
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(WRITE_LOCK_FILE))?;
    match file.try_lock()
    {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Conflict("이미 연 프로젝트입니다.")),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(crate) fn read_bounded(path: &Path) -> Result<Vec<u8>>
{
    read_limited(path, MAX_DOCUMENT_BYTES)
}

pub(crate) fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>>
{
    let mut raw = Vec::new();
    File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > limit
    {
        return Err(Error::Resource("파일을 읽는 최대 바이트 수를 초과했습니다."));
    }
    Ok(raw)
}

fn check_size(raw: &[u8]) -> Result<()>
{
    if raw.len() as u64 > MAX_DOCUMENT_BYTES
    {
        return Err(Error::Resource("프로젝트 저장 파일의 24 MiB 한도를 초과했습니다."));
    }
    Ok(())
}

fn encode_revision(id: Uuid, document: &Value) -> Result<(Revision, Vec<u8>)>
{
    let raw = canonical_bytes(document)?;
    check_size(&raw)?;
    let revision = Revision {
        id,
        sha256: sha256(&raw),
        bytes: raw.len() as u64,
    };
    Ok((revision, raw))
}

/// @brief 기록자의 상태를 변경하지 않고 저장 및 현재 개정의 등록 파일을 찾는다.
#[derive(Deserialize)]
struct DesktopProjectHeader
{
    version: String,
    project_id: Uuid,
    head: Uuid,
    saved: Uuid,
    revisions: BTreeMap<Uuid, Revision>,
}

impl DesktopProjectHeader
{
    fn read(root: &Path) -> Result<Self>
    {
        Self::parse(&read_bounded(&root.join(STATE_FILE))?)
    }

    fn parse(raw: &[u8]) -> Result<Self>
    {
        let header: Self = serde_json::from_slice(raw)?;
        if header.version != STATE_VERSION
        {
            return Err(Error::Version("지원하지 않는 네이티브 저장 형식입니다."));
        }
        Ok(header)
    }

    fn read_document(&self, root: &Path, id: Uuid) -> Result<Value>
    {
        let revision = self.revisions.get(&id).ok_or(Error::Integrity("등록한 개정을 찾을 수 없습니다."))?;
        read_verified_revision(root, self.project_id, id, revision)
    }
}

/// @brief 열린 기록자와 읽기 전용 조회가 동일한 개정 해시와 정규 원본을 검증한다.
fn read_verified_revision(root: &Path, project: Uuid, id: Uuid, revision: &Revision) -> Result<Value>
{
    let raw = read_bounded(&revision_path(root, id))?;
    if revision.id != id || revision.bytes != raw.len() as u64 || revision.sha256 != sha256(&raw)
    {
        return Err(Error::Integrity("개정 파일의 해시나 크기가 다릅니다."));
    }
    let document = serde_json::from_slice(&raw)?;
    if document_ids(&document)? != (project, id) || canonical_bytes(&document)? != raw
    {
        return Err(Error::Integrity("개정 식별자나 정규 바이트가 다릅니다."));
    }
    Ok(document)
}

fn revision_path(root: &Path, id: Uuid) -> PathBuf
{
    root.join("revisions").join(id.to_string()).join("project.json")
}

fn write_revision(root: &Path, id: Uuid, raw: &[u8]) -> Result<()>
{
    let path = revision_path(root, id);
    write_immutable(&path, raw)
}

pub(crate) fn write_immutable(path: &Path, raw: &[u8]) -> Result<()>
{
    let folder = path.parent().expect("개정 파일은 개정 폴더에 속합니다.");
    fs::create_dir_all(folder)?;
    let mut temporary = NamedTempFile::new_in(folder)?;
    temporary.write_all(raw)?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(path).map_err(|error| error.error)?;
    Ok(())
}

fn write_state(root: &Path, state: &State) -> Result<()>
{
    write_atomic_state(root, STATE_FILE, state)
}

pub(crate) fn write_atomic_state(root: &Path, name: &str, state: &impl Serialize) -> Result<()>
{
    let raw = serde_json::to_vec(state)?;
    check_size(&raw)?;
    let mut temporary = NamedTempFile::new_in(root)?;
    temporary.write_all(&raw)?;
    temporary.as_file().sync_all()?;
    temporary.persist(root.join(name)).map_err(|error| error.error)?;
    Ok(())
}
