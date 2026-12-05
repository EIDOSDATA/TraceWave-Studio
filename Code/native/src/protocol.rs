//! @brief 동일한 프로젝트 코어를 쓰는 JSON-RPC 및 MCP 접속이다.

use crate::archive::{ARCHIVE_CHUNK_BYTES, ARCHIVE_EXPORT_PROFILE, ARCHIVE_RECEIVE_MAX,
    ARCHIVE_RECEIVE_METHODS, ARCHIVE_RECEIVE_PROFILE, ArchiveBuildRequest, ReceiveRequest, valid_digest};
use crate::history::Direction;
use crate::jobs::{CadPurpose, JobRequest, Operation};
use crate::mesh::CAD_PROFILE;
use crate::project::{ANNOTATION_COMMAND, EVIDENCE_METHOD, EVIDENCE_PROFILE, HANDOFF_PROFILE, MAX_RECEIPTS, PACKAGE_BUILD, PACKAGE_LIST,
    PACKAGE_PREVIEW, PACKAGE_READ, PACKAGE_RECEIPT, PublicEdit, PublicRequest, RETENTION_SECONDS,
    RF_VALIDATION_MUTATIONS, RF_VALIDATION_PROFILE, RF_VALIDATION_READS, RfValidationRequest, external_key};
use crate::solver::{NATIVE_PCB_PROFILE, NATIVE_REFERENCE_PROFILE, NATIVE_RUNTIME_PROFILE, RadiationPage};
use crate::workspace::{CreationRequest, Workspace};
use crate::{Catalog, Error, Project, canonical_bytes, canonical_hash};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

mod handoff;
mod pcb_import;
mod pcb_features;
mod physical;
mod precision;

const VERSION: &str = "rfad.api/2.0";
const MAX_FRAME: usize = 1024 * 1024;
const MAX_STRING: usize = 8192;
const MAX_BATCH: usize = 16;
const MAX_DEPTH: usize = 64;
const APPLY_COMMAND: &str = "project.apply_command";
const EDITOR_APPLY: &str = "editor.apply";
const SUPPORTED: &[(&str, &str)] = &[
    ("canvas.apply", "rfad.canvas/0.1"),
    (EDITOR_APPLY, crate::project::EDITOR_PROFILE),
    (crate::project::DESIGN_RULES_APPLY, crate::project::DESIGN_RULES_PROFILE),
    (crate::project::solver_conditions::SAVE, crate::project::solver_conditions::PROFILE),
    ("network.apply", crate::project::NETWORK_IMPORT_PROFILE),
    ("pcb.selection.apply", "rfad.pcb-selection/0.1"),
    ("physical.setup.apply", crate::physical_setup::PROFILE),
    ("project.redo", "rfad.editor/0.1"),
    ("project.undo", "rfad.editor/0.1"),
];
const FILE_METHODS: &[(&str, &str)] = &[
    ("project.open", "API-002"),
    ("project.save", "API-004"),
    ("snapshot.create", "API-005"),
    ("design.validate", "API-006"),
];
const CATALOG_METHODS: &[&str] = &["catalog.status", "catalog.connect", "catalog.search", "catalog.get",
    "catalog.stackup_draft", "catalog.stackup_suggestions"];
const PCB_SELECTION_METHODS: &[&str] = &["pcb.selection.context", "pcb.selection.get", "pcb.selection.preview"];
const CAD_METHODS: &[(&str, &str)] = &[
    ("geometry.build", "API-008"), ("export.preview", "API-023"), ("export.build", "API-024"), ("export.verify", "API-025"),
];
const ARCHIVE_BUILD: &str = "archive.export.build";
const ARCHIVE_METHODS: &[&str] = &[
    "archive.export.preview", ARCHIVE_BUILD, "archive.export.list", "archive.export.read", "archive.export.receipt",
];
const EXPORT_READS: &[&str] = &["export.context", "export.list", "export.get", "export.receipt"];
const HANDOFF_METHODS: &[&str] = &[PACKAGE_PREVIEW,PACKAGE_BUILD,PACKAGE_LIST,PACKAGE_READ,PACKAGE_RECEIPT];
const SOLVER_METHODS: &[(&str, &str)] = &[("solver.plan", "API-011"), ("solver.prepare", "API-012"), ("job.submit", "API-013")];
const SOLVER_READS: &[&str] = &["result.open", "solver.latest", "solver.samples", "solver.radiation",
    crate::project::solver_conditions::READ, crate::project::solver_preview::METHOD, crate::project::checkpoint_sources::METHOD];
const NETWORK_READS: &[&str] = &["network.library", "network.quantity", "network.preview", "network.get", "network.diagnostics",
    "network.assessment", "network.assessment.points", "network.export", "network.compare"];
const RESULT_READS: &[&str] = &["result.revisions", "result.sources", "result.describe", "result.page", "result.marker", "result.smith", "result.compare",
    "result.conditions", "result.export", "result.metrics", "result.radiation", "result.field.describe", "result.field.page", "result.field.flux",
    crate::project::solver_evidence::METHOD, crate::project::project_activity::METHOD,
    crate::project::field_refinement::METHOD];
const STUDY_READS: &[&str] = &["study.context", "study.list", "study.get", "study.sample_comparison"];
const SWEEP_READS: &[&str] = &["sweep.context", "sweep.quantity", "sweep.preview", "sweep.list", "sweep.get",
    "sweep.progress", "sweep.page", "sweep.recipe", "sweep.replay_preview", "sweep.result", "sweep.export", "sweep.rank",
    "sweep.refine_preview"];
const SWEEP_MUTATIONS: &[&str] = &["sweep.create", "sweep.start", "sweep.cancel", "sweep.resume"];
const SWEEP_SELECTION_READS: &[&str] = &["sweep.selection.context", "sweep.selection.preview"];
const SWEEP_SELECTION_WORKSPACE: &[&str] = &["sweep.selection.apply", "sweep.selection.receipt"];
const MEASUREMENT_READS: &[&str] = &["measurement.context", "measurement.history", "measurement.get", "measurement.attachment.read",
    "measurement.quantity", "measurement.receipt", "measurement.preview", "measurement.compare", "measurement.conditions"];
const MEASUREMENT_MUTATIONS: &[&str] = &["measurement.attachment.add", "measurement.apply", "measurement.align"];
const STUDY_MUTATIONS: &[&str] = &["study.create", "study.create_field", "study.start", "study.resume", "study.cancel"];

/// @brief 표준 입출력 연결의 공개 메시지 종류다.
#[derive(Clone, Copy, PartialEq)]
pub enum Transport
{
    JsonRpc,
    Mcp,
}

/// @brief 프로젝트 기록자와 연결별 MCP 초기화 상태를 관리한다.
pub struct Session
{
    authority: Authority,
    transport: Transport,
    negotiated: bool,
    initialized: bool,
    catalog: Catalog,
    cad_worker: Option<PathBuf>,
    openems: Option<PathBuf>,
    step_previews: physical::StepPreviews,
}

enum Authority
{
    Project(Project),
    Workspace { workspace:Workspace, active:Option<Project>, background:BTreeMap<PathBuf, Project> },
}

impl Session
{
    /// @brief 이미 연 프로젝트에 접속한다.
    pub fn new(project: Project, transport: Transport) -> Self
    {
        Self { authority:Authority::Project(project), transport, negotiated:false, initialized:false,
            catalog:Catalog::new(None), cad_worker:None, openems:None, step_previews:physical::StepPreviews::default() }
    }

    /// @brief 프로젝트 수신과 복원에 사용하는 작업 영역의 표준 입출력 연결을 연다.
    pub fn new_workspace(workspace: &std::path::Path, transport: Transport) -> crate::Result<Self>
    {
        Ok(Self { authority:Authority::Workspace { workspace:Workspace::open(workspace)?, active:None, background:BTreeMap::new() },
            transport, negotiated:false, initialized:false, catalog:Catalog::new(None), cad_worker:None, openems:None,
            step_previews:physical::StepPreviews::default() })
    }

    fn project(&self) -> &Project
    {
        match &self.authority
        {
            Authority::Project(project) | Authority::Workspace {active:Some(project), ..} => project,
            Authority::Workspace {active:None, ..} => unreachable!("호출할 작업 영역 프로젝트를 먼저 찾아야 합니다."),
        }
    }

    fn project_mut(&mut self) -> &mut Project
    {
        match &mut self.authority
        {
            Authority::Project(project) | Authority::Workspace {active:Some(project), ..} => project,
            Authority::Workspace {active:None, ..} => unreachable!("호출할 작업 영역 프로젝트를 먼저 찾아야 합니다."),
        }
    }

    /// @brief 서버 실행 설정에 있는 기존 카탈로그 인덱스를 읽기 전용으로 연결한다.
    pub fn with_catalog(mut self, path: &std::path::Path) -> Self
    {
        self.catalog = Catalog::new(Some(path));
        self
    }

    /// @brief 호스트가 허용한 네이티브 CAD 작업자를 공개 작업에 연결한다.
    pub fn with_cad_worker(mut self, worker: &Path) -> Self
    {
        self.cad_worker = Some(worker.to_owned());
        self
    }

    /// @brief 호스트가 지정한 네이티브 openEMS 런타임을 연결한다.
    pub fn with_openems(mut self, executable: &Path) -> Self
    {
        self.openems = Some(executable.to_owned());
        self
    }

