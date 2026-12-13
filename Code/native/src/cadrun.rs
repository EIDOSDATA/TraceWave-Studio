//! @brief 저장한 원본을 OCCT 작업자 입력으로 투영하고 검증한 출력만 게시한다.

use crate::canonical::sha256;
use crate::inspection::length_mm;
use crate::jobs::CadPurpose;
use crate::mesh::{CAD_PROFILE, validate_mesh_bytes};
use crate::native_process::WorkerProcess;
use crate::project::read_limited;
use crate::{Error, Project, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use time::OffsetDateTime;
use uuid::Uuid;

mod reception;
mod placement;
pub(crate) use placement::check_publication as validate_step_placement;
mod physical;
mod step_input;
pub(crate) use step_input::selected_step;
pub(crate) use reception::{StepSource, validate_report as validate_step_report};
pub(crate) use physical::drawing_surfaces;

const FILE_LIMIT: u64 = 64 * 1024 * 1024;
const CAD_PACKAGE_LIMIT: u64 = 128 * 1024 * 1024;
const ASSEMBLY_LIMIT: u64 = 128 * 1024 * 1024;
const CAD_LIMIT: Duration = Duration::from_secs(120);
const STEP_INSPECTION_LIMIT: Duration = Duration::from_secs(20);

/// @brief 사용자 STEP 원본을 검토용 이름·청크·SHA-256과 동일한 바이트로 고정한다.
pub(crate) fn prepare_step(name: &Value, chunks: &Value) -> Result<(Value, Vec<u8>)>
{
    step_input::prepare(name, chunks)
}

/// @brief 보존한 STEP을 읽고 파일 이름, 청크, 해시 및 바이트 계약을 다시 확인한다.
pub(crate) fn saved_step_bytes(source: &Value) -> Result<Vec<u8>>
{
    step_input::decode(source)
}

/// @brief 물리 구성의 전체 봉인 STEP 원본 합계를 검증한다.
pub(crate) fn validate_saved_step_sources(setup: &Value) -> Result<()>
{
    step_input::check_sources(setup)
}

/// @brief 파일을 작업 폴더에 고정하고 같은 네이티브 실행 경계에서 단일 STEP을 확인한다.
pub(crate) fn inspect_step(executable: &Path, bytes: &[u8], worker_hash: &str) -> Result<Value>
{
    let executable = executable.canonicalize()?;
    if cad_worker_digest(&executable)? != worker_hash
    {
        return Err(Error::Integrity("검토에 접수한 OCCT 작업자의 해시가 다릅니다."));
    }
    let stage = tempfile::Builder::new().prefix("tracewave-step-").tempdir()?;
    let input = stage.path().join("source.step");
    let output = stage.path().join("inspection.json");
    fs::write(&input, bytes)?;
    let mut process = CadProcess::start(&executable, &["inspect-step"], &input, &output, stage.path())?;
    while !process.ready_within(STEP_INSPECTION_LIMIT)?
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    if read_limited(&input, 48 * 1024)? != bytes || cad_worker_digest(&executable)? != worker_hash
    {
        return Err(Error::Integrity("STEP 검토 원본 또는 작업자가 실행 중 변경됐습니다."));
    }
    let mut result: Value = serde_json::from_slice(&read_limited(&output, 256 * 1024)?)?;
    if !matches!(result["shape"].as_str(), Some("single_solid" | "assembly"))
        || !step_input::valid_length_units(&result)
        || result["unit"] != "mm" || result["valid_brep"] != true
    {
        return Err(Error::Integrity("OCCT의 외부 STEP 미리보기 결과가 검토 계약과 다릅니다."));
    }
    result["sha256"] = json!(sha256(bytes));
    Ok(result)
}

impl Project
{
    /// @brief 저장 개정에 고정한 네이티브 CAD 작업을 실행하고 게시 매니페스트 경로를 반환한다.
    pub fn build_cad(&self, executable: &Path) -> Result<PathBuf>
    {
        let revision = self.saved_revision();
        let source = self.read_revision(revision)?;
        let source_hash = canonical_hash(&source)?;
        let snapshot = json!({
            "project_id":self.id(),"revision_id":revision,"snapshot_id":Uuid::new_v4(),
            "content_hash":source_hash,"schema_version":source["schema_version"],
            "canonical_version":"rfad.canonical/1.0","sealed_at":OffsetDateTime::now_utc().unix_timestamp(),
        });
        let mut task = CadTask::launch(&self.root, executable, snapshot, source, Uuid::new_v4(), None, CadPurpose::Geometry)?;
        while !task.ready()?
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        task.publish(&self.root, &format!("projects/{}", self.id()), CadPurpose::Geometry)
    }
}

/// @brief 고정 개정과 별도 스테이징을 소유하는 실행 중 OCCT 작업이다.
pub(crate) struct CadTask
{
    process: CadProcess,
    stage: tempfile::TempDir,
    executable: PathBuf,
    worker_hash: String,
    snapshot: Value,
    source: Value,
    run: Uuid,
    worker_input: Value,
    maps: Value,
    input_hash: String,
    verification: Option<Value>,
    cancellation: Option<Instant>,
}

impl CadTask
{
    pub fn launch(root: &Path, executable: &Path, snapshot: Value, source: Value, run: Uuid, expected_worker: Option<&str>, purpose: CadPurpose)
        -> Result<Self>
    {
        Self::launch_inner(root,executable,snapshot,source,run,expected_worker,purpose,None)
    }

    pub fn verify(root: &Path, executable: &Path, step: StepSource, run: Uuid, expected_worker: &str) -> Result<Self>
    {
        Self::launch_inner(root,executable,step.snapshot,step.document,run,Some(expected_worker),step.purpose,Some((step.binding,step.files)))
    }

    fn launch_inner(root: &Path, executable: &Path, snapshot: Value, source: Value, run: Uuid, expected_worker: Option<&str>,
        purpose: CadPurpose, verification: Option<(Value, [Vec<u8>; 2])>) -> Result<Self>
    {
        let executable = executable.canonicalize()?;
        let worker_hash = cad_worker_digest(&executable)?;
        if expected_worker.is_some_and(|expected| expected != worker_hash)
        {
            return Err(Error::Integrity("접수한 CAD 작업자의 해시가 달라졌습니다."));
        }
        let (worker_input, maps) = projection(&source, &snapshot, run, purpose)?;
        let raw = canonical_bytes(&worker_input)?;
        if expected_worker.is_some() && raw.len() > 128 * 1024
        {
            return Err(Error::Resource("공개 CAD 작업자 입력의 크기가 128 KiB를 초과했습니다."));
        }
        let input_hash = sha256(&raw);
        let stage = tempfile::Builder::new().prefix("cad-").tempdir_in(root)?;
        let input = stage.path().join("input.json");
        let output = stage.path().join("output");
        fs::write(&input, &raw)?;
        fs::create_dir(&output)?;
        step_input::stage(stage.path(),&source,&worker_input)?;
        let (verification, args) = if let Some((binding,[step,brep])) = verification
        {
            fs::write(stage.path().join("model.step"),step)?;
            fs::write(stage.path().join("model.brep"),brep)?;
            (Some(binding),&["verify"][..])
        }
        else
        {
            (None,&[][..])
        };
        let process = CadProcess::start(&executable, args, &input, &output, stage.path())?;
        Ok(Self {stage, process, executable, worker_hash, snapshot, source, run, worker_input, maps, input_hash,
            verification, cancellation:None})
    }

    pub fn pid(&self) -> u32
    {
        self.process.child.id()
    }

    pub fn ready(&mut self) -> Result<bool>
    {
        let ready = self.process.ready()?;
        let mut total = 0;
        let mut files = 0;
        for entry in fs::read_dir(self.stage.path().join("output"))?
        {
            let entry = entry?;
            let metadata = match entry.metadata()
            {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            if !metadata.is_file() || metadata.len() > FILE_LIMIT
            {
                return Err(Error::Resource("CAD 스테이징은 상한 이내의 일반 파일만 허용합니다."));
            }
            files += 1;
            total += metadata.len();
            if files > 16 || total > CAD_PACKAGE_LIMIT
            {
                return Err(Error::Resource("CAD 결과 묶음의 파일 수 또는 크기가 상한을 초과했습니다."));
            }
        }
        if fs::metadata(self.stage.path().join("stderr.log"))?.len() > 1024 * 1024
        {
            return Err(Error::Resource("CAD 작업자의 오류 기록이 1 MiB를 초과했습니다."));
        }
        Ok(ready)
    }

    pub fn stop(&mut self) -> Result<bool>
    {
        self.process.stop()
    }

    pub fn request_cancel(&mut self, now: Instant)
    {
        self.cancellation = Some(now);
    }

    pub fn reap_ms(&self) -> Option<f64>
    {
        self.cancellation.map(|time| time.elapsed().as_secs_f64() * 1000.0)
    }

    pub fn publish(self, root: &Path, project_path: &str, purpose: CadPurpose) -> Result<PathBuf>
    {
        if self.worker_hash != cad_worker_digest(&self.executable)?
        {
            return Err(Error::Integrity("실행 중 CAD 작업자 파일이 바뀌었습니다."));
        }
        step_input::verify_stage(self.stage.path(),&self.worker_input)?;
        if let Some(binding) = &self.verification
        {
            return self.publish_verification(root,project_path,binding);
        }
        let Self { stage, worker_hash, snapshot, source, run, worker_input, mut maps, input_hash, .. } = self;
        let output = stage.path().join("output");
        let mesh_bytes = read_limited(&output.join("mesh.json"), 16 * 1024 * 1024)?;
        let drills: Vec<_> = worker_input["shapes"].as_array().into_iter().flatten()
            .filter(|entity| entity["kind"] == "via")
            .chain(["cutouts","holes"].into_iter().flat_map(|field| worker_input["mechanical"][field].as_array().into_iter().flatten()))
            .map(|entity| &entity["id"]).collect();
        if !drills.is_empty()
        {
            let mesh_json: Value = serde_json::from_slice(&mesh_bytes)?;
            bind_drilled_sources(&mut maps, &mesh_json, &drills)?;
        }
        let bodies = validate_mesh_bytes(&mesh_bytes, &snapshot, run, serde_json::from_value(maps.clone())?)?;
        let validation: Value = serde_json::from_slice(&read_limited(&output.join("validation.json"), 1024 * 1024)?)?;
        if validation["status"] != "passed_same_kernel" || validation["run_id"] != json!(run)
            || validation["body_count"].as_u64() != Some(bodies.len() as u64)
        {
            return Err(Error::Integrity("CAD 재수신 검증이 실행이나 표시 몸체와 다릅니다."));
        }
        step_input::check_report(&worker_input,&validation)?;
        placement::check_publication(&maps, &validation)?;
        let mut sidecar = json!({
            "schema":"rfad.step-sidecar/0.1","profile":CAD_PROFILE,"unit":"mm",
            "status":"generated_unverified","snapshot":snapshot,"run_id":run,
            "source_semantics":source,"body_map":maps,"projection_sha256":input_hash,
            "verification":validation,
        });
        if purpose == CadPurpose::Step || source["extensions"].get("rfad.physical_setup").is_some()
        {
            sidecar["omissions"] = worker_input["omissions"].clone();
        }
        if let Some(reception) = validation.get("environment_sources")
        {
            sidecar["environment_sources"] = reception.clone();
        }
        fs::write(output.join("sidecar.json"), canonical_bytes(&sidecar)?)?;
        let relative = format!("{project_path}/artifacts/{run}");
        crate::archive::validate_path(&relative)?;
        let mut artifacts = Vec::new();
        for (file, role, kind) in [
            ("model.step", "step", "model/step"),
            ("model.brep", "brep", "application/vnd.opencascade.brep"),
            ("mesh.json", "display_mesh", "application/json"),
            ("validation.json", "validation", "application/json"),
            ("sidecar.json", "sidecar", "application/json"),
        ]
        {
            let bytes = read_limited(&output.join(file), FILE_LIMIT)?;
            if bytes.is_empty() || (role == "step" && !step_ap242(&bytes))
            {
                return Err(Error::Integrity("CAD 출력이 비었거나 STEP AP242 형식이 다릅니다."));
            }
            artifacts.push(json!({
                "artifact_id":Uuid::new_v4(),"uri":format!("{relative}/{file}"),
                "sha256":sha256(&bytes),"bytes":bytes.len(),"producer":"tracewave-cad-worker",
                "role":role,"media_type":kind,"run_id":run,"snapshot_id":snapshot["snapshot_id"],
                "status":"generated_unverified","profile_id":CAD_PROFILE,
            }));
        }
        let mut manifest = json!({
            "schema":"rfad.cad-manifest/0.1","status":"generated_unverified","run_id":run,
            "snapshot":snapshot,"input_sha256":input_hash,"artifacts":artifacts,
            "runtime":{"engine":"OCCT","version":validation["occt"],"worker_sha256":worker_hash},
        });
        if purpose == CadPurpose::Step
        {
            manifest["projection_purpose"] = json!(purpose.as_str());
        }
        fs::write(output.join("manifest.json"), canonical_bytes(&manifest)?)?;
        let path = root.join(&relative);
        fs::create_dir_all(path.parent().expect("CAD 게시 경로에 상위 폴더가 필요합니다."))?;
        fs::rename(output, &path)?;
        Ok(path.join("manifest.json"))
    }
}

impl Project
{
    /// @brief 지정한 외부 부품의 원본과 중첩 조립 STEP을 현재 저장 개정에 함께 게시한다.
    pub fn assemble_cad(&self, executable: &Path, request: &Path) -> Result<PathBuf>
    {
        let executable = executable.canonicalize()?;
        let worker_hash = sha256(&read_limited(&executable, FILE_LIMIT)?);
        let request = request.canonicalize()?;
        let base = request.parent().ok_or(Error::Schema("조립 요청에 상위 폴더가 필요합니다."))?;
        let source_bytes = read_limited(&request, 1024 * 1024)?;
        let mut input: Value = serde_json::from_slice(&source_bytes)?;
        if input["schema"] != "tracewave.cad-assembly/0.1"
        {
            return Err(Error::Version("지원하지 않는 조립 요청 형식입니다."));
        }
        let parts = input["parts"].as_array_mut().filter(|items| (1..128).contains(&items.len()))
            .ok_or(Error::Resource("조립에 외부 부품 한 개 이상이 필요합니다."))?;
        let revision = self.saved_revision();
        let source_hash = canonical_hash(&self.read_revision(revision)?)?;
        let stage = tempfile::tempdir_in(&self.root)?;
        let originals = stage.path().join("originals");
        fs::create_dir(&originals)?;
        let mut references = Vec::with_capacity(parts.len());
        let mut remaining = ASSEMBLY_LIMIT;
        for (index, part) in parts.iter_mut().enumerate()
        {
            let uri = part["uri"].as_str().ok_or(Error::Schema("외부 STEP의 상대 경로가 필요합니다."))?;
            let path = assembly_part(base, uri)?;
            let bytes = read_limited(&path, FILE_LIMIT.min(remaining))?;
            if bytes.is_empty()
            {
                return Err(Error::Schema("외부 STEP 부품이 비었습니다."));
            }
            remaining -= bytes.len() as u64;
            let copied = format!("originals/{index}.step");
            fs::write(stage.path().join(&copied), &bytes)?;
            references.push(json!({
                "id":part["id"],"source_uri":uri,"uri":copied,"bytes":bytes.len(),"sha256":sha256(&bytes),
            }));
            part["uri"] = json!(copied);
        }
        let input_path = stage.path().join("input.json");
        let projected = canonical_bytes(&input)?;
        fs::write(&input_path, &projected)?;
        let output = stage.path().join("output");
        fs::create_dir(&output)?;
        run_worker(&executable, &["assemble"], &input_path, &output, stage.path())?;
        if worker_hash != sha256(&read_limited(&executable, FILE_LIMIT)?)
        {
            return Err(Error::Integrity("실행 중 CAD 작업자 파일이 바뀌었습니다."));
        }
        let step = read_limited(&output.join("assembly.step"), FILE_LIMIT)?;
        let validation = read_limited(&output.join("assembly-validation.json"), 4 * 1024 * 1024)?;
        let checked: Value = serde_json::from_slice(&validation)?;
        if !step_ap242(&step) || checked["status"] != "passed_same_kernel"
            || checked["placement_count"].as_u64().is_none_or(|count| count == 0)
        {
            return Err(Error::Integrity("조립 STEP 또는 재수신 검증 자료가 유효하지 않습니다."));
        }
        for (index, reference) in references.iter().enumerate()
        {
            let bytes = read_limited(&originals.join(format!("{index}.step")), FILE_LIMIT)?;
            if reference["sha256"].as_str() != Some(&sha256(&bytes))
            {
                return Err(Error::Integrity("작업 중 외부 STEP 사본이 바뀌었습니다."));
            }
        }
        let run = Uuid::new_v4();
        let path = self.root.join("projects").join(self.id().to_string()).join("artifacts").join(run.to_string());
        let files = [("request.json", &source_bytes), ("input.json", &projected),
            ("assembly.step", &step), ("assembly-validation.json", &validation)];
        let files: Vec<_> = files.into_iter().map(|(name, bytes)| json!({
            "uri":name,"bytes":bytes.len(),"sha256":sha256(bytes),
        })).collect();
        fs::write(output.join("request.json"), source_bytes)?;
        fs::rename(input_path, output.join("input.json"))?;
        fs::rename(originals, output.join("originals"))?;
        fs::write(output.join("manifest.json"), canonical_bytes(&json!({
            "schema":"tracewave.cad-assembly-result/0.1","status":"generated_unverified","run_id":run,
            "project_id":self.id(),"revision_id":revision,"source_hash":source_hash,"worker_sha256":worker_hash,
            "original_parts":references,"artifacts":files,
        }))?)?;
        fs::create_dir_all(path.parent().expect("조립 게시 경로에 상위 폴더가 필요합니다."))?;
        fs::rename(output, &path)?;
        Ok(path.join("manifest.json"))
    }
}

fn assembly_part(base: &Path, uri: &str) -> Result<PathBuf>
{
    if uri.contains(['\\', ':', '\0']) || uri.split('/').any(|segment| matches!(segment, "" | "." | ".."))
    {
        return Err(Error::Schema("부품의 작업 폴더 내부 상대 경로가 필요합니다."));
    }
    let path = base.join(uri).canonicalize()?;
    if !path.starts_with(base) || !path.is_file()
    {
        return Err(Error::Schema("부품은 작업 폴더 내부의 STEP 파일이어야 합니다."));
    }
    Ok(path)
}

fn run_worker(executable: &Path, arguments: &[&str], input: &Path, output: &Path, root: &Path) -> Result<()>
{
    let mut process = CadProcess::start(executable, arguments, input, output, root)?;
    while !process.ready()?
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub(crate) fn validate_cad_projection(document: &Value, snapshot: &Value, purpose: CadPurpose) -> Result<()>
{
    public_cad_projection(document,snapshot,purpose).map(|_| ())
}

/// @brief STEP 포함 범위를 실제 작업자 입력과 같은 투영에서 계산한다.
pub(crate) fn step_preview(document: &Value, snapshot: &Value, runtime_configured: bool) -> Result<Value>
{
    let input = public_cad_projection(document,snapshot,CadPurpose::Step)?;
    Ok(json!({"profile":CAD_PROFILE,"status":"preview_only","snapshot":snapshot,
        "layer_count":count(&input["layers"]),"shape_count":count(&input["shapes"]),
        "surface_count":count(&input["surface_layers"]),"environment_count":count(&input["environment_parts"]),"omissions":input["omissions"],
        "runtime_configured":runtime_configured,"manufacturing_verified":false,"physics_verified":false}))
}

fn count(items: &Value) -> usize
{
    items.as_array().map_or(0,Vec::len)
}

fn public_cad_projection(document: &Value, snapshot: &Value, purpose: CadPurpose) -> Result<Value>
{
    let (input, _) = projection(document, snapshot, Uuid::nil(),purpose)?;
    if canonical_bytes(&input)?.len() > 128 * 1024
    {
        return Err(Error::Resource("공개 CAD 작업자 입력의 크기가 128 KiB를 초과했습니다."));
    }
    Ok(input)
}

pub(crate) fn cad_worker_digest(executable: &Path) -> Result<String>
{
    Ok(sha256(&read_limited(executable, FILE_LIMIT)?))
}

struct CadProcess
{
    child: WorkerProcess,
    started: Instant,
    stderr: PathBuf,
}

impl CadProcess
{
    fn start(executable: &Path, arguments: &[&str], input: &Path, output: &Path, root: &Path) -> Result<Self>
    {
        let stderr = root.join("stderr.log");
        let child = WorkerProcess::spawn(Command::new(executable).args(arguments).arg(input).arg(output).current_dir(root)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(File::create(&stderr)?))?;
        Ok(Self {child, started:Instant::now(),stderr})
    }

    fn ready(&mut self) -> Result<bool>
    {
        self.ready_within(CAD_LIMIT)
    }

    fn ready_within(&mut self, limit: Duration) -> Result<bool>
    {
        match self.child.try_wait()?
        {
            Some(status) if status.success() => Ok(true),
            Some(_) =>
            {
                let diagnostic = read_limited(&self.stderr,1024 * 1024).unwrap_or_default();
                let error = match diagnostic.split(|byte| *byte == b' ').next()
                {
                    Some(b"E_CONNECTIVITY") => Error::Connectivity("OCCT가 연결 조건 또는 고체 간의 겹침을 검증하지 못했습니다."),
                    Some(b"E_UNIT") => Error::Unit("OCCT가 외부 STEP 형상 표현의 mm 또는 inch 길이 단위를 확인하지 못했습니다."),
                    Some(b"E_UNSUPPORTED") => Error::Unsupported("저장된 외부 STEP의 원본 또는 배치 형식을 지원하지 않습니다."),
                    Some(b"E_RESOURCE") => Error::Resource("외부 STEP의 면 또는 조립 계층 수가 상한을 넘었습니다."),
                    _ => Error::Geometry("OCCT 작업자가 형상 생성에 실패했습니다."),
                };
                Err(error)
            }
            None if self.started.elapsed() < limit => Ok(false),
            None =>
            {
                self.stop()?;
                Err(Error::Resource("CAD 작업자 실행 시간이 초과됐습니다."))
            }
        }
    }

    fn stop(&mut self) -> Result<bool>
    {
        self.child.stop()
    }
}

fn projection(source: &Value, snapshot: &Value, run: Uuid, purpose: CadPurpose) -> Result<(Value, Value)>
{
    let board = &source["board"];
    let frame = &source["frames"]["board"];
    if frame["id"] != board["frame_id"]
        || frame["translation_si"] != json!([0.0, 0.0, 0.0])
        || frame["rotation"] != json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    {
        return Err(Error::Unsupported("항등 기판 좌표계가 필요합니다."));
    }
    let board_id = &board["id"];
    let cutouts = project_openings(source,board.get("cutouts"),frame,false)?;
    let holes = project_pcb_holes(source,frame)?;
    let cut_ids: Vec<_> = cutouts.iter().chain(&holes).map(|cut| cut["id"].clone()).collect();
    let outline = &board["outline"];
    let projected = match outline["kind"].as_str()
    {
        Some("rectangle") => json!({"id":board_id,"width_mm":required_length(source, &outline["width"])?,
            "height_mm":required_length(source, &outline["height"])?}),
        Some("circle") => json!({"id":board_id,"kind":"circle","center_mm":position(source, &outline["center"])?,
            "radius_mm":required_length(source, &outline["radius"])?}),
        _ => return Err(Error::Unsupported("사각형과 원형 기판의 CAD 투영을 지원합니다.")),
    };
    let mut layers = Vec::new();
    let mut shapes = Vec::new();
    let mut maps = Vec::new();
    for layer in source["stackup"].as_array().ok_or(Error::Schema("CAD 적층이 필요합니다."))?
    {
        let id = &layer["id"];
        let role = &layer["role"];
        layers.push(json!({"id":id,"role":role,"material_id":layer["material_id"],
            "z_min_mm":required_length(source, &layer["z_min"])?,
            "thickness_mm":required_length(source, &layer["thickness"])?}));
        if role == "dielectric"
        {
            let mut sources = vec![board_id, id];
            sources.extend(&cut_ids);
            sources.sort_by_key(|value| value.as_str());
            maps.push(json!({"id":id,"layer_id":id,"role":role,"source_entity_ids":sources}));
        }
    }
    let mut physical = physical::project(source,&layers,purpose)?;
    for surface in &physical.surfaces
    {
        let mut ids = vec![surface["id"].clone()];
        ids.extend(cutouts.iter().chain(&holes)
            .filter(|cut| cut["surface_cut_ids"].as_array().is_some_and(|targets| targets.contains(&surface["id"])))
            .map(|cut| cut["id"].clone()));
        ids.sort_by(|left,right| left.as_str().cmp(&right.as_str()));
        maps.push(json!({"id":surface["id"],"layer_id":surface["id"],"role":"surface","source_entity_ids":ids}));
    }
    for part in &physical.parts
    {
        maps.push(json!({"id":part["id"],"layer_id":part["id"],"role":"environment","source_entity_ids":[part["id"]]}));
    }
    for geometry in source["geometry"].as_array().ok_or(Error::Schema("CAD 도체 목록이 필요합니다."))?
    {
        if geometry["include_in_export"] == false
        {
            physical.omitted.push(json!({"id":geometry["id"],"reason":"include_in_export=false"}));
            continue;
        }
        if geometry["frame_id"] != frame["id"]
        {
            return Err(Error::Unsupported("기판 좌표계의 도체만 투영할 수 있습니다."));
        }
        let id = &geometry["id"];
        let layer = &geometry["layer_id"];
        let mut entity = json!({"id":id,"layer_id":layer,"kind":geometry["kind"],
            "material_ref":geometry["material_ref"],"net_id":geometry["net_id"]});
        match geometry["kind"].as_str()
        {
            Some("line_path") =>
            {
                entity["width_mm"] = json!(required_length(source, &geometry["width"])?);
                entity["start_mm"] = json!(position(source, &geometry["start"])?);
                entity["end_mm"] = json!(position(source, &geometry["end"])?);
            }
            Some("arc_path") =>
            {
                entity["width_mm"] = json!(required_length(source, &geometry["width"])?);
                entity["center_mm"] = json!(position(source, &geometry["center"])?);
                entity["radius_mm"] = json!(required_length(source, &geometry["radius"])?);
                entity["start_angle_deg"] = json!(degrees(source, &geometry["start_angle"])?);
                entity["sweep_angle_deg"] = json!(degrees(source, &geometry["sweep_angle"])?);
            }
            Some("pad") =>
            {
                entity["pad_shape"] = geometry["pad_shape"].clone();
                entity["center_mm"] = json!(position(source, &geometry["center"])?);
                entity["size_mm"] = json!(position(source, &geometry["size"])?);
                entity["rotation_deg"] = json!(degrees(source, &geometry["rotation"])?);
            }
            Some("via") =>
            {
                entity["center_mm"] = json!(position(source, &geometry["center"])?);
                entity["end_layer_id"] = geometry["end_layer_id"].clone();
                entity["finished_hole_diameter_mm"] = json!(required_length(source, &geometry["finished_hole_diameter"])?);
                entity["plating_thickness_mm"] = json!(required_length(source, &geometry["plating_thickness"])?);
                entity["tool_hole_diameter_mm"] = json!(length_mm(source, &geometry["tool_hole_diameter"])?);
                entity["pad_ids"] = geometry["pad_ids"].clone();
                entity["fill"] = geometry["fill"].clone();
            }
            _ => return Err(Error::Unsupported("CAD 투영은 선·원호·패드·관통 비아를 지원합니다.")),
        }
        shapes.push(entity);
        maps.push(json!({"id":id,"layer_id":layer,"role":"conductor","source_entity_ids":[id]}));
    }
    if holes.iter().any(|hole| hole["plating"] == "plated")
    {
        let layer = layers.iter().find(|layer| layer["role"] == "conductor").ok_or(Error::Connectivity("관통 도금 홀의 양단 도체층이 필요합니다."))?;
        for hole in holes.iter().filter(|hole| hole["plating"] == "plated")
        {
            maps.push(json!({"id":hole["id"],"layer_id":layer["id"],"role":"conductor","source_entity_ids":[hole["id"]]}));
        }
    }
    let mut input = json!({
        "schema":"rfad.cad-input/0.1","profile":CAD_PROFILE,"unit":"mm","angle_unit":"deg","tolerance_mm":1e-6,
        "project_id":snapshot["project_id"],"revision_id":snapshot["revision_id"],"source_hash":snapshot["content_hash"],
        "snapshot":snapshot,"run_id":run,"board":projected,"layers":layers,"shapes":shapes,"omissions":physical.omitted,
        "transform":{"rotation":frame["rotation"],"translation_mm":[0.0, 0.0, 0.0]},
    });
    if !cutouts.is_empty()
    {
        input["mechanical"]["cutouts"] = json!(cutouts);
    }
    if !holes.is_empty()
    {
        input["mechanical"]["holes"] = json!(holes);
    }
    if !physical.surfaces.is_empty()
    {
        input["surface_layers"] = json!(physical.surfaces);
    }
    if !physical.parts.is_empty()
    {
        input["environment_parts"] = json!(physical.parts);
    }
    Ok((input, Value::Array(maps)))
}

/// @brief 제조 홀의 도금 상태와 실제 공구값을 원본에서 각각 읽는다.
pub(crate) fn project_pcb_holes(source: &Value, frame: &Value) -> Result<Vec<Value>>
{
    let Some(pcb) = source.get("pcb") else
    {
        return Ok(Vec::new());
    };
    if pcb["schema"] != "rfad.pcb/0.1"
    {
        return Err(Error::Version("지원하지 않는 PCB 제조 원본 버전입니다."));
    }
    let holes = pcb.get("holes").ok_or(Error::Schema("PCB 원본의 제조 홀 목록이 필요합니다."))?;
    project_openings(source,Some(holes),frame,true)
}

/// @brief CAD와 도면이 공유하는 기판 관통 절삭의 밀리미터 좌표를 읽는다.
pub(crate) fn project_openings(source: &Value, features: Option<&Value>, frame: &Value, holes: bool) -> Result<Vec<Value>>
{
    let Some(features) = features else
    {
        return Ok(Vec::new());
    };
    let limit = if holes {64} else {16};
    let features = features.as_array().filter(|items| items.len() <= limit)
        .ok_or(Error::Resource("기판 절삭 또는 제조 홀 목록의 상한을 초과했습니다."))?;
    let mut projected = Vec::with_capacity(features.len());
    for cut in features
    {
        if cut["frame_id"] != frame["id"]
        {
            return Err(Error::Unsupported("기판 좌표계의 기본 적층 관통 가공을 지원합니다."));
        }
        let shape = &cut["shape"];
        let geometry = match shape["kind"].as_str()
        {
            Some("circle") => json!({
                "kind":"circle","center_mm":position(source, &shape["center"])?,
                "diameter_mm":required_length(source, &shape["diameter"])?,
            }),
            Some("capsule") => json!({
                "kind":"capsule","center_mm":position(source, &shape["center"])?,
                "finished_length_mm":required_length(source, &shape["finished_length"])?,
                "finished_width_mm":required_length(source, &shape["finished_width"])?,
                "rotation_deg":degrees(source, &shape["rotation"])?,
            }),
            Some("polygon") if !holes && shape["holes"].as_array().is_some_and(Vec::is_empty) =>
            {
                let outer = shape["outer"].as_array().filter(|points| (3..=64).contains(&points.len()))
                    .ok_or(Error::Geometry("기판 절삭 다각형의 외곽은 3~64점이어야 합니다."))?;
                let outer: Vec<_> = outer.iter().map(|point| position(source, point)).collect::<Result<_>>()?;
                json!({"kind":"polygon","outer_mm":outer})
            }
            _ => return Err(Error::Unsupported("원형·캡슐·단일 다각형의 내부 절삭을 지원합니다.")),
        };
        let mut feature = json!({"id":cut["id"],"shape":geometry});
        let surfaces = physical::cut_targets(source,&cut["surface_cut_ids"])?;
        if !surfaces.is_empty()
        {
            feature["surface_cut_ids"] = json!(surfaces);
        }
        if holes
        {
            project_plating(source,cut,&mut feature)?;
        }
        projected.push(feature);
    }
    Ok(projected)
}

fn project_plating(source: &Value, hole: &Value, feature: &mut Value) -> Result<()>
{
    let plating = &hole["plating"];
    if hole["span"]["kind"] != "through_base_stackup"
        || !matches!(plating["state"].as_str(),Some("unplated" | "plated"))
    {
        return Err(Error::Unsupported("기본 적층을 관통하고 도금 상태를 지정한 제조 홀을 지원합니다."));
    }
    let tool = length_mm(source,&hole["tool_diameter"])?;
    if tool.is_some_and(|value| value <= 0.0)
    {
        return Err(Error::Geometry("실제 공구 지름은 양수여야 합니다."));
    }
    let pads = plating["pad_ids"].as_array().ok_or(Error::Schema("도금 홀의 패드 목록이 필요합니다."))?;
    let thickness = length_mm(source,&plating["thickness"])?;
    if plating["state"] == "plated"
    {
        if !(2..=8).contains(&pads.len()) || plating["net_id"].as_str().is_none()
        {
            return Err(Error::Connectivity("도금 홀에 명시한 네트와 양단 패드가 필요합니다."));
        }
        let wall = thickness.filter(|value| *value > 0.0).ok_or(Error::Geometry("양의 도금 두께가 필요합니다."))?;
        let shape = &feature["shape"];
        let width = shape["diameter_mm"].as_f64().or_else(|| shape["finished_width_mm"].as_f64())
            .ok_or(Error::Geometry("도금 홀의 원형 또는 슬롯 완성 폭이 필요합니다."))?;
        if tool.is_some_and(|value| (value-width-2.0*wall).abs() > 1e-6)
        {
            return Err(Error::Unsupported("실제 공구 지름이 완성 폭과 명시한 도금 두께에 맞지 않습니다."));
        }
        feature["plating_thickness_mm"] = json!(wall);
        feature["pad_ids"] = plating["pad_ids"].clone();
        feature["net_id"] = plating["net_id"].clone();
        feature["material_ref"] = plating["material_ref"].clone();
    }
    else if !pads.is_empty() || !plating["material_ref"].is_null() || !plating["net_id"].is_null() || thickness.is_some()
    {
        return Err(Error::Schema("비도금 제조 홀에는 도금 또는 패드 연결을 지정할 수 없습니다."));
    }
    feature["tool_diameter_mm"] = json!(tool);
    feature["plating"] = plating["state"].clone();
    Ok(())
}

fn bind_drilled_sources(maps: &mut Value, mesh: &Value, drills: &[&Value]) -> Result<()>
{
    let bodies = mesh["bodies"].as_array().ok_or(Error::Integrity("절삭한 CAD 몸체 목록이 필요합니다."))?;
    let maps = maps.as_array_mut().expect("투영한 CAD 몸체 목록이 필요합니다.");
    for map in maps
    {
        let actual = bodies.iter().find(|body| body["id"] == map["id"])
            .ok_or(Error::Integrity("절삭 뒤 CAD 몸체 ID가 다릅니다."))?;
        let actual = actual["source_entity_ids"].as_array()
            .ok_or(Error::Integrity("절삭한 CAD 몸체의 출처 목록이 필요합니다."))?;
        let required = map["source_entity_ids"].as_array().expect("투영한 원본 출처가 필요합니다.");
        if !required.iter().all(|id| actual.contains(id))
            || actual.iter().any(|id| !required.contains(id) && !drills.contains(&id))
        {
            return Err(Error::Integrity("절삭한 CAD 몸체의 원본 또는 공구 식별자가 다릅니다."));
        }
        map["source_entity_ids"] = Value::Array(actual.clone());
    }
    Ok(())
}

fn required_length(doc: &Value, value: &Value) -> Result<f64>
{
    length_mm(doc, value)?.ok_or(Error::Unit("CAD에 필요한 길이 수량이 미정입니다."))
}

fn position(doc: &Value, value: &Value) -> Result<[f64; 2]>
{
    if value.as_array().is_none_or(|point| point.len() != 2)
    {
        return Err(Error::Schema("CAD에 필요한 평면 좌표가 없습니다."));
    }
    Ok([required_length(doc, &value[0])?, required_length(doc, &value[1])?])
}

fn degrees(doc: &Value, value: &Value) -> Result<f64>
{
    let quantity = value["parameter_id"].as_str()
        .map_or(value, |id| &doc["parameters"][id]["quantity"]);
    if quantity["dimension"] != "angle"
    {
        return Err(Error::Unit("CAD 원호의 각도 수량이 필요합니다."));
    }
    quantity["value_si"].as_f64().map(f64::to_degrees)
        .ok_or(Error::Unit("CAD 원호의 각도가 미정입니다."))
}

fn step_ap242(bytes: &[u8]) -> bool
{
    ap242_schema(bytes).is_some()
}

pub(crate) fn ap242_schema(bytes: &[u8]) -> Option<&str>
{
    let header = &bytes[..bytes.len().min(65536)];
    if !header.starts_with(b"ISO-10303-21;")
    {
        return None;
    }
    let marker = b"FILE_SCHEMA";
    let start = header.windows(marker.len()).position(|part| part == marker)? + marker.len();
    let token = header[start..].split(|byte| *byte == b'\'').nth(1)?;
    let schema = std::str::from_utf8(token).ok()?;
    schema.starts_with("AP242_MANAGED_MODEL_BASED_3D_ENGINEERING").then_some(schema)
}