    /// @brief 크기를 제한한 UTF-8 NDJSON을 읽고 응답만 표준 출력으로 보낸다.
    pub fn serve(&mut self, source: impl BufRead + Send + 'static, mut sink: impl Write) -> io::Result<bool>
    {
        self.drive_jobs()?;
        let (sender, input) = mpsc::sync_channel(1);
        std::thread::Builder::new().name("tracewave-stdio".to_owned()).spawn(move || read_frames(source, sender))?;
        loop
        {
            let incoming = if self.worker_work_pending()
            {
                match input.recv_timeout(Duration::from_millis(20))
                {
                    Ok(frame) => Some(frame),
                    Err(mpsc::RecvTimeoutError::Timeout) =>
                    {
                        self.drive_jobs()?;
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => None,
                }
            }
            else
            {
                input.recv().ok()
            };
            let frame = match incoming
            {
                Some(Ok(Some(frame))) => frame,
                Some(Err(error)) =>
                {
                    self.stop_workers()?;
                    return Err(error);
                }
                _ =>
                {
                    self.stop_workers()?;
                    return Ok(true);
                }
            };
            let oversized = frame.len() > MAX_FRAME;
            if let Some(response) = self.frame(&frame, OffsetDateTime::now_utc().unix_timestamp())
            {
                let mut encoded = serde_json::to_vec(&response)?;
                if encoded.len() > MAX_FRAME
                {
                    encoded = serde_json::to_vec(&fault(Value::Null, 1002, "Response frame limit exceeded", Some("E_RESOURCE")))?;
                }
                sink.write_all(&encoded)?;
                sink.write_all(b"\n")?;
                sink.flush()?;
            }
            if oversized
            {
                self.stop_workers()?;
                return Ok(false);
            }
            self.drive_jobs()?;
        }
    }

    fn worker_work_pending(&self) -> bool
    {
        match &self.authority
        {
            Authority::Project(project) => project_has_worker(project),
            Authority::Workspace {active, background, ..} =>
                active.as_ref().is_some_and(project_has_worker) || !background.is_empty(),
        }
    }

    fn drive_jobs(&mut self) -> io::Result<()>
    {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        if let Authority::Workspace {workspace, background, ..} = &mut self.authority
        {
            workspace.run_pending(now).map_err(io::Error::other)?;
            for project in background.values_mut()
            {
                project.run_pending(now).map_err(io::Error::other)?;
                project.tick_cad(self.cad_worker.as_deref(), now).map_err(io::Error::other)?;
                project.tick_solver(self.openems.as_deref(), now).map_err(io::Error::other)?;
                project.tick_large_results(now).map_err(io::Error::other)?;
                project.tick_study(self.openems.as_deref(), now).map_err(io::Error::other)?;
                project.tick_design_sweep(self.openems.as_deref(),now).map_err(io::Error::other)?;
            }
            background.retain(|_, project| project_has_worker(project));
        }
        if let Authority::Project(project) | Authority::Workspace {active:Some(project), ..} = &mut self.authority
        {
            project.run_pending(now).map_err(io::Error::other)?;
            project.tick_cad(self.cad_worker.as_deref(), now).map_err(io::Error::other)?;
            project.tick_solver(self.openems.as_deref(), now).map_err(io::Error::other)?;
            project.tick_large_results(now).map_err(io::Error::other)?;
            project.tick_study(self.openems.as_deref(), now).map_err(io::Error::other)?;
            project.tick_design_sweep(self.openems.as_deref(),now).map_err(io::Error::other)?;
        }
        Ok(())
    }

    fn stop_workers(&mut self) -> io::Result<()>
    {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        if let Authority::Workspace {background, ..} = &mut self.authority
        {
            for project in background.values_mut()
            {
                project.stop_cad(now).map_err(io::Error::other)?;
                project.stop_solver(now).map_err(io::Error::other)?;
                project.stop_large_results(now).map_err(io::Error::other)?;
                project.park_studies(now).map_err(io::Error::other)?;
                project.park_design_sweeps(now).map_err(io::Error::other)?;
            }
        }
        if let Authority::Project(project) | Authority::Workspace {active:Some(project), ..} = &mut self.authority
        {
            project.stop_cad(now).map_err(io::Error::other)?;
            project.stop_solver(now).map_err(io::Error::other)?;
            project.stop_large_results(now).map_err(io::Error::other)?;
            project.park_studies(now).map_err(io::Error::other)?;
            project.park_design_sweeps(now).map_err(io::Error::other)?;
        }
        Ok(())
    }

    fn frame(&mut self, raw: &[u8], now: i64) -> Option<Value>
    {
        if raw.len() > MAX_FRAME
        {
            return Some(fault(Value::Null, 1002, "Frame limit exceeded", Some("E_RESOURCE")));
        }
        let Ok(WireValue(message)) = serde_json::from_slice::<WireValue>(raw) else
        {
            return Some(fault(Value::Null, -32700, "Parse error", None));
        };
        if !bounded_frame(&message, self.transport)
        {
            return Some(fault(Value::Null, 1003, "Input limits or numeric rules violated", Some("E_SCHEMA")));
        }
        if self.transport == Transport::JsonRpc
        {
            if let Some(batch) = message.as_array()
            {
                if batch.is_empty()
                {
                    return Some(fault(Value::Null, -32600, "Invalid Request", None));
                }
                if batch.len() > MAX_BATCH
                {
                    return Some(fault(Value::Null, 1002, "Batch limit exceeded", Some("E_RESOURCE")));
                }
                if batch.iter().any(|call| call["method"].as_str().is_some_and(is_mutation))
                {
                    return Some(fault(Value::Null, 1008, "Mutating batch is not supported", Some("E_UNSUPPORTED")));
                }
                let responses: Vec<_> = batch.iter().filter_map(|call| self.dispatch(call, now)).collect();
                return (!responses.is_empty()).then_some(Value::Array(responses));
            }
        }
        self.dispatch(&message, now)
    }

    fn dispatch(&mut self, request: &Value, now: i64) -> Option<Value>
    {
        let id = request["id"].clone();
        let method = request["method"].as_str();
        if request["jsonrpc"] != "2.0" || method.is_none()
            || !(id.is_null() || id.is_string() || id.is_number())
        {
            return Some(fault(Value::Null, -32600, "Invalid Request", None));
        }
        let method = method.expect("요청 메서드를 검사했습니다.");
        if request.get("id").is_none()
        {
            if self.transport == Transport::Mcp && self.negotiated && method == "notifications/initialized"
            {
                self.initialized = true;
            }
            return None;
        }
        let fallback = json!({});
        let params = request.get("params").unwrap_or(&fallback);
        if self.transport == Transport::Mcp
        {
            return Some(self.mcp(id, method, params, now));
        }
        Some(self.rpc(id, method, params, now))
    }

    fn workspace_sweep_selection(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let Authority::Workspace {workspace,active,background} = &mut self.authority else
        {
            return Err(Error::Unsupported("후보 채택 사본의 게시와 영수증에는 작업 영역 연결이 필요합니다."));
        };
        let context = &params["context"];
        if !fields(context,&["project_id"])
        {
            return Err(Error::Schema("후보 채택의 원본 프로젝트 ID가 필요합니다."));
        }
        let source = identity(&context["project_id"])?;
        let data = &params["input"];
        if method == "sweep.selection.receipt"
        {
            if !fields(params,&["contract_version","context","input"]) || !fields(data,&["request_key","request_key_epoch"])
            {
                return Err(Error::Schema("후보 채택 영수증의 요청 키와 발급 epoch가 필요합니다."));
            }
            if params["contract_version"] != VERSION
            {
                return Err(Error::Version("지원하지 않는 공개 API 버전입니다."));
            }
            return workspace.sweep_selection_receipt(source,identity(&data["request_key_epoch"])?,request_key(&data["request_key"])?,now);
        }
        let (key,epoch) = mutation_identity(params)?;
        crate::project::validate_selection(data,true)?;
        let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
        select_workspace_project(workspace,active,background,method,params,now)?;
        let source = active.as_ref().ok_or(Error::Integrity("선택한 원본 프로젝트를 작업 영역에서 열 수 없습니다."))?;
        workspace.apply_sweep_selection(source,data,epoch,key,digest,now)
    }

    fn rpc(&mut self, id: Value, method: &str, params: &Value, now: i64) -> Value
    {
        if SWEEP_SELECTION_WORKSPACE.contains(&method)
        {
            return domain_result(id,self.workspace_sweep_selection(method,params,now));
        }
        if let Authority::Workspace {workspace, active, background} = &mut self.authority
        {
            if method == "capabilities.get" || ARCHIVE_RECEIVE_METHODS.contains(&method)
            {
                return domain_result(id, receive_archive(workspace, method, params, now,
                    self.cad_worker.is_some(), self.openems.is_some()));
            }
            if method == "project.open" && params["input"]["open_mode"] == "create"
            {
                return domain_result(id, create_workspace_project(workspace, params, now));
            }
            if matches!(method, "job.status" | "job.cancel")
                && identity(&params["input"]["job_id"]).is_ok_and(|job| workspace.has_job(job))
            {
                let result = if method == "job.status"
                {
                    status_input(params).and_then(|(job, cursor)| workspace.job_status(job, cursor))
                }
                else
                {
                    cancellation_input(params).and_then(|input| {
                        workspace.cancel_job(input.epoch, input.key, input.digest, input.job_id, input.reason, now)
                    })
                };
                return domain_result(id, result);
            }
            if method_requires_project(method)
            {
                if let Err(error) = select_workspace_project(workspace, active, background, method, params, now)
                {
                    return domain_fault(id, error);
                }
            }
        }
        if method == "capabilities.get"
        {
            if !fields(params, &["contract_version", "context", "input"])
                || !empty(&params["context"]) || !empty(&params["input"])
            {
                return fault(id, -32602, "Expected contract_version, context and input", None);
            }
            if params["contract_version"] != VERSION
            {
                return fault(id, 1001, "Unsupported contract version", Some("E_VERSION"));
            }
            return match self.capabilities(now)
            {
                Ok(result) => success(id, result),
                Err(error) => domain_fault(id, error),
            };
        }
        if method == "job.status"
        {
            return match self.job_status(params)
            {
                Ok(result) => success(id, result),
                Err(error) => domain_fault(id, error),
            };
        }
        if method == "cad.latest"
        {
            return domain_result(id, self.latest_cad(params));
        }
        if method == "physical.step.preview"
        {
            return domain_result(id, self.physical_step_preview(params));
        }
        if method == "physical.setup.get"
        {
            return domain_result(id, self.physical_setup_get(params));
        }
        if crate::project::large_results::READS.contains(&method) || SOLVER_READS.contains(&method)
            || RESULT_READS.contains(&method) || MEASUREMENT_READS.contains(&method)
            || NETWORK_READS.contains(&method) || SWEEP_READS.contains(&method) || SWEEP_SELECTION_READS.contains(&method)
        {
            return domain_result(id, self.solver_view(method, params, now));
        }
        if matches!(method, "canvas.get" | "canvas.page" | "editor.get" | "editor.page"
            | crate::project::DESIGN_RULES_GET | crate::project::DESIGN_RULES_CHECK | crate::project::project_evidence::METHOD | crate::project::route::REVIEW)
            || crate::project::target_editor::READS.contains(&method)
        {
            return domain_result(id, self.edit_view_query(method, params));
        }
        if method == crate::project::target_editor::APPLY
        {
            return domain_result(id,self.target_editor_apply(params,now));
        }
        if RF_VALIDATION_READS.contains(&method) || RF_VALIDATION_MUTATIONS.contains(&method)
        {
            return domain_result(id, self.rf_validation_request(method, params, now));
        }
        if STUDY_READS.contains(&method) || STUDY_MUTATIONS.contains(&method)
        {
            return domain_result(id, self.study_request(method, params, now));
        }
        if SWEEP_MUTATIONS.contains(&method)
        {
            return domain_result(id, self.sweep_mutation(method, params, now));
        }
        if CATALOG_METHODS.contains(&method)
        {
            return match self.catalog_query(method, params)
            {
                Ok(result) => success(id, result),
                Err(error) => domain_fault(id, error),
            };
        }
        if crate::project::template::METHODS.contains(&method)
        {
            return domain_result(id,self.template_query(method,params));
        }
        if PCB_SELECTION_METHODS.contains(&method)
        {
            return match self.pcb_selection_query(method, params)
            {
                Ok(result) => success(id, result),
                Err(error) => domain_fault(id, error),
            };
        }
        if ARCHIVE_METHODS.contains(&method)
        {
            return match self.archive_export(method, params, now)
            {
                Ok(result) => success(id, result),
                Err(error) => domain_fault(id, error),
            };
        }
        if HANDOFF_METHODS.contains(&method)
        {
            return domain_result(id,self.handoff_request(method,params,now));
        }
        if precision::READS.contains(&method) || method == crate::project::precision::APPLY
            || crate::project::sketch::READS.contains(&method) || method == crate::project::sketch::APPLY
            || crate::project::smart::READS.contains(&method) || method == crate::project::smart::APPLY
        {
            return domain_result(id,self.precision_request(method,params,now));
        }
        if pcb_features::READS.contains(&method) || method == crate::project::pcb_features::APPLY
        {
            return domain_result(id,self.pcb_features_request(method,params,now));
        }
        if pcb_import::READS.contains(&method) || pcb_import::MUTATIONS.contains(&method)
        {
            return domain_result(id,self.pcb_import_request(method,params,now));
        }
        if EXPORT_READS.contains(&method) || method == EVIDENCE_METHOD
        {
            return domain_result(id,self.output_view(method,params,now));
        }
        if !is_project_mutation(method)
        {
            return fault(id, -32601, "Method not found", None);
        }
        let result = if method == "job.cancel"
        {
            self.cancel_job(params, now)
        }
        else if method == "measurement.attachment.add"
        {
            self.measurement_attachment_add(params, now)
        }
        else if method == "export.verify"
        {
            self.start_cad_verification(params,now)
        }
        else if cad_request(method)
        {
            self.start_cad(method, params, now)
        }
        else if solver_request(method)
        {
            self.start_solver(method, params, now)
        }
        else if crate::project::large_results::MUTATIONS.contains(&method)
        {
            self.start_large_result(method, params, now)
        }
        else if is_file_job(method)
        {
            self.start_job(method, params, now)
        }
        else
        {
            self.edit(method, params, now)
        };
        match result
        {
            Ok(result) => success(id, result),
            Err(error) => domain_fault(id, error),
        }
    }

    fn capabilities(&mut self, now: i64) -> crate::Result<Value>
    {
        let epoch = self.project_mut().issue_epoch(now)?;
        Ok(json!({
            "contract_version": VERSION, "service_version": env!("CARGO_PKG_VERSION"),
            "profile": "rfad.native-projects/0.1", "project_id": self.project().id(),
            "project_path": self.project().api_path()?,
            "runtime": {"os": std::env::consts::OS, "core": "rust"},
            "methods": project_methods(), "tested_envelopes": [],
            "cad_profile":{"profile":CAD_PROFILE,"runtime_configured":self.cad_worker.is_some()},
            "drawing_profile":{"profile":crate::project::DRAWING_PROFILE,"preview":true,"build_formats":crate::project::DRAWING_BUILD_FORMATS},
            "handoff_profile":handoff::capabilities(),
            "pcb_import_profile":crate::project::pcb_import_capabilities(),
            "pcb_features_profile":crate::project::pcb_features::capabilities(),
            "precision_profile":crate::project::precision::capabilities(),
            "canvas_profile":crate::project::canvas_edit::capabilities(),
            "template_profile":crate::project::template::capabilities(),
            "edit_view_transport":{"profile":crate::project::EDIT_VIEW_TRANSPORT,"max_dto_bytes":crate::project::EDIT_VIEW_BYTES},
            "edit_view_pages":{"profile":crate::project::CANVAS_PAGE_PROFILE,"max_dto_bytes":crate::project::EDIT_VIEW_BYTES,
                "max_rows":crate::project::PAGE_ROWS},
            "solver_profile":solver_capabilities(self.openems.is_some()),
            "features": [{"name":"project.persistence","status":"implemented","evidence":[]}],
            "project_profile": {"canvas_operations": ["translate"],"commands":project_commands(),"scope":"one open project"},
            "idempotency_policy": {
                "status": "implemented", "mutations_enabled": true, "request_key_epoch": epoch.id,
                "epoch_expires_at": epoch.expires_at, "receipt_retention_seconds": RETENTION_SECONDS,
                "authority": "workspace_journal", "max_receipts": MAX_RECEIPTS
            },
            "transport": {
                "framing": "ndjson", "encoding": "utf-8", "max_frame_bytes": MAX_FRAME,
                "max_batch_items": MAX_BATCH, "max_string_bytes": MAX_STRING, "max_depth": MAX_DEPTH,
                "stdout": "protocol_only", "bulk_artifacts": false,
            },
        }))
    }

    fn edit(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key, epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("이 연결에서 연 프로젝트 ID가 필요합니다."));
        }
        let edit = match method
        {
            APPLY_COMMAND =>
            {
                if !fields(data,&["expected_revision","command_id","type","payload"])
                {
                    return Err(Error::Schema("프로젝트 명령에 기준 개정, 명령 ID, 유형과 본문이 필요합니다."));
                }
                let kind = data["type"].as_str().ok_or(Error::Schema("프로젝트 명령의 type은 문자열이어야 합니다."))?;
                if let Some(kind) = crate::project::MetadataKind::parse(kind)
                {
                    PublicEdit::Metadata {kind,payload:data["payload"].clone()}
                }
                else if let Some(kind) = crate::project::ParameterKind::parse(kind)
                {
                    PublicEdit::Parameter {kind,payload:data["payload"].clone()}
                }
                else if let Some(kind) = crate::project::DesignKind::parse(kind)
                {
                    PublicEdit::Design {kind,payload:data["payload"].clone()}
                }
                else if kind == ANNOTATION_COMMAND
                {
                    if !fields(&data["payload"],&["recipe"])
                    {
                        return Err(Error::Schema("도면 치수 명령에는 recipe 필드가 필요합니다."));
                    }
                    PublicEdit::DrawingAnnotations {recipe:data["payload"]["recipe"].clone()}
                }
                else
                {
                    return Err(Error::Unsupported("지원하지 않는 프로젝트 명령입니다."));
                }
            }
            "measurement.apply" | "measurement.align" =>
            {
                if !fields(data, &["expected_revision","draft_time_utc","operation","parameters","command_id","review_hash"])
                {
                    return Err(Error::Schema("측정 적용에 기준 개정, 검토 해시와 명령이 필요합니다."));
                }
                archive_digest(&data["review_hash"])?;
                measurement_review_input(data)?;
                if method == "measurement.align" && data["operation"] != "align"
                {
                    return Err(Error::Schema("measurement.align에는 명시 정렬 작업만 사용할 수 있습니다."));
                }
                PublicEdit::Measurement {input:data.clone()}
            }
            "network.apply" =>
            {
                if !fields(data, &["expected_revision","operation","parameters","command_id","review_hash"])
                {
                    return Err(Error::Schema("복소 자료 적용에 검토 해시, 기준 개정과 명령이 필요합니다."));
                }
                if !data["review_hash"].as_str().is_some_and(valid_digest)
                {
                    return Err(Error::Integrity("정규 SHA256이 필요합니다."));
                }
                PublicEdit::NetworkEdit {input:data.clone()}
            }
            crate::project::template::APPLY =>
            {
                template_candidate_input(data,true)?;
                PublicEdit::TemplateApply {input:data.clone()}
            }
            "pcb.selection.apply" =>
            {
                if !fields(data, &["expected_revision", "selection_id", "specification", "command_id", "preview_hash"])
                {
                    return Err(Error::Schema("PCB 후보 적용에 검토 해시, 기준 개정과 명령이 필요합니다."));
                }
                let selection_id = identity(&data["selection_id"])?;
                let preview_hash = data["preview_hash"].as_str().filter(|value| valid_digest(value))
                    .ok_or(Error::Schema("PCB 후보의 검토 SHA-256이 필요합니다."))?;
                PublicEdit::PcbSelection {input:json!({"expected_revision":data["expected_revision"],"selection_id":selection_id,
                    "specification":data["specification"]}),preview_hash:preview_hash.to_owned(),catalog:self.catalog.clone()}
            }
            "physical.setup.apply" =>
            {
                if !fields(data, &["expected_revision", "command_id", "section", "record_id",
                    "operation", "changes", "reason", "step_token"])
                {
                    return Err(Error::Schema("물리 구성 편집의 공개 입력 필드가 다릅니다."));
                }
                PublicEdit::PhysicalSetup {input: data.clone(), cad: self.physical_step_admission(data)?}
            }
            crate::project::solver_conditions::SAVE =>
            {
                if !fields(data, &["expected_revision", "command_id", "name", "settings"])
                {
                    return Err(Error::Schema("해석 조건에 기준 개정, 명령 ID, 이름과 설정이 필요합니다."));
                }
                PublicEdit::SolverConditions {input:data.clone()}
            }
            crate::project::DESIGN_RULES_APPLY =>
            {
                if !fields(data, &["expected_revision", "command_id", "selection", "operation", "values", "reason"])
                {
                    return Err(Error::Schema("설계 규칙에 기준 개정, 변경 명령과 사유가 필요합니다."));
                }
                PublicEdit::DesignRulesEditor {input: data.clone()}
            }
            EDITOR_APPLY =>
            {
                if !fields(data, &["expected_revision", "command_id", "selection", "values"])
                {
                    return Err(Error::Schema("속성 편집의 기준 개정, 명령 ID, 선택과 변경값이 필요합니다."));
                }
                PublicEdit::Editor {selection: data["selection"].clone(), values: data["values"].clone()}
            }
            "canvas.apply" =>
            {
                if !fields(data, &["expected_revision", "command_id", "operation", "values"])
                {
                    return Err(Error::Schema("2D 편집의 입력 필드가 올바르지 않습니다."));
                }
                let values = &data["values"];
                match data["operation"].as_str()
                {
                    Some("create_route") => PublicEdit::Route {values:values.clone()},
                    Some("translate") =>
                    {
                        if !fields(values, &["id", "dx_mm", "dy_mm"])
                        {
                            return Err(Error::Schema("평행 이동에 대상과 mm 이동량이 필요합니다."));
                        }
                        PublicEdit::Move {
                            geometry_id: identity(&values["id"])?,
                            dx_mm: length(&values["dx_mm"])?,
                            dy_mm: length(&values["dy_mm"])?,
                        }
                    }
                    Some(operation) if crate::project::canvas_edit::OPERATIONS.contains(&operation) =>
                        PublicEdit::Canvas {operation:operation.to_owned(),values:values.clone()},
                    _ => return Err(Error::Unsupported("지원하지 않는 2D 편집 작업입니다.").at_field("operation")),
                }
            }
            _ =>
            {
                if !fields(data, &["expected_revision", "command_id"])
                {
                    return Err(Error::Schema("이력 편집의 입력 필드가 올바르지 않습니다."));
                }
                let direction = if method == "project.undo" { Direction::Undo } else { Direction::Redo };
                PublicEdit::History(direction)
            }
        };
        let (receipt, history) = self.project_mut().public_edit(PublicRequest {
            epoch,
            key: key.to_owned(),
            digest: canonical_hash(&json!({"method": method, "context": context, "input": data}))?,
            command: identity(&data["command_id"])?,
            expected: identity(&data["expected_revision"])?,
            edit,
        }, now)?;
        if matches!(method, "measurement.apply" | "measurement.align")
        {
            return self.project().committed_measurement_record(epoch, key);
        }
        if method == crate::project::template::APPLY
        {
            return self.project().committed_template(epoch,key);
        }
        let invalidation = receipt.invalidation_set.as_ref().map_or_else(
            || json!(["revision", "geometry", "physics", "network", "metrics", "assessment", "exports"]),
            |scopes| json!(scopes),
        );
        let mut response = json!({
            "project_id": receipt.project_id, "new_revision": receipt.new_revision,
            "revision_hash": receipt.revision_hash, "changed_ids": receipt.changed_ids,
            "invalidation_set": invalidation,
            "history": history,
        });
        if method == APPLY_COMMAND && data["type"].as_str().and_then(crate::project::MetadataKind::parse).is_some()
            && let Some(migration) = self.project().committed_metadata_migration(epoch,key)?
        {
            response["schema_migration"] = migration;
        }
        if method == APPLY_COMMAND && data["type"].as_str().and_then(crate::project::ParameterKind::parse).is_some()
            && let Some(migration) = self.project().committed_parameter_migration(epoch,key)?
        {
            response["schema_migration"] = migration;
        }
        if method == APPLY_COMMAND && data["type"].as_str().and_then(crate::project::DesignKind::parse).is_some()
            && let Some(migration) = self.project().committed_design_migration(epoch,key)?
        {
            response["schema_migration"] = migration;
        }
        if method == EDITOR_APPLY && let Some(migration) = self.project().committed_editor_migration(epoch, key)?
        {
            response["schema_migration"] = migration;
        }
        if method == crate::project::DESIGN_RULES_APPLY
        {
            let (selection, migration) = self.project().committed_rule_selection(epoch, key)?;
            response["selection"] = selection;
            if let Some(migration) = migration
            {
                response["schema_migration"] = migration;
            }
        }
        if (method == crate::project::solver_conditions::SAVE || method == "canvas.apply" && data["operation"] != "translate")
            && let Some(migration) = self.project().committed_design_migration(epoch,key)?
        {
            response["schema_migration"] = migration;
        }
        if method == "pcb.selection.apply"
        {
            response["selection_id"] = data["selection_id"].clone();
            response["preview_hash"] = data["preview_hash"].clone();
        }
        if method == "network.apply"
        {
            response["record_id"] = json!(self.project().committed_network_record(epoch, key)?);
            response["operation"] = data["operation"].clone();
            response["review_hash"] = data["review_hash"].clone();
        }
        if method == "physical.setup.apply"
        {
            response["record_id"] = if data["operation"] == "remove"
            {
                Value::Null
            }
            else
            {
                json!(receipt.changed_ids.first())
            };
        }
        Ok(response)
    }

    /// @brief 현재 개정의 편집기 표시와 페이지 범위를 공통 전송으로 조회한다.
    fn target_editor_apply(&mut self, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Conflict("연결된 프로젝트의 목표 편집 원본을 사용하십시오."));
        }
        let (key,epoch) = mutation_identity(params)?;
        let input = &params["input"];
        let digest = canonical_hash(&json!({"method":crate::project::target_editor::APPLY,"context":context,"input":input}))?;
        self.project_mut().public_target_editor_apply(epoch,key,digest,input,now)
    }

    fn edit_view_query(&self, method: &str, params: &Value) -> crate::Result<Value>
    {
        if !fields(params, &["contract_version", "context", "input"])
        {
            return Err(Error::Schema("2D 조회에는 계약, 프로젝트 및 입력이 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 API 버전입니다."));
        }
        let context = &params["context"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("연결된 프로젝트 ID를 사용하십시오."));
        }
        let data = &params["input"];
        if method == crate::project::project_evidence::METHOD
        {
            if !keys_allowed(data, &["expected_revision", "target_id"])
            {
                return Err(Error::Schema("프로젝트 출처에는 기준 개정과 선택한 목표 ID만 사용할 수 있습니다."));
            }
            let expected = identity(&data["expected_revision"])?;
            let target = data.get("target_id").map(identity).transpose()?;
            return self.project().project_evidence(expected,target);
        }
        if method == crate::project::DESIGN_RULES_GET
        {
            if !fields(data, &["expected_revision", "selection"])
            {
                return Err(Error::Schema("규칙 조회에는 기준 개정과 선택이 필요합니다."));
            }
            return self.project().public_design_rules(identity(&data["expected_revision"])?, &data["selection"]);
        }
        if method == crate::project::DESIGN_RULES_CHECK
        {
            if !fields(data, &["expected_revision", "inclusion", "target_ids", "manufacturing_profile_id"])
            {
                return Err(Error::Schema("규칙 검사에는 기준 개정, 포함 범위, 목표와 제조 규칙 선택이 필요합니다."));
            }
            if !data["target_ids"].is_null()
            {
                let targets = data["target_ids"].as_array().filter(|targets| targets.len() <= 32)
                    .ok_or(Error::Resource("검사 목표는 최대 32개입니다."))?;
                for target in targets
                {
                    identity(target)?;
                }
            }
            if !data["manufacturing_profile_id"].is_null()
            {
                identity(&data["manufacturing_profile_id"])?;
            }
            return self.project().public_rule_check(identity(&data["expected_revision"])?, data);
        }
        if method == "editor.page"
        {
            if !keys_allowed(data, &["expected_revision", "offset", "selection", "include_items"])
            {
                return Err(Error::Schema("편집 표시의 기준 개정과 페이지 위치가 필요합니다."));
            }
            let offset = data["offset"].as_u64().and_then(|offset| usize::try_from(offset).ok())
                .ok_or(Error::Schema("편집 표시에는 0 이상의 페이지 위치가 필요합니다."))?;
            let include_items = data.get("include_items").map_or(Some(true), Value::as_bool)
                .ok_or(Error::Schema("목록 포함 여부는 boolean이어야 합니다."))?;
            return self.project().public_editor(identity(&data["expected_revision"])?, &data["selection"], true, Some((offset, include_items)));
        }
        if crate::project::target_editor::READS.contains(&method)
        {
            return self.project().public_target_editor_read(method,data);
        }
        if method == crate::project::route::REVIEW
        {
            return self.project().public_route_review(data);
        }
        if method == "canvas.page"
        {
            if !fields(data, &["expected_revision", "offset"])
            {
                return Err(Error::Schema("편집 표시의 기준 개정과 페이지 위치가 필요합니다."));
            }
            let offset = data["offset"].as_u64().and_then(|offset| usize::try_from(offset).ok())
                .ok_or(Error::Schema("편집 표시에는 0 이상의 페이지 위치가 필요합니다."))?;
            return self.project().public_canvas(identity(&data["expected_revision"])?, true, Some(offset));
        }
        let allowed: &[_] = if method == "editor.get" { &["expected_revision", "display_profile", "selection"] }
            else { &["expected_revision", "display_profile"] };
        if !keys_allowed(data, allowed) || data.get("expected_revision").is_none()
        {
            return Err(Error::Schema("2D 조회의 기준 개정이 필요합니다."));
        }
        let extended = data.get("display_profile").is_some();
        if extended && data["display_profile"] != crate::project::EDIT_VIEW_TRANSPORT
        {
            return Err(Error::Version("지원하지 않는 편집 조회 전송 프로필입니다.").at_field("display_profile"));
        }
        let expected = identity(&data["expected_revision"])?;
        if method == "editor.get"
        {
            return self.project().public_editor(expected, &data["selection"], extended, None);
        }
        self.project().public_canvas(expected, extended, None)
    }

    fn template_query(&self, method: &str, params: &Value) -> crate::Result<Value>
    {
        use crate::project::template;
        if !fields(params,&["contract_version","context","input"])
        {
            return Err(Error::Schema("템플릿 조회의 요청 필드를 확인하십시오."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 API 버전입니다."));
        }
        let context = &params["context"];
        let data = &params["input"];
        if method == "template.list" && empty(context) && empty(data)
        {
            return Ok(template::list());
        }
        if method == "template.get" && empty(context) && fields(data,&["template_id","version"])
        {
            return template::get(&data["template_id"],&data["version"]);
        }
        if !matches!(method, "template.synthesize" | "template.context" | "template.layout_candidates")
            || !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("템플릿 조회의 프로젝트 및 입력 필드를 확인하십시오."));
        }
        if method == "template.context"
        {
            if !fields(data, &["expected_revision"])
            {
                return Err(Error::Schema("템플릿 문맥에는 현재 개정 식별자가 필요합니다."));
            }
            return self.project().template_context(identity(&data["expected_revision"])?);
        }
        if method == "template.layout_candidates"
        {
            return self.project().template_layouts(data);
        }
        let (expected,instance) = template_candidate_input(data,false)?;
        self.project().template_candidate(expected,instance,data)
    }

    fn start_job(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key, epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let data = &params["input"];
        let (expected, operation) = if method == "project.open"
        {
            if !empty(context) || !keys_allowed(data, &["open_mode", "path", "result_mode"])
                || data["path"].as_str() != Some(self.project().api_path()?.as_str())
            {
                return Err(Error::Schema("이 세션에 연결한 프로젝트 경로가 필요합니다."));
            }
            if !matches!(data["open_mode"].as_str(), Some("open" | "recover"))
            {
                return Err(Error::Unsupported("연결된 프로젝트의 열기와 복구를 지원합니다."));
            }
            let summary = data.get("result_mode").is_some();
            if summary && data["result_mode"] != "summary"
            {
                return Err(Error::Unsupported("열기 결과 형식은 summary를 지정하거나 생략하십시오."));
            }
            (None, Operation::Open { summary })
        }
        else
        {
            if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
            {
                return Err(Error::Schema("이 세션에 연결한 프로젝트 ID가 필요합니다."));
            }
            let expected = Some(identity(&data["expected_revision"])?);
            let operation = if method == "project.save"
            {
                if !keys_allowed(data, &["expected_revision", "target"])
                {
                    return Err(Error::Schema("지원하지 않는 저장 입력입니다."));
                }
                if data.get("target").is_some()
                    && data["target"].as_str() != Some(self.project().api_path()?.as_str())
                {
                    return Err(Error::Unsupported("연결된 원래 경로에 저장할 수 있습니다."));
                }
                Operation::Save
            }
            else if method == "design.validate"
            {
                if !fields(data, &["expected_revision", "purpose", "profile"])
                {
                    return Err(Error::Schema("기준 개정과 검증 목적 및 profile을 지정하십시오."));
                }
                if data["profile"] != crate::project::DESIGN_VALIDATION_PROFILE
                {
                    return Err(Error::Unsupported("초기 설계 검증은 rfad.design/0.1의 geometry/step/em 목적을 지원합니다."));
                }
                Operation::DesignValidate { purpose: crate::project::DesignPurpose::parse(&data["purpose"])? }
            }
            else
            {
                if !keys_allowed(data, &["expected_revision", "description"])
                {
                    return Err(Error::Schema("지원하지 않는 스냅샷 입력입니다."));
                }
                let description = data.get("description").map_or(Ok(""), |value| {
                    value.as_str().filter(|description| description.len() <= 4096)
                        .ok_or(Error::Schema("스냅샷 설명은 UTF-8 4096바이트 이내여야 합니다."))
                })?;
                Operation::Snapshot { description: description.to_owned(), snapshot_id: Uuid::new_v4() }
            };
            (expected, operation)
        };
        self.project_mut().admit_job(JobRequest {
            epoch,
            key: key.to_owned(),
            digest: canonical_hash(&json!({"method":method,"context":context,"input":data}))?,
            expected,
            operation,
        }, now)
    }

    fn start_cad(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key, epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let data = &params["input"];
        if matches!(method,"export.preview" | "export.build") && data["profile"] == crate::project::CAM_PROFILE
        {
            let build = method == "export.build";
            let required: &[&str] = if build {&["snapshot","profile","format","options","review_hash"]}
                else if data.get("view_layer_id").is_some() {&["snapshot","profile","format","options","view_layer_id"]}
                else {&["snapshot","profile","format","options"]};
            if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
                || !fields(data,required) || !fields(&data["snapshot"],&["snapshot_id","content_hash"])
                || !fields(&data["options"],&["layer_ids"])
            {
                return Err(Error::Schema("CAM 출력에는 프로젝트, 봉인 스냅샷과 명시한 층 목록이 필요합니다."));
            }
            identity(&data["snapshot"]["snapshot_id"])?;
            if let Some(layer) = data.get("view_layer_id")
            {
                identity(layer)?;
            }
            if data["format"] != crate::project::CAM_FORMAT
            {
                return Err(Error::Unsupported("CAM profile과 파일 형식이 다릅니다."));
            }
            let order = data["options"]["layer_ids"].as_array().filter(|rows| (1..=36).contains(&rows.len()))
                .ok_or(Error::Resource("CAM은 명시한 1~36개 사용 층이 필요합니다."))?;
            let mut unique = std::collections::BTreeSet::new();
            for layer in order
            {
                if !unique.insert(identity(layer)?)
                {
                    return Err(Error::Schema("CAM 출력 층이 중복되었습니다."));
                }
            }
            if build && !data["review_hash"].as_str().is_some_and(valid_digest)
            {
                return Err(Error::Integrity("검토한 CAM 출력의 정규 SHA-256이 필요합니다."));
            }
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
            if let Some(ack) = self.project().replay_job(epoch,key,&digest,now)?
            {
                return Ok(ack);
            }
            let operation = if build
            {
                self.project().check_cam_build(data)?;
                Operation::PcbCamBuild {input:data.clone()}
            }
            else
            {
                Operation::CadPreview {preview:self.project().pcb_cam_preview(data)?}
            };
            return self.project_mut().admit_job(JobRequest {epoch,key:key.to_owned(),digest,expected:None,operation},now);
        }
        if matches!(method,"export.preview" | "export.build")
            && let Some(format) = crate::project::KiCadFormat::from_profile(&data["profile"])
        {
            let build = method == "export.build";
            let required: &[&str] = if build {&["snapshot","profile","format","options","review_hash"]}
                else if data.get("view_layer_id").is_some() {&["snapshot","profile","format","options","view_layer_id"]}
                else {&["snapshot","profile","format","options"]};
            if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
                || !fields(data,required) || !fields(&data["snapshot"],&["snapshot_id","content_hash"])
            {
                return Err(Error::Schema("KiCad 출력에는 프로젝트, 봉인 스냅샷과 명시 옵션이 필요합니다."));
            }
            let options = &data["options"];
            match format
            {
                crate::project::KiCadFormat::Board if !empty(options) =>
                    return Err(Error::Schema("KiCad 보드에 빈 옵션이 필요합니다.")),
                crate::project::KiCadFormat::Footprint =>
                {
                    if !fields(options,&["footprint_id"])
                    {
                        return Err(Error::Schema("정규 풋프린트 식별자 옵션이 필요합니다."));
                    }
                    identity(&options["footprint_id"])?;
                }
                _ => (),
            }
            identity(&data["snapshot"]["snapshot_id"])?;
            if let Some(layer) = data.get("view_layer_id")
            {
                identity(layer)?;
            }
            if data["format"] != format.name()
            {
                return Err(Error::Unsupported("PCB 교환 profile과 파일 형식이 다릅니다."));
            }
            if build && !data["review_hash"].as_str().is_some_and(valid_digest)
            {
                return Err(Error::Integrity("검토한 KiCad 출력의 정규 SHA-256이 필요합니다."));
            }
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
            if let Some(ack) = self.project().replay_job(epoch,key,&digest,now)?
            {
                return Ok(ack);
            }
            let operation = if build
            {
                self.project().check_kicad_build(format,data)?;
                let input = data.clone();
                match format
                {
                    crate::project::KiCadFormat::Board => Operation::PcbBoardBuild {input},
                    crate::project::KiCadFormat::Footprint => Operation::PcbFootprintBuild {input},
                }
            }
            else
            {
                Operation::CadPreview {preview:self.project().kicad_preview(format,data)?}
            };
            return self.project_mut().admit_job(JobRequest {epoch,key:key.to_owned(),digest,expected:None,operation},now);
        }
        if matches!(method,"export.preview" | "export.build") && data["profile"] == crate::project::DRAWING_PROFILE
        {
            let build = method == "export.build";
            let required: &[&str] = if build {&["snapshot","profile","format","options","review_hash"]}
                else {&["snapshot","profile","format","options"]};
            if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
                || !fields(data,required)
                || !fields(&data["snapshot"],&["snapshot_id","content_hash"])
            {
                return Err(Error::Schema("기술 도면에는 프로젝트, 등록한 스냅샷과 명시 도면 옵션이 필요합니다."));
            }
            identity(&data["snapshot"]["snapshot_id"])?;
            if build && !data["review_hash"].as_str().is_some_and(valid_digest)
            {
                return Err(Error::Integrity("검토한 도면의 정규 SHA-256이 필요합니다."));
            }
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
            if let Some(ack) = self.project().replay_job(epoch,key,&digest,now)?
            {
                return Ok(ack);
            }
            let operation = self.project().drawing_operation(data,build)?;
            return self.project_mut().admit_job(JobRequest {
                epoch,key:key.to_owned(),digest,expected:None,operation,
            },now);
        }
        let (purpose, field, format) = if method == "geometry.build"
        {
            (CadPurpose::Geometry,"projection_kind","brep")
        }
        else
        {
            (CadPurpose::Step,"format","step")
        };
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
            || !fields(data, &["snapshot", "profile", field])
            || !fields(&data["snapshot"], &["snapshot_id", "content_hash"])
        {
            return Err(Error::Schema("공개 CAD 작업에 프로젝트와 봉인 스냅샷 참조가 필요합니다."));
        }
        if data["profile"] != CAD_PROFILE || data[field] != format
        {
            return Err(Error::Unsupported("현재 네이티브 CAD 작업은 B-rep 투영과 AP242 STEP 발행을 지원합니다."));
        }
        let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
        if let Some(ack) = self.project().replay_job(epoch, key, &digest, now)?
        {
            return Ok(ack);
        }
        let reference = &data["snapshot"];
        let id = identity(&reference["snapshot_id"])?;
        let content_hash = reference["content_hash"].as_str().filter(|digest| valid_digest(digest))
            .ok_or(Error::Integrity("CAD 스냅샷의 정규 SHA-256이 필요합니다."))?;
        let operation = if method == "export.preview"
        {
            let preview = self.project().cad_preview(id,content_hash,self.cad_worker.is_some())?;
            Operation::CadPreview {preview}
        }
        else
        {
            self.project().cad_output_operation(id,content_hash,purpose,self.available_cad_worker()?)?
        };
        self.project_mut().admit_job(JobRequest {
            epoch, key:key.to_owned(), digest, expected:None, operation,
        }, now)
    }

    /// @brief 파일 경로 대신 소유한 완료 작업과 확인한 매니페스트 해시를 받는다.
    fn start_cad_verification(&mut self, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key,epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
            || !fields(data,&["job_id","manifest_sha256"])
        {
            return Err(Error::Schema("STEP 재수신에는 프로젝트, 완료 작업 ID와 매니페스트 해시가 필요합니다."));
        }
        let original_job_id = identity(&data["job_id"])?;
        let manifest_sha256 = data["manifest_sha256"].as_str().filter(|value| valid_digest(value))
            .ok_or(Error::Integrity("STEP 매니페스트의 정규 SHA-256이 필요합니다."))?;
        let digest = canonical_hash(&json!({"method":"export.verify","context":context,"input":data}))?;
        if let Some(ack) = self.project().replay_job(epoch,key,&digest,now)?
        {
            return Ok(ack);
        }
        let worker = if self.project().is_drawing_output(original_job_id) || self.project().kicad_output_format(original_job_id).is_some()
            || self.project().is_cam_output(original_job_id)
        {
            None
        }
        else
        {
            Some(self.available_cad_worker()?)
        };
        let operation = self.project().output_verification_operation(original_job_id,manifest_sha256,worker)?;
        self.project_mut().admit_job(JobRequest {
            epoch,key:key.to_owned(),digest,expected:None,operation,
        },now)
    }

    fn output_view(&self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let input = &params["input"];
        if !fields(params,&["contract_version","context","input"]) || !fields(context,&["project_id"])
            || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("출력 조회에는 소유 프로젝트 ID와 입력 객체가 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 출력 조회 API 버전입니다."));
        }
        match method
        {
            EVIDENCE_METHOD => self.project().handoff_evidence_query(input),
            "export.context" if keys_allowed(input,&["snapshot_offset","snapshot"]) =>
            {
                if let Some(snapshot) = input.get("snapshot")
                {
                    if !fields(snapshot,&["snapshot_id","content_hash"])
                    {
                        return Err(Error::Schema("출력 조회의 스냅샷 식별자와 해시가 필요합니다."));
                    }
                    identity(&snapshot["snapshot_id"])?;
                }
                self.project().export_context(input,self.cad_worker.is_some())
            }
            "export.list" if keys_allowed(input,&["offset","format"]) => self.project().export_list(input),
            "export.get" if fields(input,&["job_id"]) => self.project().export_get(identity(&input["job_id"])?),
            "export.receipt" if fields(input,&["request_key","request_key_epoch"]) =>
            {
                let epoch = identity(&input["request_key_epoch"])?;
                let key = request_key(&input["request_key"])?;
                let workspace_epoch = match &self.authority
                {
                    Authority::Workspace {workspace,..} =>
                    {
                        let request = external_key(epoch,key)?;
                        if workspace.has_request(request) || workspace.receiver.projects()?.iter().any(|(_,_,project)| {
                            project.project_id != self.project().id() && project.requests.contains(&request)
                        })
                        {
                            return Err(Error::Conflict("다른 작업 영역 기능이나 프로젝트의 출력 요청 키입니다."));
                        }
                        workspace.receiver.epoch(now).map(|epoch| epoch.id)
                    }
                    Authority::Project(_) => None,
                };
                self.project().export_receipt(epoch,key,workspace_epoch,now)
            }
            _ => Err(Error::Schema("출력 조회의 입력 필드가 유효하지 않습니다.")),
        }
    }

    fn available_cad_worker(&self) -> crate::Result<&Path>
    {
        if matches!(&self.authority, Authority::Workspace {background, ..} if background.values().any(Project::has_cad_work))
        {
            return Err(Error::Resource("다른 작업 영역 프로젝트가 CAD 슬롯을 사용 중입니다."));
        }
        self.cad_worker.as_deref().ok_or(Error::Unsupported("호스트가 구성한 OCCT 작업자가 필요합니다."))
    }

    fn latest_cad(&self, params: &Value) -> crate::Result<Value>
    {
        if !fields(params, &["contract_version", "context", "input"])
            || !fields(&params["context"], &["project_id"]) || !empty(&params["input"])
            || identity(&params["context"]["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("CAD 게시 조회에는 프로젝트 ID와 빈 입력이 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 CAD 조회 버전입니다."));
        }
        Ok(self.project().latest_cad())
    }

    /// @brief JSON-RPC와 MCP가 동일한 프로젝트에서 RF 검증 캠페인을 관리한다.
    fn rf_validation_request(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let input = &params["input"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("RF 검증에는 소유 프로젝트 ID가 필요합니다."));
        }
        if RF_VALIDATION_MUTATIONS.contains(&method)
        {
            let (key, epoch) = mutation_identity(params)?;
            let digest = canonical_hash(&json!({"method": method, "context": context, "input": input}))?;
            let request = RfValidationRequest {epoch, key, digest, input};
            let engine = self.openems.clone();
            let busy = matches!(&self.authority, Authority::Workspace {background, ..} if background.values().any(project_has_openems));
            return self.project_mut().rf_validation_mutate(method, request, engine.as_deref(), busy, now);
        }
        if !fields(params, &["contract_version", "context", "input"])
        {
            return Err(Error::Schema("RF 검증 조회에는 계약, 프로젝트 및 명시 입력이 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 RF 검증 조회 계약입니다."));
        }
        self.project().rf_validation_read(method, input, self.openems.as_deref(), now)
    }

    fn study_request(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("연구 요청에는 소유 프로젝트 ID가 필요합니다."));
        }
        if method == "study.create_field"
        {
            let (key,epoch) = mutation_identity(params)?;
            let request = crate::project::StudyCreate {epoch,key,expected:identity(&data["expected_revision"])?,
                digest:canonical_hash(&json!({"method":method,"context":context,"input":data}))?,specification:data};
            let executable = self.openems.clone();
            return self.project_mut().create_field_study(request,executable.as_deref(),now);
        }
        if method == "study.create"
        {
            let (key, epoch) = mutation_identity(params)?;
            if !fields(data, &["expected_revision", "specification"])
            {
                return Err(Error::Schema("연구 생성에는 예상 개정과 전체 사양이 필요합니다."));
            }
            let request = crate::project::StudyCreate {epoch,key,expected:identity(&data["expected_revision"])?,
                digest:canonical_hash(&json!({"method":method,"context":context,"input":data}))?,specification:&data["specification"]};
            let executable = self.openems.clone();
            return self.project_mut().create_study(request, executable.as_deref(), now);
        }
        if STUDY_MUTATIONS.contains(&method)
        {
            let (key, epoch) = mutation_identity(params)?;
            if !fields(data, &["study_id"])
            {
                return Err(Error::Schema("연구 제어에는 보존한 연구 식별자가 필요합니다."));
            }
            let request = crate::project::StudyControl {method, id:identity(&data["study_id"])?, epoch, key,
                digest:canonical_hash(&json!({"method":method,"context":context,"input":data}))?};
            let executable = self.openems.clone();
            let busy = matches!(&self.authority, Authority::Workspace {background, ..} if background.values().any(project_has_openems));
            return self.project_mut().control_study(request,executable.as_deref(),busy,now);
        }
        if !fields(params, &["contract_version", "context", "input"])
        {
            return Err(Error::Schema("연구 조회에는 계약, 프로젝트 및 명시 입력이 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 연구 조회 계약입니다."));
        }
        match method
        {
            "study.context" if empty(data) => self.project().study_context(self.openems.is_some()),
            "study.list" if empty(data) => Ok(self.project().study_list()),
            "study.get" if fields(data, &["study_id"]) => self.project().study_get(identity(&data["study_id"])?,self.openems.as_deref()),
            "study.sample_comparison" if fields(data, &["study_id", "right_case"]) =>
            {
                let right = data["right_case"].as_u64().and_then(|value| usize::try_from(value).ok())
                    .ok_or(Error::Schema("비교의 오른쪽 격자 순번은 정수여야 합니다."))?;
                self.project().study_sample_comparison(identity(&data["study_id"])?, right)
            }
            _ => Err(Error::Schema("연구 조회 입력의 필드가 다릅니다.")),
        }
    }

    fn start_solver(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key, epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("해석 요청의 프로젝트 ID가 필요합니다."));
        }
        let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
        if let Some(ack) = self.project().replay_job(epoch, key, &digest, now)?
        {
            return Ok(ack);
        }
        let executable = || self.openems.as_deref().ok_or(Error::Unsupported("호스트가 구성한 네이티브 openEMS 실행 파일이 필요합니다."));
        let operation = if method == "solver.plan"
        {
            if !fields(data, &["snapshot", "analysis_profile", "runtime_profile", "settings"]) || !data["settings"].is_object()
            {
                return Err(Error::Schema("분석 계획에는 스냅샷, 해석·런타임 프로파일 및 명시 설정이 필요합니다."));
            }
            if !matches!(data["runtime_profile"].as_str(), Some("auto" | NATIVE_RUNTIME_PROFILE))
            {
                return Err(Error::Unsupported("네이티브 해석 런타임 프로파일을 지원하지 않습니다."));
            }
            let profile = data["analysis_profile"].as_str()
                .ok_or(Error::Schema("해석 프로파일 이름이 필요합니다."))?;
            let (snapshot, content_hash) = solver_reference(&data["snapshot"], "snapshot_id")?;
            self.project().solver_plan(snapshot, content_hash, profile, data["settings"].clone(), executable()?)?
        }
        else if method == "solver.prepare"
        {
            if !fields(data, &["analysis_plan", "budget"]) || !fields(&data["budget"], &["timeout_seconds"])
            {
                return Err(Error::Schema("해석 준비에는 불변 분석 계획과 시간 예산이 필요합니다."));
            }
            let (plan, content_hash) = solver_reference(&data["analysis_plan"], "plan_id")?;
            let timeout = data["budget"]["timeout_seconds"].as_f64().filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                .ok_or(Error::Resource("해석 준비의 시간 예산은 양수여야 합니다."))?;
            self.project().solver_prepare(plan, content_hash, timeout, executable()?)?
        }
        else
        {
            if !fields(data, &["task_plan", "budget"]) || !fields(&data["budget"], &["timeout_seconds"])
            {
                return Err(Error::Schema("해석 실행에 준비 계획, 실행 모드와 시간 예산이 필요합니다."));
            }
            let task = &data["task_plan"];
            if task["kind"] != "em_analysis"
            {
                return Err(Error::Unsupported("네이티브 두 포트 실행과 후처리 작업을 지원합니다."));
            }
            let raw_result_id = match task["execution_mode"].as_str()
            {
                Some("solve_and_postprocess") if fields(task, &["kind", "prepared_plan", "execution_mode"]) => None,
                Some("postprocess_only") if fields(task, &["kind", "prepared_plan", "execution_mode", "raw_result_id"]) =>
                    Some(identity(&task["raw_result_id"])?),
                Some("solve_and_postprocess" | "postprocess_only") =>
                    return Err(Error::Schema("실행 모드에 맞는 봉인 원시 결과 참조가 필요합니다.")),
                _ => return Err(Error::Unsupported("지원하는 네이티브 실행 모드가 아닙니다.")),
            };
            if matches!(&self.authority, Authority::Workspace {background, ..} if background.values().any(project_has_openems))
            {
                return Err(Error::Resource("다른 작업 영역 프로젝트가 openEMS 슬롯을 사용 중입니다."));
            }
            if self.project().has_design_sweep_work()
            {
                return Err(Error::Resource("현재 프로젝트의 회로 스윕이 연구 슬롯을 사용 중입니다."));
            }
            let (prepared, content_hash) = solver_reference(&task["prepared_plan"], "prepared_plan_id")?;
            let timeout = data["budget"]["timeout_seconds"].as_f64().filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                .ok_or(Error::Resource("해석 실행의 시간 예산은 양수여야 합니다."))?;
            self.project().solver_submission(prepared, content_hash, timeout, self.openems.as_deref(), raw_result_id)?
        };
        self.project_mut().admit_job(JobRequest {epoch, key:key.to_owned(), digest, expected:None, operation}, now)
    }

    fn measurement_attachment_add(&mut self, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key, epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let input = &params["input"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
            || !fields(input, &["name","role","media_type","content_base64","sha256"])
        {
            return Err(Error::Schema("측정 첨부에 소유 프로젝트, 이름, 역할, 형식, 원문과 해시가 필요합니다."));
        }
        self.project_mut().add_measurement_attachment(epoch, key, input, now)
    }

    fn sweep_mutation(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key,epoch) = mutation_identity(params)?;
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("스윕 요청에는 소유 프로젝트가 필요합니다."));
        }
        let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
        if method == "sweep.create"
        {
            if !fields(data,&["expected_revision","specification","review_hash"])
            {
                return Err(Error::Schema("스윕 생성에는 예상 개정과 전체 사양 및 검토 해시가 필요합니다."));
            }
            let request = crate::project::StudyCreate {epoch,key,digest,expected:identity(&data["expected_revision"])?,
                specification:&data["specification"]};
            let executable = self.openems.clone();
            return self.project_mut().create_design_sweep(request,&data["review_hash"],executable.as_deref(),now);
        }
        if !fields(data,&["study_id"])
        {
            return Err(Error::Schema("스윕 제어에는 연구 식별자가 필요합니다."));
        }
        let request = crate::project::StudyControl {method,epoch,key,digest,id:identity(&data["study_id"])?};
        let busy = matches!(&self.authority,Authority::Workspace {background,..} if background.values().any(project_has_openems));
        let executable = self.openems.clone();
        self.project_mut().control_design_sweep(request,executable.as_deref(),busy,now)
    }

    fn start_large_result(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let (key,epoch) = mutation_identity(params)?;
        let context = &params["context"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("프로젝트의 대용량 결과는 소유 프로젝트 ID가 필요합니다."));
        }
        let data = &params["input"];
        let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
        self.project_mut().admit_large_result(method,data,epoch,key,digest,now)
    }

    fn solver_view(&self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let data = &params["input"];
        if !fields(params, &["contract_version", "context", "input"]) || !fields(context, &["project_id"])
            || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("해석 결과 조회에 소유 프로젝트 ID와 입력 객체가 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 해석 조회 API 버전입니다."));
        }
        match method
        {
            "solver.latest" if empty(data) => Ok(self.project().solver_latest()),
            crate::project::solver_conditions::READ => self.project().solver_conditions(data),
            crate::project::checkpoint_sources::METHOD => self.project().checkpoint_sources(data),
            crate::project::solver_evidence::METHOD => self.project().solver_evidence(data),
            crate::project::project_activity::METHOD => self.project().project_activity(data),
            crate::project::field_refinement::METHOD => self.project().field_refinement(data),
            method if crate::project::large_results::READS.contains(&method) => self.project().read_large_result(method,data),
            crate::project::solver_preview::METHOD => self.project().preview_solver(data,self.openems.as_deref()),
            "network.preview" if fields(data, &["expected_revision","operation","parameters"]) =>
                self.project().preview_network_edit(data),
            "network.library" if fields(data, &["expected_revision"]) =>
                self.project().network_library(identity(&data["expected_revision"])?),
            "network.quantity" if fields(data, &["expected_revision","quantity","display_unit"]) =>
                self.project().network_quantity(data),
            "sweep.context" if empty(data) =>
                self.project().design_sweep_context(self.openems.is_some()),
            "sweep.preview" if fields(data, &["expected_revision","specification"]) =>
                self.project().preview_design_sweep(data,self.openems.as_deref()),
            "sweep.list" if empty(data) => self.project().design_sweep_list(),
            "sweep.get" if fields(data, &["study_id"]) => self.project().design_sweep_get(identity(&data["study_id"])?,self.openems.as_deref()),
            "sweep.progress" if fields(data, &["study_id"]) => self.project().design_sweep_progress(identity(&data["study_id"])?),
            "sweep.page" if fields(data, &["study_id","offset","limit"]) =>
                self.project().design_sweep_page(identity(&data["study_id"])?,
                    data["offset"].as_u64().and_then(|value| usize::try_from(value).ok())
                        .ok_or(Error::Schema("조회 시작 순번은 0 이상의 정수여야 합니다."))?,
                    data["limit"].as_u64().and_then(|value| usize::try_from(value).ok())
                        .ok_or(Error::Resource("조회 페이지 크기가 지원 범위를 벗어났습니다."))?),
            "sweep.recipe" if fields(data, &["study_id"]) => self.project().design_sweep_recipe(identity(&data["study_id"])?),
            "sweep.export" if fields(data, &["study_id"]) => self.project().export_design_sweep(identity(&data["study_id"])?),
            "sweep.rank" => self.project().rank_design_sweep(data),
            "sweep.refine_preview" => self.project().preview_sweep_refinement(data),
            "sweep.selection.context" => self.project().sweep_selection_context(data),
            "sweep.selection.preview" => self.project().preview_sweep_selection(data),
            "sweep.replay_preview" if fields(data, &["study_id"]) =>
                self.project().design_sweep_replay_preview(identity(&data["study_id"])?,self.openems.as_deref()),
            "sweep.result" if fields(data, &["study_id","index","offset","limit","row","column"]) =>
            {
                let index = |name: &str| data[name].as_u64().and_then(|number| usize::try_from(number).ok())
                    .ok_or(Error::Schema("스윕 표본 조회의 순번과 복소 채널은 0 이상의 정수여야 합니다."));
                let limit = data["limit"].as_u64().and_then(|number| usize::try_from(number).ok())
                    .ok_or(Error::Resource("조회 페이지 크기가 지원 범위를 벗어났습니다."))?;
                self.project().design_sweep_result(identity(&data["study_id"])?,index("index")?,index("offset")?,limit,
                    [index("row")?,index("column")?])
            }
            "sweep.quantity" if fields(data, &["expected_revision","quantity","display_unit"]) =>
                self.project().network_quantity(data),
            "network.get" if fields(data, &["expected_revision","dataset_id","offset","limit","row","column"]) =>
                self.project().read_network_dataset(identity(&data["expected_revision"])?, identity(&data["dataset_id"])?, data),
            "network.export" if fields(data, &["expected_revision","dataset_id","format"]) =>
                self.project().read_network_export(identity(&data["expected_revision"])?,identity(&data["dataset_id"])?,
                    data["format"].as_str().ok_or(Error::Unsupported("지원하지 않는 결과 내보내기 형식입니다."))?),
            "network.compare" if fields(data, &["expected_revision","left_id","right_id","right_port_order","offset","limit","row","column"]) =>
                self.project().read_network_comparison(identity(&data["expected_revision"])?,identity(&data["left_id"])?,
                    identity(&data["right_id"])?,data),
            "network.diagnostics" if fields(data, &["expected_revision","dataset_id","offset","limit"]) =>
                self.project().read_network_diagnostics(identity(&data["expected_revision"])?, identity(&data["dataset_id"])?, data),
            "network.assessment" if fields(data, &["expected_revision","assessment_id"]) =>
                self.project().read_target_assessment(identity(&data["expected_revision"])?, identity(&data["assessment_id"])?,
                    crate::TargetAssessmentQuery::Summary),
            "network.assessment.points" if fields(data, &["expected_revision","assessment_id","criterion","offset","limit"]) =>
            {
                let index = |field| data[field].as_u64().and_then(|value| usize::try_from(value).ok())
                    .ok_or(Error::Schema("목표 평가 표본의 기준과 페이지에 음이 아닌 정수가 필요합니다."));
                let query = crate::TargetAssessmentQuery::Points {criterion:index("criterion")?, offset:index("offset")?, limit:index("limit")?};
                self.project().read_target_assessment(identity(&data["expected_revision"])?, identity(&data["assessment_id"])?, query)
            }
            "measurement.history" if fields(data, &["collection","record","section","offset","limit"]) =>
            {
                let (revision, id, digest) = measurement_reference(&data["record"])?;
                self.project().read_measurement_history(revision, id, digest, data)
            }
            "measurement.get" if fields(data, &["record"]) =>
            {
                let (revision, id, digest) = measurement_reference(&data["record"])?;
                self.project().read_measurement_record(revision, id, digest, now)
            }
            "measurement.context" if fields(data, &["revision_id", "offset", "limit"]) =>
            {
                let revision = if data["revision_id"].is_null() {None} else {Some(identity(&data["revision_id"])?)};
                self.project().read_measurement_context(revision, data, now)
            }
            "measurement.attachment.read" if fields(data, &["attachment_id", "offset", "limit"]) =>
                self.project().read_measurement_attachment(identity(&data["attachment_id"])?, data),
            "measurement.quantity" if fields(data, &["path","value","input","display_unit"]) =>
                self.project().read_measurement_quantity(data),
            "measurement.preview" if fields(data, &["expected_revision","draft_time_utc","operation","parameters"]) =>
            {
                measurement_review_input(data)?;
                self.project().preview_measurement_record(data)
            }
            "measurement.compare" | "measurement.conditions" =>
                self.project().compare_measurements(data, measurement_comparison_query(method, data)?),
            "measurement.receipt" if fields(data, &["request_key","request_key_epoch"]) =>
                self.project().measurement_receipt(identity(&data["request_key_epoch"])?, request_key(&data["request_key"])?, now),
            "result.revisions" if fields(data, &["offset", "limit", "catalog_hash"]) =>
            {
                self.project().result_revisions(data)
            }
            "result.sources" if fields(data, &["kind", "revision_id", "snapshot_id", "study_id", "offset", "limit", "catalog_hash"]) =>
            {
                for key in ["revision_id","snapshot_id","study_id"]
                {
                    if !data[key].is_null()
                    {
                        identity(&data[key])?;
                    }
                }
                self.project().result_sources(data)
            }
            "solver.samples" if fields(data, &["artifact_id"]) => self.project().solver_samples(identity(&data["artifact_id"])?),
            "solver.radiation" if keys_allowed(data, &["artifact_id", "frequency_index", "theta_offset", "theta_limit"]) =>
            {
                let number = |field, default| data.get(field).map_or(Ok(default), |value| {
                    value.as_u64().and_then(|number| usize::try_from(number).ok())
                        .ok_or(Error::Resource("방사 주파수와 theta 페이지는 음이 아닌 정수여야 합니다."))
                });
                let page = RadiationPage {frequency:number("frequency_index", 0)?, offset:number("theta_offset", 0)?,
                    limit:number("theta_limit", 5)?};
                if page.frequency >= 3 || !(1..=5).contains(&page.limit)
                {
                    return Err(Error::Resource("방사 조회 주파수 또는 페이지 상한을 초과했습니다."));
                }
                self.project().solver_radiation(identity(&data["artifact_id"])?, page)
            }
            "result.describe" if fields(data, &["source"]) =>
            {
                result_source_input(&data["source"])?;
                self.project().describe_result(&data["source"])
            }
            "result.export" if fields(data, &["source", "pin", "format"]) =>
            {
                result_source_input(&data["source"])?;
                result_pin_input(&data["pin"])?;
                let format = data["format"].as_str().ok_or(Error::Unsupported("지원하지 않는 결과 내보내기 형식입니다."))?;
                self.project().export_pinned_result(&data["source"], &data["pin"], format)
            }
            "result.metrics" if fields(data, &["source", "pin"]) =>
            {
                result_source_input(&data["source"])?;
                result_pin_input(&data["pin"])?;
                self.project().read_pinned_metrics(&data["source"],&data["pin"])
            }
            "result.radiation" if keys_allowed(data, &["source", "pin", "frequency_index", "theta_offset", "theta_limit",
                "observable", "display_scale", "target_id", "floor_db", "polarization_basis"]) =>
            {
                result_source_input(&data["source"])?;
                result_pin_input(&data["pin"])?;
                if let Some(target) = data.get("target_id")
                {
                    identity(target)?;
                }
                self.project().read_pinned_radiation(&data["source"],&data["pin"],data)
            }
            "result.field.describe" if fields(data, &["source", "pin"]) =>
            {
                result_source_input(&data["source"])?;
                result_pin_input(&data["pin"])?;
                self.project().read_pinned_fields(&data["source"], &data["pin"], crate::project::FieldQuery::Describe)
            }
            "result.field.page" if fields(data, &["source", "pin", "monitor_id", "frequency_index", "component", "plane", "roi", "stride"]) =>
            {
                result_source_input(&data["source"])?;
                result_pin_input(&data["pin"])?;
                let mut page = data.as_object().ok_or(Error::Schema("내부 필드의 단면 선택 객체가 필요합니다."))?.clone();
                page.remove("source");
                page.remove("pin");
                self.project().read_pinned_fields(&data["source"], &data["pin"], crate::project::FieldQuery::Page(&Value::Object(page)))
            }
            "result.field.flux" if fields(data, &["source", "pin", "frequency_index", "surface"]) =>
            {
                result_source_input(&data["source"])?;
                result_pin_input(&data["pin"])?;
                let frequency_index = data["frequency_index"].as_u64().and_then(|value| usize::try_from(value).ok())
                    .ok_or(Error::Schema("기록 주파수는 0 이상의 인덱스를 지정해야 합니다."))?;
                self.project().read_pinned_fields(&data["source"], &data["pin"],
                    crate::project::FieldQuery::Flux {frequency_index, surface:&data["surface"]})
            }
            "result.page" | "result.marker" | "result.smith" =>
            {
                result_source_input(&data["source"])?;
                let pin = &data["pin"];
                result_pin_input(pin)?;
                self.project().read_pinned_result(&data["source"], pin, pinned_query(method, data)?)
            }
            "result.compare" | "result.conditions" =>
            {
                let query = comparison_query(method, data)?;
                for selection in [&data["left"], &data["right"]]
                {
                    if !fields(selection, &["source", "pin"])
                    {
                        return Err(Error::Schema("비교의 양쪽에 원본 선택과 고정 핀이 필요합니다."));
                    }
                    result_source_input(&selection["source"])?;
                    result_pin_input(&selection["pin"])?;
                }
                self.project().compare_results(&data["left"], &data["right"], query)
            }
            "result.open" if keys_allowed(data, &["artifact_id", "selection"]) =>
            {
                let selection = data.get("selection").map_or(Ok("all"), |value| {
                    value.as_str().ok_or(Error::Unsupported("해석 결과 선택은 all, normalized, raw를 지원합니다."))
                })?;
                if !matches!(selection, "all" | "normalized" | "raw")
                {
                    return Err(Error::Unsupported("해석 결과 선택은 all, normalized, raw를 지원합니다."));
                }
                self.project().solver_result_open(identity(&data["artifact_id"])?, selection)
            }
            _ => Err(Error::Schema("해석 결과 조회 입력의 필드가 올바르지 않습니다.")),
        }
    }

    fn job_status(&self, params: &Value) -> crate::Result<Value>
    {
        let (job, cursor) = status_input(params)?;
        let project = self.project();
        let mut result = project.job_status(job, cursor)?;
        if matches!(&self.authority, Authority::Workspace {..})
        {
            let prefix = project.api_path()?;
            for event in result["events"].as_array_mut().into_iter().flatten()
            {
                if let Some(uri) = event.get_mut("operation_result").and_then(|value| value.get_mut("artifact"))
                    .and_then(|value| value.get_mut("uri"))
                {
                    if let Some(relative) = uri.as_str().filter(|uri| !uri.starts_with("projects/"))
                    {
                        *uri = json!(format!("{prefix}/{relative}"));
                    }
                }
            }
        }
        Ok(result)
    }

    fn cancel_job(&mut self, params: &Value, now: i64) -> crate::Result<Value>
    {
        let input = cancellation_input(params)?;
        self.project_mut().cancel_job(input.epoch, input.key, input.digest, input.job_id, input.reason, now)
    }

    /// @brief 작업 영역에서 선택한 SQLite는 연결 상태 검증에 성공한 경우에만 채택한다.
    fn catalog_query(&mut self, method: &str, params: &Value) -> crate::Result<Value>
    {
        if !fields(params, &["contract_version", "context", "input"]) || !empty(&params["context"])
            || !params["input"].is_object()
        {
            return Err(Error::Schema("카탈로그 조회에 빈 컨텍스트와 입력 객체가 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 공개 API 버전입니다."));
        }
        match method
        {
            "catalog.connect" => self.connect_catalog(&params["input"]),
            "catalog.status" if empty(&params["input"]) => Ok(self.catalog.status()),
            "catalog.search" => self.catalog.search(params["input"].clone()),
            "catalog.get" => self.catalog.get(params["input"].clone()),
            "catalog.stackup_draft" => self.catalog.stackup_draft(&params["input"]),
            "catalog.stackup_suggestions" => self.catalog.stackup_suggestions(&params["input"]),
            _ => Err(Error::Schema("카탈로그 상태 조회에는 빈 입력이 필요합니다.")),
        }
    }

    fn connect_catalog(&mut self, input: &Value) -> crate::Result<Value>
    {
        if !matches!(self.authority, Authority::Workspace { .. })
        {
            return Err(Error::Diagnostic {code:"E_STATE", message:"작업 영역 서비스에서 카탈로그를 연결하십시오.",
                details:json!({})});
        }
        let path = input["database"].as_str().filter(|path| !path.is_empty() && path.chars().count() <= 4096 && !path.contains('\0'))
            .filter(|_| fields(input, &["database"]))
            .ok_or(Error::Schema("연결할 카탈로그 파일 경로가 필요합니다."))?;
        let path = Path::new(path);
        if !path.is_absolute()
        {
            return Err(Error::Schema("카탈로그 파일의 전체 경로를 선택하십시오."));
        }
        let candidate = Catalog::new(Some(path));
        let status = candidate.status();
        if status["available"] == true
        {
            self.catalog = candidate;
        }
        Ok(status)
    }

    fn pcb_selection_query(&self, method: &str, params: &Value) -> crate::Result<Value>
    {
        if !fields(params, &["contract_version", "context", "input"]) || !fields(&params["context"], &["project_id"])
            || identity(&params["context"]["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("PCB 채택 조회에는 프로젝트 ID와 입력 객체가 필요합니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 공개 API 버전입니다."));
        }
        match method
        {
            "pcb.selection.context" if empty(&params["input"]) => self.project().pcb_selection_context(),
            "pcb.selection.get" if empty(&params["input"]) => self.project().pcb_selection(),
            "pcb.selection.preview" => self.project().pcb_selection_preview(&params["input"], &self.catalog),
            _ => Err(Error::Schema("PCB 채택 상태 조회에는 빈 입력이 필요합니다.")),
        }
    }

    fn archive_export(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context, &["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("보존 ZIP의 소유 프로젝트 ID가 필요합니다."));
        }
        if method == ARCHIVE_BUILD
        {
            let (key, epoch) = mutation_identity(params)?;
            if !fields(data, &["expected_revision", "include_sources", "review_hash"])
            {
                return Err(Error::Schema("보존 ZIP 발행에 기준 개정, 포함 범위와 검토 해시가 필요합니다."));
            }
            return self.project_mut().publish_archive(ArchiveBuildRequest {
                key, epoch, digest:canonical_hash(&json!({"method":method,"context":context,"input":data}))?,
                expected:identity(&data["expected_revision"])?,
                include_sources:archive_include_sources(data)?,
                review_hash:archive_digest(&data["review_hash"])?,
            }, now);
        }
        if !fields(params, &["contract_version", "context", "input"])
        {
            return Err(Error::Schema("보존 ZIP 조회의 입력 형식이 다릅니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 보존 ZIP API 버전입니다."));
        }
        match method
        {
            "archive.export.preview" if fields(data, &["expected_revision", "include_sources"]) =>
            {
                if identity(&data["expected_revision"])? != self.project().head()
                {
                    return Err(Error::Conflict("보존 ZIP의 검토 기준 개정이 변경되었습니다."));
                }
                crate::preview_project_archive(self.project(), archive_include_sources(data)?)
            }
            "archive.export.list" if empty(data) => Ok(self.project().archive_publications()),
            "archive.export.read" if fields(data, &["package_id", "sha256", "offset"]) =>
            {
                let id = identity(&data["package_id"])?;
                let sha256 = archive_digest(&data["sha256"])?;
                let offset = data["offset"].as_u64().filter(|offset| offset % ARCHIVE_CHUNK_BYTES == 0)
                    .ok_or(Error::Resource("보존 ZIP의 청크 시작 위치가 필요합니다."))?;
                self.project().archive_chunk(id, sha256, offset)
            }
            "archive.export.receipt" if fields(data, &["request_key", "request_key_epoch"]) =>
                self.project().archive_receipt(identity(&data["request_key_epoch"])?, request_key(&data["request_key"])?, now),
            _ => Err(Error::Schema("보존 ZIP 조회에 필요한 필드가 다릅니다.")),
        }
    }

    fn mcp(&mut self, id: Value, method: &str, params: &Value, now: i64) -> Value
    {
        if !params.is_object() || params.get("_meta").is_some_and(|value| !value.is_object())
        {
            return fault(id, -32602, "params must be an object", None);
        }
        let result = match method
        {
            "initialize" =>
            {
                if !params["protocolVersion"].is_string()
                {
                    return fault(id, -32602, "protocolVersion required", None);
                }
                self.negotiated = true;
                json!({
                    "protocolVersion": "2025-11-25", "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "tracewave-studio", "version": env!("CARGO_PKG_VERSION")},
                })
            }
            "ping" => json!({}),
            _ if !self.initialized => return fault(id, -32000, "Session not initialized", None),
            "tools/list" =>
            {
                if !keys_allowed(params, &["_meta"])
                {
                    return fault(id, -32602, "No cursor is required", None);
                }
                let mut names: Vec<_> = project_methods().into_iter().map(|(name, _)| name).collect();
                if matches!(&self.authority, Authority::Workspace {..})
                {
                    names.extend(ARCHIVE_RECEIVE_METHODS.iter().map(|name| (*name).to_owned()));
                    names.extend(SWEEP_SELECTION_WORKSPACE.iter().map(|name| (*name).to_owned()));
                }
                names.sort_unstable();
                json!({"tools": names.iter().map(|name| tool(name)).collect::<Vec<_>>()})
            }
            "tools/call" =>
            {
                let Some(name) = params["name"].as_str() else
                {
                    return fault(id, -32602, "Unknown tool", None);
                };
                let allowed = name == "capabilities.get" || CATALOG_METHODS.contains(&name) || method_requires_project(name)
                    || (matches!(&self.authority, Authority::Workspace {..})
                        && (ARCHIVE_RECEIVE_METHODS.contains(&name) || SWEEP_SELECTION_WORKSPACE.contains(&name)));
                if !keys_allowed(params, &["name", "arguments", "_meta"]) || !allowed
                {
                    return fault(id, -32602, "Unknown tool", None);
                }
                let arguments = &params["arguments"];
                if !keys_allowed(arguments, &["context", "input", "request_key", "request_key_epoch"])
                {
                    return fault(id, -32602, "Invalid tool arguments", None);
                }
                let mut envelope = arguments.clone();
                envelope["contract_version"] = json!(VERSION);
                let call = self.rpc(id.clone(), name, &envelope, now);
                let is_error = call.get("error").is_some();
                let content = if is_error { &call["error"] } else { &call["result"] };
                json!({"content":[{"type":"text","text":content.to_string()}],"structuredContent":content,"isError":is_error})
            }
            _ => return fault(id, -32601, "Method not found", None),
        };
        let response = success(id.clone(), result);
        if method == "tools/call" && params["name"] == "result.export"
            && serde_json::to_vec(&response).is_ok_and(|raw| raw.len() > MAX_FRAME)
        {
            return fault(id, -32603, "MCP response exceeds bounded transport limit", None);
        }
        response
    }
}

fn method_requires_project(method: &str) -> bool
{
    matches!(method, "job.status" | "cad.latest" | "physical.step.preview" | "physical.setup.get") || is_project_mutation(method)
        || PCB_SELECTION_METHODS.contains(&method) || ARCHIVE_METHODS.contains(&method) || EXPORT_READS.contains(&method)
        || method == EVIDENCE_METHOD || HANDOFF_METHODS.contains(&method)
        || SOLVER_READS.contains(&method) || RESULT_READS.contains(&method) || STUDY_READS.contains(&method)
        || crate::project::large_results::READS.contains(&method)
        || RF_VALIDATION_READS.contains(&method) || matches!(method, "canvas.get" | "canvas.page" | "editor.get" | "editor.page"
            | crate::project::DESIGN_RULES_GET | crate::project::DESIGN_RULES_CHECK | crate::project::project_evidence::METHOD | crate::project::route::REVIEW)
        || MEASUREMENT_READS.contains(&method) || NETWORK_READS.contains(&method) || SWEEP_READS.contains(&method)
        || SWEEP_SELECTION_READS.contains(&method) || pcb_import::READS.contains(&method) || pcb_features::READS.contains(&method)
        || precision::READS.contains(&method) || crate::project::sketch::READS.contains(&method) || crate::project::smart::READS.contains(&method)
        || crate::project::target_editor::READS.contains(&method)
        || matches!(method, "template.synthesize" | "template.context" | "template.layout_candidates")
}

fn create_workspace_project(workspace: &mut Workspace, params: &Value, now: i64) -> crate::Result<Value>
{
    let (key, epoch) = mutation_identity(params)?;
    let data = &params["input"];
    let context = &params["context"];
    if !empty(context) || !keys_allowed(data, &["path", "name", "open_mode", "result_mode"])
    {
        return Err(Error::Schema("새 프로젝트 생성의 입력 형식이 다릅니다."));
    }
    let path = data["path"].as_str().ok_or(Error::Schema("새 프로젝트 경로가 필요합니다."))?;
    let name = data["name"].as_str().ok_or(Error::Schema("새 프로젝트 이름이 필요합니다."))?;
    let summary = data.get("result_mode").is_some();
    if summary && data["result_mode"] != "summary"
    {
        return Err(Error::Unsupported("열기 결과 형식은 summary를 지정하거나 생략하십시오."));
    }
    workspace.admit_creation(CreationRequest {
        key, epoch, path, name, summary, digest:canonical_hash(&json!({"method":"project.open","context":context,"input":data}))?,
    }, now)
}

fn status_input(params: &Value) -> crate::Result<(Uuid, usize)>
{
    if !fields(params, &["contract_version", "context", "input"]) || !empty(&params["context"])
    {
        return Err(Error::Schema("작업 상태 요청의 필수 필드가 필요합니다."));
    }
    if params["contract_version"] != VERSION
    {
        return Err(Error::Version("지원하지 않는 공개 API 버전입니다."));
    }
    let data = &params["input"];
    if !keys_allowed(data, &["job_id", "cursor"])
    {
        return Err(Error::Schema("작업 상태의 입력 필드가 올바르지 않습니다."));
    }
    let cursor = data.get("cursor").map_or(Ok(0), |value| {
        value.as_u64().and_then(|value| usize::try_from(value).ok())
            .ok_or(Error::Schema("cursor는 음수가 아닌 정수여야 합니다."))
    })?;
    Ok((identity(&data["job_id"])?, cursor))
}

struct CancellationInput<'a>
{
    key: &'a str,
    epoch: Uuid,
    job_id: Uuid,
    reason: &'a str,
    digest: String,
}

fn cancellation_input(params: &Value) -> crate::Result<CancellationInput<'_>>
{
    let (key, epoch) = mutation_identity(params)?;
    let context = &params["context"];
    let data = &params["input"];
    if !empty(context) || !keys_allowed(data, &["job_id", "reason"])
    {
        return Err(Error::Schema("작업 취소에는 빈 컨텍스트와 작업 ID가 필요합니다."));
    }
    let job_id = identity(&data["job_id"])?;
    let reason = data.get("reason").map_or(Ok(""), |value| {
        value.as_str().filter(|reason| reason.chars().count() <= 1024)
            .ok_or(Error::Schema("취소 사유는 문자열 1024자 이내여야 합니다."))
    })?;
    let digest = canonical_hash(&json!({"method":"job.cancel","context":context,"input":data}))?;
    Ok(CancellationInput {key, epoch, job_id, reason, digest})
}

fn select_workspace_project(workspace: &Workspace, active: &mut Option<Project>, background: &mut BTreeMap<PathBuf, Project>,
    method: &str, params: &Value, now: i64) -> crate::Result<()>
{
    let request_key = if is_project_mutation(method)
    {
        let (key, epoch) = mutation_identity(params)?;
        let key = external_key(epoch, key)?;
        if workspace.has_request(key)
        {
            return Err(Error::Conflict("같은 요청 키를 작업 영역의 다른 기능에 사용할 수 없습니다."));
        }
        Some((key, epoch))
    }
    else
    {
        None
    };
    let projects = workspace.receiver.projects()?;
    let data = &params["input"];
    let selected = match method
    {
        "project.open" =>
        {
            let label = data["path"].as_str().ok_or(Error::Schema("열 프로젝트의 등록 경로가 필요합니다."))?;
            projects.iter().find(|(name, _, _)| name == label)
        }
        "job.status" | "job.cancel" =>
        {
            let id = identity(&data["job_id"])?;
            projects.iter().find(|(_, _, location)| location.jobs.contains(&id))
        }
        _ =>
        {
            let id = identity(&params["context"]["project_id"])?;
            projects.iter().find(|(_, _, location)| location.project_id == id)
        }
    }.ok_or(Error::Schema("작업 영역에 등록된 프로젝트 또는 작업을 찾을 수 없습니다."))?;
    let (path, location) = (&selected.1, &selected.2);
    let epoch = workspace.receiver.epoch(now);
    if let Some((key, requested_epoch)) = request_key
    {
        if projects.iter().any(|(_, _, other)| other.project_id != location.project_id && other.requests.contains(&key))
        {
            return Err(Error::Conflict("같은 요청 키를 작업 영역의 다른 프로젝트에 사용할 수 없습니다."));
        }
        if !location.requests.contains(&key) && !epoch.is_some_and(|epoch| epoch.id == requested_epoch)
        {
            return Err(Error::IdempotencyExpired("작업 영역에서 발급한 epoch가 필요합니다."));
        }
        if !location.requests.contains(&key) && projects.iter().any(|(_,_,other)| {
            other.project_id != location.project_id && (method == pcb_import::PARSE && other.exchange_pending
                || matches!(method,"export.build" | "export.verify") && other.pcb_reading)
        })
        {
            return Err(Error::Resource("작업 영역의 다른 프로젝트가 PCB/CAM 출력 또는 읽기 슬롯을 사용 중입니다."));
        }
    }
    if !active.as_ref().is_some_and(|project| &project.root == path)
    {
        let project = match background.remove(path)
        {
            Some(project) => project,
            None => Project::open(path)?,
        };
        if let Some(previous) = active.replace(project)
        {
            if project_has_worker(&previous)
            {
                background.insert(previous.root.clone(), previous);
            }
        }
    }
    if let (Some(project), Some(epoch), Some(_)) = (active, epoch, request_key)
    {
        project.adopt_epoch(epoch)?;
    }
    Ok(())
}

/// @brief 두 공개 연결 방식에서 구현된 명령만 표시한다.
fn project_commands() -> Vec<&'static str>
{
    crate::project::MetadataKind::COMMANDS.iter().chain(crate::project::ParameterKind::COMMANDS)
        .chain(crate::project::DesignKind::COMMANDS).copied().chain([ANNOTATION_COMMAND]).collect()
}

fn project_methods() -> Map<String, Value>
{
    let mut methods = Map::from_iter([
        ("capabilities.get".to_owned(),json!({"status":"implemented","api_id":"API-001"})),
        (APPLY_COMMAND.to_owned(),json!({"status":"implemented","api_id":"API-003"})),
        (EVIDENCE_METHOD.to_owned(),json!({"status":"implemented","api_id":"API-027","extension_profile":EVIDENCE_PROFILE})),
        (PACKAGE_BUILD.to_owned(),json!({"status":"implemented","api_id":"API-026","extension_profile":HANDOFF_PROFILE})),
        (crate::project::project_evidence::METHOD.to_owned(),
            json!({"status":"implemented","extension_profile":crate::project::project_evidence::PROFILE})),
    ]);
    for name in crate::project::template::METHODS.iter().copied().chain([crate::project::template::APPLY])
    {
        methods.insert(name.to_owned(),json!({"status":"implemented","extension_profile":crate::project::template::PROFILE}));
    }
    methods.insert("canvas.get".to_owned(), json!({"status":"implemented","extension_profile":crate::project::CANVAS_PROFILE}));
    methods.insert(crate::project::route::REVIEW.to_owned(), json!({"status":"implemented","extension_profile":crate::project::CANVAS_PROFILE}));
    methods.insert("canvas.page".to_owned(), json!({"status":"implemented","extension_profile":crate::project::CANVAS_PAGE_PROFILE}));
    methods.insert("editor.get".to_owned(), json!({"status":"implemented","extension_profile":crate::project::EDITOR_PROFILE}));
    methods.insert("editor.page".to_owned(), json!({"status":"implemented","extension_profile":crate::project::CANVAS_PAGE_PROFILE}));
    for method in [crate::project::DESIGN_RULES_GET, crate::project::DESIGN_RULES_CHECK]
    {
        methods.insert(method.to_owned(), json!({"status":"implemented","extension_profile":crate::project::DESIGN_RULES_PROFILE}));
    }
    methods["template.synthesize"]["api_id"] = json!("API-007");
    for (name, profile) in SUPPORTED
    {
        methods.insert((*name).to_owned(), json!({"status":"implemented","extension_profile":profile}));
    }
    for (name, id) in FILE_METHODS.iter().chain(SOLVER_METHODS).copied().chain([("job.cancel", "API-014"), ("job.status", "API-015")])
    {
        methods.insert(name.to_owned(), json!({"status":"implemented","api_id":id}));
    }
    for (method,id) in CAD_METHODS
    {
        methods.insert((*method).to_owned(),json!({"status":"implemented","api_id":id,"extension_profile":CAD_PROFILE}));
    }
    methods.insert("cad.latest".to_owned(), json!({"status":"implemented","extension_profile":"rfad.cad-view/0.1"}));
    methods.insert("physical.step.preview".to_owned(), json!({"status":"implemented","extension_profile":crate::physical_setup::PROFILE}));
    methods.insert("physical.setup.get".to_owned(), json!({"status":"implemented","extension_profile":crate::physical_setup::PROFILE}));
    methods.insert("result.open".to_owned(), json!({"status":"implemented","api_id":"API-016","extension_profile":NATIVE_PCB_PROFILE}));
    methods.insert("solver.radiation".to_owned(), json!({"status":"implemented","extension_profile":"rfad.radiation-chart/0.1"}));
    methods.insert(crate::project::solver_conditions::READ.to_owned(),
        json!({"status":"implemented","extension_profile":crate::project::solver_conditions::PROFILE}));
    methods.insert(crate::project::solver_preview::METHOD.to_owned(),
        json!({"status":"implemented","extension_profile":crate::project::solver_preview::PROFILE}));
    methods.insert(crate::project::checkpoint_sources::METHOD.to_owned(),
        json!({"status":"implemented","extension_profile":crate::project::checkpoint_sources::PROFILE}));
    for name in ["solver.latest", "solver.samples"]
    {
        methods.insert(name.to_owned(), json!({"status":"implemented","extension_profile":"rfad.solver-view/0.1"}));
    }
    for (names, profile) in [(CATALOG_METHODS, "rfad.catalog/0.1"), (PCB_SELECTION_METHODS, "rfad.pcb-selection/0.1"),
        (ARCHIVE_METHODS, ARCHIVE_EXPORT_PROFILE), (EXPORT_READS, crate::project::DRAWING_PROFILE),
        (&[PACKAGE_PREVIEW,PACKAGE_LIST,PACKAGE_READ,PACKAGE_RECEIPT],HANDOFF_PROFILE),
        (RESULT_READS, crate::project::solver_evidence::PROFILE),
        (crate::project::large_results::READS, crate::project::large_results::PROFILE),
        (crate::project::large_results::MUTATIONS, crate::project::large_results::PROFILE),
        (STUDY_READS, "rfad.project-study/0.1"), (STUDY_MUTATIONS, "rfad.project-study/0.1"),
        (RF_VALIDATION_READS, RF_VALIDATION_PROFILE), (RF_VALIDATION_MUTATIONS, RF_VALIDATION_PROFILE),
        (SWEEP_READS, crate::project::DESIGN_SWEEP_PROFILE),
        (SWEEP_MUTATIONS, crate::project::DESIGN_SWEEP_PROFILE),
        (SWEEP_SELECTION_READS, "rfad.sweep-selection/0.1"),
        (NETWORK_READS, crate::project::NETWORK_IMPORT_PROFILE),
        (MEASUREMENT_READS, crate::project::MEASUREMENT_PROFILE), (MEASUREMENT_MUTATIONS, crate::project::MEASUREMENT_PROFILE),
        (pcb_import::READS, crate::project::PCB_IMPORT_PROFILE), (pcb_import::MUTATIONS, crate::project::PCB_IMPORT_PROFILE),
        (pcb_features::READS,crate::project::pcb_features::PROFILE), (&[crate::project::pcb_features::APPLY],crate::project::pcb_features::PROFILE),
        (precision::READS,crate::project::precision::PROFILE), (&[crate::project::precision::APPLY],crate::project::precision::PROFILE),
        (crate::project::sketch::READS,crate::project::sketch::PROFILE), (&[crate::project::sketch::APPLY],crate::project::sketch::PROFILE),
        (crate::project::smart::READS,crate::project::smart::PROFILE), (&[crate::project::smart::APPLY],crate::project::smart::PROFILE),
        (crate::project::target_editor::READS,crate::project::target_editor::PROFILE),
        (&[crate::project::target_editor::APPLY],crate::project::target_editor::PROFILE)]
    {
        for name in names
        {
            methods.insert((*name).to_owned(), json!({"status":"implemented","extension_profile":profile}));
        }
    }
    methods.insert(crate::project::project_activity::METHOD.to_owned(),
        json!({"status":"implemented","extension_profile":crate::project::project_activity::PROFILE}));
    for name in MEASUREMENT_READS.iter().chain(MEASUREMENT_MUTATIONS).copied()
    {
        methods[name]["api_id"] = json!("API-022");
    }
    methods
}

fn receive_archive(workspace: &mut Workspace, method: &str, params: &Value, now: i64, has_cad_worker: bool, has_openems: bool)
    -> crate::Result<Value>
{
    if !empty(&params["context"])
    {
        return Err(Error::Schema("보존 ZIP 수신에는 빈 작업 영역 컨텍스트가 필요합니다."));
    }
    let data = &params["input"];
    if matches!(method, "archive.receive.reserve" | "archive.receive.apply")
    {
        let (key, epoch) = mutation_identity(params)?;
        if !fields(data, &["upload_id", "archive_sha256", "review_hash"])
        {
            return Err(Error::Schema("수신 ZIP의 전송 ID, ZIP 해시 및 검토 해시가 필요합니다."));
        }
        let digest = external_key(epoch, key)?;
        if workspace.has_local_request(digest)
            || workspace.receiver.projects()?.iter().any(|(_, _, project)| project.requests.contains(&digest))
        {
            return Err(Error::Conflict("같은 요청 키를 작업 영역의 다른 프로젝트 기능에 사용할 수 없습니다."));
        }
        return workspace.receiver.restore(ReceiveRequest {
            upload_id:identity(&data["upload_id"])?, archive_sha256:archive_digest(&data["archive_sha256"])?,
            review_hash:archive_digest(&data["review_hash"])?, epoch, key,
            digest:canonical_hash(&json!({"method":method,"context":{},"input":data}))?,
            apply:method == "archive.receive.apply",
        }, now);
    }
    if !fields(params, &["contract_version", "context", "input"])
    {
        return Err(Error::Schema("보존 ZIP 수신 요청의 필수가 다릅니다."));
    }
    if params["contract_version"] != VERSION
    {
        return Err(Error::Version("지원하지 않는 보존 ZIP 수신 API 버전입니다."));
    }
    let receiver = &mut workspace.receiver;
    match method
    {
        "capabilities.get" if empty(data) =>
        {
            let epoch = receiver.issue_epoch(now)?;
            let mut methods = project_methods();
            methods.extend(SWEEP_SELECTION_WORKSPACE.iter().map(|&name| {
                (name.to_owned(),json!({"status":"implemented","extension_profile":"rfad.sweep-selection/0.1"}))
            }));
            methods.extend(ARCHIVE_RECEIVE_METHODS.iter().map(|name| {
                ((*name).to_owned(), json!({"status":"implemented","extension_profile":ARCHIVE_RECEIVE_PROFILE}))
            }));
            Ok(json!({
                "contract_version":VERSION,"service_version":env!("CARGO_PKG_VERSION"),
                "profile":ARCHIVE_RECEIVE_PROFILE,"methods":methods,
                "cad_profile":{"profile":CAD_PROFILE,"runtime_configured":has_cad_worker},
                "drawing_profile":{"profile":crate::project::DRAWING_PROFILE,"preview":true,"build_formats":crate::project::DRAWING_BUILD_FORMATS},
                "handoff_profile":handoff::capabilities(),
                "pcb_import_profile":crate::project::pcb_import_capabilities(),
                "pcb_features_profile":crate::project::pcb_features::capabilities(),
                "precision_profile":crate::project::precision::capabilities(),
                "canvas_profile":crate::project::canvas_edit::capabilities(),
                "template_profile":crate::project::template::capabilities(),
                "edit_view_transport":{"profile":crate::project::EDIT_VIEW_TRANSPORT,"max_dto_bytes":crate::project::EDIT_VIEW_BYTES},
                "edit_view_pages":{"profile":crate::project::CANVAS_PAGE_PROFILE,"max_dto_bytes":crate::project::EDIT_VIEW_BYTES,
                    "max_rows":crate::project::PAGE_ROWS},
                "solver_profile":solver_capabilities(has_openems),
                "archive_receive_profile":{"profile":ARCHIVE_RECEIVE_PROFILE,"zip_bytes":ARCHIVE_RECEIVE_MAX,
                    "chunk_bytes":ARCHIVE_CHUNK_BYTES,"preview_required":true,"execution_on_restore":false},
                "project_profile":{"open_modes":["create","open","recover"],"open_result_modes":["summary"],
                    "canvas_operations":["translate"],"commands":project_commands(),"mutating_batch":false,"mutating_notification":false},
                "idempotency_policy":{"status":"implemented","mutations_enabled":true,"request_key_epoch":epoch.id,
                    "epoch_expires_at":epoch.expires_at,"receipt_retention_seconds":RETENTION_SECONDS,
                    "authority":"workspace_journal","max_receipts":MAX_RECEIPTS},
                "transport":{"framing":"ndjson","encoding":"utf-8","max_frame_bytes":MAX_FRAME,"max_batch_items":MAX_BATCH,
                    "max_string_bytes":MAX_STRING,"max_depth":MAX_DEPTH,"stdout":"protocol_only","bulk_artifacts":false},
            }))
        }
        "archive.receive.begin" if fields(data, &["bytes", "archive_sha256"]) =>
        {
            let bytes = data["bytes"].as_u64().filter(|bytes| (1..=ARCHIVE_RECEIVE_MAX).contains(bytes))
                .ok_or(Error::Resource("복원 ZIP의 크기는 1 B~64 MiB로 제한합니다."))?;
            receiver.begin(bytes, archive_digest(&data["archive_sha256"])?, now)
        }
        "archive.receive.chunk" if fields(data, &["upload_id", "offset", "content_base64"]) =>
        {
            let offset = data["offset"].as_u64()
                .filter(|offset| *offset < ARCHIVE_RECEIVE_MAX && offset % ARCHIVE_CHUNK_BYTES == 0)
                .ok_or(Error::Schema("정규 복원 청크 위치가 필요합니다."))?;
            let encoded = data["content_base64"].as_str()
                .filter(|encoded| (1..=base64_chunk_limit()).contains(&encoded.len()))
                .ok_or(Error::Resource("복원 청크의 크기는 최대 128 KiB입니다."))?;
            receiver.chunk(identity(&data["upload_id"])?, offset, encoded, now)
        }
        "archive.receive.review" if fields(data, &["upload_id"]) => receiver.review(identity(&data["upload_id"])?, now),
        "archive.receive.drop" if fields(data, &["upload_id"]) => receiver.drop_upload(identity(&data["upload_id"])?, now),
        "archive.receive.status" if fields(data, &["archive_sha256"]) => Ok(receiver.status(archive_digest(&data["archive_sha256"])?)),
        _ => Err(Error::Schema("보존 ZIP 수신에 필요한 필드와 형식을 확인하십시오.")),
    }
}

fn template_candidate_input(data: &Value, apply: bool) -> crate::Result<(Uuid,Uuid)>
{
    let mut expected_fields = crate::project::template::CANDIDATE_FIELDS.to_vec();
    if data.get("seed").is_some()
    {
        expected_fields.push("seed");
    }
    if apply
    {
        expected_fields.extend(["command_id","preview_hash"]);
    }
    if !fields(data,&expected_fields)
    {
        return Err(Error::Schema("템플릿 후보의 필수 입력을 지정하십시오."));
    }
    let expected = identity(&data["expected_revision"])?;
    let instance = identity(&data["instance_id"])?;
    if !matches!(data["mode"].as_str(),Some("explicit_geometry" | "initial_estimate"))
    {
        return Err(Error::Unsupported("지원하지 않는 템플릿 후보 방식입니다."));
    }
    if apply
    {
        identity(&data["command_id"])?;
        if !data["preview_hash"].as_str().is_some_and(valid_digest)
        {
            return Err(Error::Schema("적용에는 검토한 preview_hash가 필요합니다."));
        }
    }
    Ok((expected,instance))
}

fn tool(name: &str) -> Value
{
    let mutation = is_mutation(name);
    json!({
        "name": name, "description": format!("TraceWave 공개 API {name}."),
        "inputSchema": {
            "type":"object", "properties": {"context":{"type":"object"},"input":{"type":"object"},
                "request_key":{"type":"string"},"request_key_epoch":{"type":"string"}},
            "required":["context","input"],"additionalProperties":false,
        },
        "annotations": {"readOnlyHint": !mutation, "destructiveHint":mutation, "idempotentHint":!mutation, "openWorldHint":false}
    })
}

fn is_mutation(name: &str) -> bool
{
    is_project_mutation(name) || matches!(name, "archive.receive.reserve" | "archive.receive.apply" | "sweep.selection.apply")
}

fn is_project_mutation(name: &str) -> bool
{
    matches!(name,"job.cancel" | APPLY_COMMAND | PACKAGE_BUILD | crate::project::template::APPLY)
        || STUDY_MUTATIONS.contains(&name) || SWEEP_MUTATIONS.contains(&name) || RF_VALIDATION_MUTATIONS.contains(&name)
        || MEASUREMENT_MUTATIONS.contains(&name) || pcb_import::MUTATIONS.contains(&name) || name == crate::project::pcb_features::APPLY
        || crate::project::large_results::MUTATIONS.contains(&name) || name == crate::project::precision::APPLY
        || matches!(name,crate::project::sketch::APPLY | crate::project::smart::APPLY | crate::project::target_editor::APPLY)
        || cad_request(name) || name == ARCHIVE_BUILD || is_file_job(name)
        || solver_request(name) || SUPPORTED.iter().any(|(method, _)| *method == name)
}

fn cad_request(name: &str) -> bool
{
    CAD_METHODS.iter().any(|(method, _)| *method == name)
}

fn solver_request(name: &str) -> bool
{
    SOLVER_METHODS.iter().any(|(method, _)| *method == name)
}

fn solver_capabilities(runtime_configured: bool) -> Value
{
    json!({"analysis_profiles":[NATIVE_PCB_PROFILE,NATIVE_REFERENCE_PROFILE],"runtime_profiles":[NATIVE_RUNTIME_PROFILE],
        "runtime_configured":runtime_configured,"port_count":2,"supported_port_counts":[1,2],
        "execution_modes":["solve_and_postprocess","postprocess_only"]})
}

fn project_has_worker(project: &Project) -> bool
{
    project.has_cad_work() || project.has_pcb_import_work() || project.has_large_work() || project_has_openems(project)
}

fn project_has_openems(project: &Project) -> bool
{
    project.has_solver_work() || project.has_study_work() || project.has_design_sweep_work()
}

fn solver_reference<'a>(reference: &'a Value, identity_field: &str) -> crate::Result<(Uuid, &'a str)>
{
    if !fields(reference, &[identity_field, "content_hash"])
    {
        return Err(Error::Schema("해석 참조의 식별자와 내용해시가 필요합니다."));
    }
    let id = identity(&reference[identity_field])?;
    let digest = reference["content_hash"].as_str().filter(|digest| valid_digest(digest))
        .ok_or(Error::Integrity("해석 참조의 정규 SHA-256이 필요합니다."))?;
    Ok((id, digest))
}

pub(crate) fn measurement_reference(record: &Value) -> crate::Result<(Uuid, Uuid, &str)>
{
    if !fields(record, &["id","sha256","revision_id"])
    {
        return Err(Error::Schema("측정 기록의 고정 참조가 필요합니다."));
    }
    let digest = record["sha256"].as_str().filter(|value| valid_digest(value))
        .ok_or(Error::Schema("측정 기록의 SHA-256이 필요합니다."))?;
    Ok((identity(&record["revision_id"])?, identity(&record["id"])?, digest))
}

pub(crate) fn measurement_review_input(data: &Value) -> crate::Result<()>
{
    identity(&data["expected_revision"])?;
    crate::project::validate_measurement_draft(&data["draft_time_utc"])?;
    let parameters: &[&str] = match data["operation"].as_str()
    {
        Some("record") => &["source","pin","previous_record","name","changes","reason"],
        Some("import_record") => &["network","name","changes","reason"],
        Some("compare_record") => &["name","reason","comparison"],
        Some("align") => &["source","pin","record","name","specification"],
        _ => return Err(Error::Unsupported("지원하지 않는 측정 후보 작업입니다.")),
    };
    if !fields(&data["parameters"], parameters)
    {
        return Err(Error::Schema("측정 기록 후보의 원본, 고정 참조와 변경 입력이 필요합니다."));
    }
    Ok(())
}

pub(crate) fn measurement_comparison_query(method: &str, data: &Value) -> crate::Result<crate::project::ComparisonQuery>
{
    let query = comparison_query(method, data)?;
    for side in ["left", "right"]
    {
        let selected = &data[side];
        if !fields(selected, &["source","pin","record"])
        {
            return Err(Error::Schema("측정 비교의 고정 결과와 기록 참조가 필요합니다."));
        }
        result_source_input(&selected["source"])?;
        result_pin_input(&selected["pin"])?;
        if !selected["record"].is_null()
        {
            measurement_reference(&selected["record"])?;
        }
    }
    Ok(query)
}

pub(crate) fn result_source_input(source: &Value) -> crate::Result<()>
{
    match source["kind"].as_str()
    {
        Some("solver") if fields(source, &["kind", "artifact_id"]) =>
        {
            identity(&source["artifact_id"])?;
        }
        Some("network") if fields(source, &["kind", "dataset_id", "revision_id", "snapshot_id"]) =>
        {
            identity(&source["dataset_id"])?;
            identity(&source["revision_id"])?;
            if !source["snapshot_id"].is_null()
            {
                identity(&source["snapshot_id"])?;
            }
        }
        Some("sweep") if fields(source,&["kind","study_id","index"]) =>
        {
            identity(&source["study_id"])?;
            if source["index"].as_u64().is_none_or(|index| index >= 128)
            {
                return Err(Error::Schema("연구 후보의 순번은 0~127입니다."));
            }
        }
        Some("solver" | "network" | "sweep") | None => return Err(Error::Schema("종류에 맞는 명시적 결과 선택이 필요합니다.")),
        _ => return Err(Error::Unsupported("지원하지 않는 공개 결과 원본 종류입니다.")),
    }
    Ok(())
}

pub(crate) fn result_pin_input(pin: &Value) -> crate::Result<()>
{
    if !fields(pin, &["identity_hash", "dataset_sha256"])
        || !["identity_hash", "dataset_sha256"].iter().all(|key| pin[*key].as_str().is_some_and(valid_digest))
    {
        return Err(Error::Schema("고정 원본 조회에서 발급한 두 개의 SHA-256이 필요합니다."));
    }
    Ok(())
}

fn comparison_query(method: &str, data: &Value) -> crate::Result<crate::project::ComparisonQuery>
{
    use crate::project::{ComparisonQuery, ComplexComparison};
    let number = |field: &str| data[field].as_u64().and_then(|value| usize::try_from(value).ok());
    let range = || Ok::<_, Error>((number("offset").ok_or(Error::Resource("유효한 비교 시작 순번이 필요합니다."))?,
        number("limit").ok_or(Error::Resource("유효한 비교 페이지 크기가 필요합니다."))?));
    if matches!(method, "result.conditions" | "measurement.conditions") && fields(data, &["left", "right", "offset", "limit"])
    {
        let (offset, limit) = range()?;
        return Ok(ComparisonQuery::Conditions {offset, limit});
    }
    if !matches!(method, "result.compare" | "measurement.compare")
        || !fields(data, &["left", "right", "right_port_order", "row", "column", "frequency_policy", "offset", "limit"])
    {
        return Err(Error::Schema("비교에 필요한 원본과 범위 필드가 다릅니다."));
    }
    if data["frequency_policy"] != "exact_only"
    {
        return Err(Error::Unsupported("비교는 보존된 실제 주파수의 정확 일치를 지원합니다."));
    }
    let row = number("row").ok_or(Error::Schema("왼쪽 비교 채널의 행이 필요합니다."))?;
    let column = number("column").ok_or(Error::Schema("왼쪽 비교 채널의 열이 필요합니다."))?;
    let order = data["right_port_order"].as_array().ok_or(Error::Schema("오른쪽 포트 대응은 정수 목록이어야 합니다."))?;
    if order.len() > 12
    {
        return Err(Error::Schema("오른쪽 대응의 포트 수가 지원 범위를 벗어났습니다."));
    }
    let right_port_order = order.iter().map(|value| value.as_u64().and_then(|value| usize::try_from(value).ok())
        .ok_or(Error::Schema("오른쪽 포트 대응은 0 이상 정수 목록이어야 합니다."))).collect::<crate::Result<Vec<_>>>()?;
    let (offset, limit) = range()?;
    Ok(ComparisonQuery::Complex(ComplexComparison {channel:[row, column],right_port_order,offset,limit}))
}

fn pinned_query<'a>(method: &str, data: &'a Value) -> crate::Result<crate::project::PinnedResultQuery<'a>>
{
    use crate::project::PinnedResultQuery;
    let number = |field: &str| data[field].as_u64().and_then(|value| usize::try_from(value).ok());
    let channel = || {
        let row = number("row").ok_or(Error::Schema("복소 행렬의 행은 0 이상의 정수여야 합니다."))?;
        let column = number("column").ok_or(Error::Schema("복소 행렬의 열은 0 이상의 정수여야 합니다."))?;
        Ok::<_, Error>([row, column])
    };
    let page_limit = || number("limit").ok_or(Error::Resource("복소 표본 한 페이지에 1~201개를 지정하십시오."));
    match method
    {
        "result.page" if fields(data, &["source", "pin", "row", "column", "offset", "limit"]) =>
        {
            let offset = number("offset").ok_or(Error::Schema("시작 표본은 0 이상의 정수여야 합니다."))?;
            Ok(PinnedResultQuery::Page {channel:channel()?, offset, limit:page_limit()?})
        }
        "result.marker" if fields(data, &["source", "pin", "row", "column", "frequency_hz"]) =>
        {
            let frequency_hz = data["frequency_hz"].as_f64().ok_or(Error::Schema("마커의 주파수는 유한한 Hz 숫자여야 합니다."))?;
            Ok(PinnedResultQuery::Marker {channel:channel()?, frequency_hz})
        }
        "result.smith" if fields(data, &["source", "pin", "port", "chart", "offset", "limit"]) =>
        {
            let port = number("port").ok_or(Error::Schema("Smith 표시에 포트 순번이 필요합니다."))?;
            let chart = data["chart"].as_str().ok_or(Error::Schema("Smith 표시에 종류가 필요합니다."))?;
            let offset = number("offset").ok_or(Error::Resource("Smith 표시에 유효한 시작 표본이 필요합니다."))?;
            Ok(PinnedResultQuery::Smith {port, chart, offset, limit:page_limit()?})
        }
        _ => Err(Error::Schema("결과 조회에 필요한 선택 또는 범위 필드가 다릅니다.")),
    }
}

fn read_frames(mut source: impl BufRead, sender: mpsc::SyncSender<io::Result<Option<Vec<u8>>>>)
{
    loop
    {
        let mut frame = Vec::new();
        match (&mut source).take(MAX_FRAME as u64 + 2).read_until(b'\n', &mut frame)
        {
            Ok(0) =>
            {
                let _ = sender.send(Ok(None));
                return;
            }
            Err(error) =>
            {
                let _ = sender.send(Err(error));
                return;
            }
            Ok(_) => (),
        }
        if frame.ends_with(b"\n")
        {
            frame.pop();
            if frame.ends_with(b"\r")
            {
                frame.pop();
            }
        }
        let oversized = frame.len() > MAX_FRAME;
        if sender.send(Ok(Some(frame))).is_err() || oversized
        {
            return;
        }
    }
}

fn is_file_job(name: &str) -> bool
{
    FILE_METHODS.iter().any(|(method, _)| *method == name)
}

fn mutation_identity(params: &Value) -> crate::Result<(&str, Uuid)>
{
    if !fields(params, &["contract_version", "context", "input", "request_key", "request_key_epoch"])
    {
        return Err(Error::Schema("공개 변경 요청에 필수 필드가 필요합니다."));
    }
    if params["contract_version"] != VERSION
    {
        return Err(Error::Version("지원하지 않는 공개 API 버전입니다."));
    }
    Ok((request_key(&params["request_key"])?, identity(&params["request_key_epoch"])?))
}

fn request_key(value: &Value) -> crate::Result<&str>
{
    value.as_str()
        .filter(|key| (1..=128).contains(&key.chars().count()) && key.chars().all(|c| c >= ' '))
        .ok_or(Error::Schema("요청 키는 1~128자여야 합니다."))
}

fn archive_digest(value: &Value) -> crate::Result<&str>
{
    value.as_str().filter(|digest| valid_digest(digest))
        .ok_or(Error::Schema("보존 ZIP의 SHA-256에 소문자 16진 문자열이 필요합니다."))
}

fn archive_include_sources(data: &Value) -> crate::Result<bool>
{
    data["include_sources"].as_bool().ok_or(Error::Schema("보존 ZIP에 등록 원문의 포함 여부를 지정하십시오."))
}

fn keys_allowed(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|object| object.keys().all(|key| keys.contains(&key.as_str())))
}

fn fields(value: &Value, keys: &[&str]) -> bool
{
    keys_allowed(value, keys) && value.as_object().is_some_and(|object| object.len() == keys.len())
}

fn empty(value: &Value) -> bool
{
    value.as_object().is_some_and(Map::is_empty)
}

fn identity(value: &Value) -> crate::Result<Uuid>
{
    let id = value.as_str().and_then(|value| value.parse::<Uuid>().ok())
        .ok_or(Error::Schema("정규 UUID가 필요합니다."))?;
    if value.as_str() != Some(&id.to_string())
    {
        return Err(Error::Schema("정규 UUID가 필요합니다."));
    }
    Ok(id)
}

fn length(value: &Value) -> crate::Result<f64>
{
    value.as_f64().filter(|value| value.is_finite()).ok_or(Error::Unit("유한한 mm 값이 필요합니다."))
}

fn success(id: Value, result: Value) -> Value
{
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn domain_result(id: Value, result: crate::Result<Value>) -> Value
{
    match result
    {
        Ok(result) => success(id, result),
        Err(error) => domain_fault(id, error),
    }
}

fn fault(id: Value, code: i32, message: &str, domain: Option<&str>) -> Value
{
    let mut error = json!({"code": code, "message": message});
    if let Some(domain) = domain
    {
        error["data"] = json!({"domain_code": domain, "diagnostics": []});
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

fn domain_fault(id: Value, error: Error) -> Value
{
    let mut reason = &error;
    let mut field = None;
    while let Error::FieldContext {cause, path} = reason
    {
        field.get_or_insert(*path);
        reason = cause;
    }
    let (code, symbol) = match reason
    {
        Error::Version(_) => (1001, "E_VERSION"),
        Error::Resource(_) => (1002, "E_RESOURCE"),
        Error::Schema(_) | Error::TemplateBlocked(_) | Error::Json(_) => (1003, "E_SCHEMA"),
        Error::Conflict(_) | Error::IdempotencyConflict(_) => (1004, "E_CONFLICT"),
        Error::IdempotencyExpired(_) => (1005, "E_IDEMPOTENCY_EXPIRED"),
        Error::Io(_) => (1006, "E_DISK"),
        Error::Integrity(_) => (1007, "E_HASH"),
        Error::Unsupported(_) => (1008, "E_UNSUPPORTED"),
        Error::Unit(_) => (1009, "E_UNIT"),
        Error::Port(_) => (1013, "E_PORT"),
        Error::Geometry(_) => (1012, "E_GEOMETRY"),
        Error::Connectivity(_) => (1013, "E_CONNECTIVITY"),
        Error::MaterialUnknown(_) => (1015, "E_MATERIAL_UNKNOWN"),
        Error::MaterialRange(_) => (1016, "E_MATERIAL_RANGE"),
        Error::Solver(_) => (1017, "E_SOLVER"),
        Error::MissingArtifact(_) => (1018, "E_MISSING_ARTIFACT"),
        Error::NotFound(_) => (1019, "E_NOT_FOUND"),
        Error::Numeric(_) => (1020, "E_NUMERIC"),
        Error::Reference(_) => (1099, "E_REFERENCE"),
        Error::Cancelled(_) => (1099, "E_CANCELLED"),
        Error::FieldContext {..} => unreachable!("필드 위치를 먼저 추출했습니다."),
        Error::Diagnostic {code, ..} =>
        {
            let number = match *code
            {
                "E_VERSION" => 1001,
                "E_RESOURCE" => 1002,
                "E_SCHEMA" => 1003,
                "E_CONFLICT" => 1004,
                "E_UNIT" => 1009,
                "E_EXPR_DOMAIN" => 1010,
                "E_EXPR_CYCLE" => 1011,
                "E_GEOMETRY" => 1012,
                "E_PORT" => 1013,
                "E_UNSUPPORTED" => 1008,
                _ => 1099,
            };
            (number, *code)
        }
    };
    let text = reason.to_string();
    let message = text.split_once(' ').map_or(text.as_str(), |(_, detail)| detail);
    let mut frame = fault(id, code, message, Some(symbol));
    let mut details = match reason
    {
        Error::TemplateBlocked(issues) => json!({"issues": issues}),
        Error::Diagnostic {details,..} => details.clone(),
        _ => json!({}),
    };
    if let Some(path) = field
    {
        details["field_path"] = json!(path);
    }
    frame["error"]["data"]["diagnostics"] = json!([{
        "code": symbol, "severity": "blocking", "message_ko": message, "entity_ids": [],
        "field_paths": [], "details": details, "suggested_actions": ["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],
        "recoverable": !matches!(code, 1001 | 1007),
    }]);
    frame
}

fn base64_chunk_limit() -> usize
{
    ARCHIVE_CHUNK_BYTES.div_ceil(3) as usize * 4
}

fn bounded_frame(message: &Value, transport: Transport) -> bool
{
    if transport == Transport::JsonRpc
    {
        if let Some(calls) = message.as_array()
        {
            return calls.iter().all(|call| bounded(call, 1, large_request_string(call, transport)));
        }
    }
    bounded(message, 0, large_request_string(message, transport))
}

fn large_request_string(call: &Value, transport: Transport) -> Option<(&Value,usize)>
{
    let params = &call["params"];
    let (method, data) = match transport
    {
        Transport::JsonRpc => (call["method"].as_str()?, &params["input"]),
        Transport::Mcp if call["method"] == "tools/call" => (params["name"].as_str()?, &params["arguments"]["input"]),
        _ => return None,
    };
    match method
    {
        "archive.receive.chunk" => data.get("content_base64").map(|value| (value,base64_chunk_limit())),
        "pcb.import.chunk" => data.get("content_base64")
            .map(|value| (value,crate::project::PCB_IMPORT_CHUNK_BYTES.div_ceil(3) * 4)),
        "measurement.attachment.add" => data.get("content_base64")
            .map(|value| (value,crate::project::MAX_MEASUREMENT_ATTACHMENT_BYTES.div_ceil(3) * 4)),
        "network.preview" | "network.apply" if data["operation"] == "import" => data["parameters"].get("source_base64")
            .map(|value| (value,crate::project::MAX_NETWORK_IMPORT_BYTES.div_ceil(3) * 4)),
        "sweep.rank" => data["process_samples"].get("text").map(|value| (value,crate::project::MAX_PROCESS_CSV_BYTES)),
        "measurement.preview" | "measurement.apply" if data["operation"] == "import_record" =>
            data["parameters"]["network"].get("source_base64")
                .map(|value| (value,crate::project::MAX_NETWORK_IMPORT_BYTES.div_ceil(3) * 4)),
        _ => None,
    }
}

fn bounded(value: &Value, depth: usize, chunk: Option<(&Value,usize)>) -> bool
{
    if depth > MAX_DEPTH
    {
        return false;
    }
    match value
    {
        Value::String(string) =>
            string.len() <= MAX_STRING || chunk.is_some_and(|(large,limit)| std::ptr::eq(large, value) && string.len() <= limit),
        Value::Array(values) => values.iter().all(|value| bounded(value, depth + 1, chunk)),
        Value::Object(values) => values.iter().all(|(key, value)| {
            key.len() <= MAX_STRING && bounded(value, depth + 1, chunk)
        }),
        Value::Number(_) => canonical_bytes(value).is_ok(),
        _ => true,
    }
}

struct WireValue(Value);

/// @brief 파일의 JSON 대응표에서도 중복 키가 앞선 입력을 덮지 못하게 한다.
pub(crate) fn unique_json(bytes: &[u8]) -> crate::Result<Value>
{
    Ok(serde_json::from_slice::<WireValue>(bytes)?.0)
}

impl<'de> Deserialize<'de> for WireValue
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error>
    {
        deserializer.deserialize_any(WireVisitor).map(Self)
    }
}

struct WireVisitor;

impl<'de> Visitor<'de> for WireVisitor
{
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result
    {
        formatter.write_str("중복 키가 없는 JSON")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E>
    {
        Ok(value.into())
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E>
    {
        Ok(value.into())
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E>
    {
        Ok(value.into())
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E>
    {
        serde_json::Number::from_f64(value).map(Value::Number)
            .ok_or_else(|| E::custom("유한한 JSON 숫자가 필요합니다."))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E>
    {
        Ok(value.into())
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E>
    {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error>
    {
        let mut values = Vec::new();
        while let Some(WireValue(value)) = sequence.next_element()?
        {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<Value, A::Error>
    {
        let mut values = Map::new();
        while let Some((key, WireValue(value))) = object.next_entry::<String, WireValue>()?
        {
            if values.insert(key, value).is_some()
            {
                return Err(de::Error::custom("중복 JSON 객체 키입니다."));
            }
        }
        Ok(Value::Object(values))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 실행기 없는 캠페인의 판정 해시와 공개 재전송을 프로세스 재시작 뒤에도 검증한다.
    #[test]
    fn rf_validation_preserves_review_report_and_receipts()
    {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("독립 검증 프로젝트");
        let project_id = Uuid::new_v4();
        let revision = Uuid::new_v4();
        let document = json!({"schema_version": "rfad.project/0.6", "project_id": project_id, "revision_id": revision,
            "parent_revision_ids": [], "metadata": {"name": "독립 검증 프로젝트"},
            "frames": {"world": {"handedness": "right", "translation_si": [0.0, 0.0, 0.0],
                "rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]}}});
        let project = Project::create(&path, &document).unwrap();
        let mut session = Session::new(project, Transport::JsonRpc);
        let epoch = session.project_mut().issue_epoch(100).unwrap().id;
        let read = |input| json!({"contract_version": VERSION, "context": {"project_id": project_id}, "input": input});
        let request = |input, key|
        {
            let mut request = read(input);
            request["request_key"] = json!(key);
            request["request_key_epoch"] = json!(epoch);
            request
        };
        let preview = session.rpc(json!(1), "rf.validation.preview", &read(json!({
            "expected_revision": revision, "name": "빈 합성 사례"
        })), 101);
        assert_eq!(preview["result"]["execution_available"], false);
        let create = request(json!({"expected_revision": revision, "name": "빈 합성 사례",
            "review_hash": preview["result"]["review_hash"]}), "고정 검증 접수");
        let created = session.rpc(json!(2), "rf.validation.create", &create, 102);
        let id = &created["result"]["validation_id"];
        assert!(id.is_string(), "{created}");
        assert_eq!(session.project().snapshots().count(), 1);
        let advance = request(json!({"validation_id": id, "case_id": "dipole-1", "phase": "plan"}), "실행기 없음");
        let blocked = session.rpc(json!(3), "rf.validation.advance", &advance, 103);
        assert_eq!(blocked["error"]["data"]["domain_code"], "E_VERSION");
        let assess = request(json!({"validation_id": id}), "판정 접수");
        let first = session.rpc(json!(4), "rf.validation.assess", &assess, 104)["result"].clone();
        assert_eq!(first["status"], "partial_evidence");
        let report = read(json!({"validation_id": id, "report_id": first["report_id"]}));
        drop(session);
        let mut session = Session::new(Project::open(&path).unwrap(), Transport::JsonRpc);
        assert_eq!(session.rpc(json!(5), "rf.validation.assess", &assess, 105)["result"], first);
        let mut reopened = session.rpc(json!(6), "rf.validation.get", &report, 106)["result"].clone();
        assert_eq!(reopened["rows"].as_array().unwrap().len(), 9);
        assert_eq!(reopened["assessment_hash"], first["assessment_hash"]);
        reopened["assessment_hash"] = Value::Null;
        assert_eq!(json!(canonical_hash(&reopened).unwrap()), first["assessment_hash"]);
        let artifact = path.join(first["artifact"]["uri"].as_str().unwrap());
        let mut bytes = std::fs::read(&artifact).unwrap();
        bytes[0] = b' ';
        std::fs::write(artifact, bytes).unwrap();
        let corrupt = session.rpc(json!(7), "rf.validation.get", &report, 107);
        assert_eq!(corrupt["error"]["data"]["domain_code"], "E_HASH");

        let executable = directory.path().join(format!("openEMS{}", std::env::consts::EXE_SUFFIX));
        let transform = executable.with_file_name(format!("nf2ff{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&executable, b"openEMS fixture identity").unwrap();
        std::fs::write(&transform, b"nf2ff fixture identity").unwrap();
        session.openems = Some(executable.clone());
        let input = json!({"expected_revision": revision, "name": "시간 예산 경계"});
        let preview = session.rpc(json!(8), "rf.validation.preview", &read(input.clone()), 108);
        let mut input = input;
        input["review_hash"] = preview["result"]["review_hash"].clone();
        let created = session.rpc(json!(9), "rf.validation.create", &request(input, "시간 예산 접수"), 109);
        let id = &created["result"]["validation_id"];
        assert!(id.is_string(), "{created}");
        let plan = request(json!({"validation_id": id, "case_id": "dipole-1", "phase": "plan"}), "첫 예약");
        let accepted = session.rpc(json!(10), "rf.validation.advance", &plan, 110);
        assert_eq!(accepted["result"]["phase"], "plan");
        std::fs::write(&transform, b"changed nf2ff identity").unwrap();
        let advance = request(json!({"validation_id": id, "case_id": "dipole-2", "phase": "plan"}), "새 예약");
        let changed = session.rpc(json!(11), "rf.validation.advance", &advance, 111);
        assert_eq!(changed["error"]["data"]["domain_code"], "E_VERSION");
        std::fs::write(&transform, b"nf2ff fixture identity").unwrap();
        let exceeded = session.rpc(json!(12), "rf.validation.advance", &advance, 10911);
        assert_eq!(exceeded["error"]["data"]["domain_code"], "E_RESOURCE");
        assert_eq!(session.rpc(json!(13), "rf.validation.advance", &plan, 10911)["result"], accepted["result"]);
        let view = session.rpc(json!(14), "rf.validation.get", &read(json!({"validation_id": id, "report_id": null})), 10911);
        assert_eq!(view["result"]["usage"]["native_solves"]["value"], 0);
        assert_eq!(view["result"]["usage"]["worker_calls"]["value"], 0);
        assert_eq!(view["result"]["usage"]["wall_seconds"]["value"], 10801);
        assert!(view["result"]["cases"][1]["phase_states"].as_object().unwrap().is_empty());
    }

    /// @brief 설계 검증의 접수 개정과 영수증을 다음 편집 및 재시작 이후에도 보존한다.
    #[test]
    fn design_validation_uses_the_admitted_revision_after_edit()
    {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("설계 검증 원본");
        let document: Value = serde_json::from_slice(include_bytes!("../tests/fixtures/initial.json")).unwrap();
        let project = Project::create(&path, &document).unwrap();
        let (project_id, revision) = (project.id(), project.head());
        let revision_hash = canonical_hash(&document).unwrap();
        let mut session = Session::new(project, Transport::JsonRpc);
        let epoch = session.project_mut().issue_epoch(100).unwrap().id;
        let envelope = |input, key| json!({"contract_version":VERSION,"context":{"project_id":project_id},
            "input":input,"request_key":key,"request_key_epoch":epoch});
        let request = envelope(json!({"expected_revision":revision,"purpose":"geometry","profile":"rfad.design/0.1"}), "검증 접수");
        let admitted = session.rpc(json!(1), "design.validate", &request, 101);
        let job = admitted["result"]["job_id"].as_str().unwrap().parse().unwrap();
        assert_eq!(admitted["result"]["state"], "queued");
        let moved = session.rpc(json!(2), "canvas.apply", &envelope(json!({"expected_revision":revision,
            "command_id":Uuid::new_v4(),"operation":"translate",
            "values":{"id":Uuid::from_u128(3),"dx_mm":1,"dy_mm":0}}), "검증 뒤 편집"), 102);
        assert!(moved.get("result").is_some(), "{moved}");
        assert_ne!(session.project().head(), revision);
        session.project_mut().run_pending(103).unwrap();
        let status = session.project().job_status(job, 0).unwrap();
        let result = &status["events"][2]["operation_result"];
        assert_eq!(result["revision_id"], json!(revision));
        assert_eq!(result["revision_hash"], revision_hash);
        assert_eq!(result["input_status"], "valid", "{status}");
        assert_eq!(result["solver_ready"], false);
        assert_eq!(result["validation_scope"], "input_only");
        assert_eq!(result["next_validation"], "geometry.build");
        assert_eq!(session.project().saved_revision(), revision);
        drop(session);

        let mut reopened = Session::new(Project::open(&path).unwrap(), Transport::JsonRpc);
        assert_eq!(reopened.rpc(json!(1), "design.validate", &request, 104), admitted);
        assert_eq!(reopened.project().job_status(job, 0).unwrap(), status);
        let changed = envelope(json!({"expected_revision":revision,"purpose":"step","profile":"rfad.design/0.1"}), "검증 접수");
        assert_eq!(reopened.rpc(json!(3), "design.validate", &changed, 105)["error"]["data"]["domain_code"], "E_CONFLICT");
        let stale = envelope(request["input"].clone(), "새로 접수");
        assert_eq!(reopened.rpc(json!(4), "design.validate", &stale, 106)["error"]["data"]["domain_code"], "E_CONFLICT");
    }

    #[test]
    fn queued_cancel_preserves_original_receipt_and_saved_revision()
    {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("대기 취소");
        let document = serde_json::from_slice(include_bytes!("../tests/fixtures/initial.json")).unwrap();
        let project = Project::create(&path, &document).unwrap();
        let project_id = project.id();
        let expected_revision = project.head();
        let mut session = Session::new(project, Transport::JsonRpc);
        let epoch = session.project_mut().issue_epoch(100).unwrap();
        let start = session.rpc(json!("admit"), "snapshot.create", &json!({
            "contract_version":VERSION,"context":{"project_id":project_id},
            "input":{"expected_revision":expected_revision,"description":"취소할 스냅샷"},
            "request_key":"대기 중","request_key_epoch":epoch.id,
        }), 101);
        let id = start["result"]["job_id"].clone();
        let cancel = json!({"jsonrpc":"2.0","id":"취소","method":"job.cancel","params":{
            "contract_version":VERSION,"context":{},"input":{"job_id":id,"reason":"작업 종료"},
            "request_key":"미시작 작업 취소","request_key_epoch":epoch.id,
        }});
        let raw = canonical_bytes(&cancel).unwrap();
        let cancelled = session.frame(&raw, 102).unwrap();
        assert_eq!(cancelled["result"], json!({"job_id":id,"state":"cancelled","events_cursor":3}));
        session.project_mut().run_pending(103).unwrap();
        assert!(!path.join("snapshots").exists());
        drop(session);

        let mut session = Session::new(Project::open(&path).unwrap(), Transport::JsonRpc);
        assert_eq!(session.frame(&raw, 104).unwrap(), cancelled);
        assert_eq!(session.project().saved_revision(), expected_revision);
        let details = session.project().job_status(identity(&id).unwrap(), 1).unwrap();
        assert_eq!(details["events"][0]["state"], "cancel_requested");
        assert_eq!(details["events"][0]["reason"], "작업 종료");
        assert_eq!(details["events"][1]["state"], "cancelled");
        let mut changed = cancel;
        changed["params"]["input"]["reason"] = json!("같은 키의 다른 내용");
        assert_eq!(session.frame(&canonical_bytes(&changed).unwrap(), 104).unwrap()["error"]["data"]["domain_code"], "E_CONFLICT");
        assert_eq!(session.frame(&raw, 102 + RETENTION_SECONDS).unwrap()["error"]["data"]["domain_code"], "E_IDEMPOTENCY_EXPIRED");
    }

    #[test]
    fn public_receipt_expires_after_the_original_acceptance()
    {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("요청 만료");
        let document = serde_json::from_slice(include_bytes!("../tests/fixtures/initial.json")).unwrap();
        let project = Project::create(&path, &document).unwrap();
        let project_id = project.id();
        let expected_revision = project.head();
        let mut session = Session::new(project, Transport::JsonRpc);
        let epoch = session.project_mut().issue_epoch(100).unwrap();
        let request = json!({"jsonrpc":"2.0","id":"한글","method":"canvas.apply","params":{
            "contract_version":VERSION,"context":{"project_id":project_id},
            "input":{"expected_revision":expected_revision,"command_id":Uuid::new_v4(),
                "operation":"translate","values":{"id":Uuid::from_u128(3),"dx_mm":1,"dy_mm":0}},
            "request_key":"비교 접수 키","request_key_epoch":epoch.id,
        }});
        let raw = canonical_bytes(&request).unwrap();
        let accepted_at = 200;
        let applied = session.frame(&raw, accepted_at).unwrap();
        assert!(applied.get("result").is_some(), "{applied}");
        let later = 100 + RETENTION_SECONDS;
        let new_epoch = session.project_mut().issue_epoch(later).unwrap();
        assert_ne!(new_epoch.id, epoch.id);
        assert_eq!(session.frame(&raw, later).unwrap(), applied);
        let expired = session.frame(&raw, accepted_at + RETENTION_SECONDS).unwrap();
        assert_eq!(expired["error"]["data"]["domain_code"], "E_IDEMPOTENCY_EXPIRED");
        assert_eq!(session.project().head().to_string(), applied["result"]["new_revision"].as_str().unwrap());
        assert_eq!(session.project().history_status().undo_count, 1);
        assert_eq!(session.frame(br#"{"method":"ping","method":"canvas.apply"}"#, later)
            .unwrap()["error"]["code"], -32700);
    }

    #[test]
    fn workspace_cancelled_creation_leaves_no_project_after_restart()
    {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("생성 취소");
        let mut session = Session::new_workspace(&path, Transport::JsonRpc).unwrap();
        let capability = session.rpc(json!("cap"), "capabilities.get", &json!({
            "contract_version":VERSION,"context":{},"input":{},
        }), 100);
        let epoch = &capability["result"]["idempotency_policy"]["request_key_epoch"];
        let create = json!({"contract_version":VERSION,"context":{},"request_key":"생성","request_key_epoch":epoch,
            "input":{"path":"projects/취소할 프로젝트","open_mode":"create","name":"취소할 프로젝트"}});
        let task = session.rpc(json!("new"), "project.open", &create, 101);
        assert_eq!(task["result"]["state"], "queued");
        let job = &task["result"]["job_id"];
        let cancel = json!({"contract_version":VERSION,"context":{},"request_key":"취소","request_key_epoch":epoch,
            "input":{"job_id":job,"reason":"게시 전 종료"}});
        let cancelled = session.rpc(json!("cancel"), "job.cancel", &cancel, 102);
        assert_eq!(cancelled["result"]["state"], "cancelled");
        drop(session);

        let mut session = Session::new_workspace(&path, Transport::JsonRpc).unwrap();
        session.drive_jobs().unwrap();
        assert_eq!(session.rpc(json!("new"), "project.open", &create, 103), task);
        assert_eq!(session.rpc(json!("cancel"), "job.cancel", &cancel, 103), cancelled);
        let status = session.rpc(json!("info"), "job.status", &json!({
            "contract_version":VERSION,"context":{},"input":{"job_id":job,"cursor":1},
        }), 103);
        assert_eq!(status["result"]["events"][0]["state"], "cancel_requested");
        assert_eq!(status["result"]["events"][1]["state"], "cancelled");
        assert!(!path.join("projects").exists());
    }
}
