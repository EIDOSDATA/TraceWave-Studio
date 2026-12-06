//! @brief 네이티브 openEMS의 독립 포트 여기와 복소 S행렬을 게시한다.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::canonical::sha256;
use crate::inspection::decode_reflection;
use crate::native_process::WorkerProcess;
use crate::project::read_limited;
use crate::{Error, NetworkDataset, Project, Reflection, Result, canonical_bytes, canonical_hash};

mod pcb;
mod boundary;
mod contour;
mod field;
pub(crate) mod hdf;
mod radiation;
mod reference;
mod plans;
mod preview;
mod preview_clearance;
pub(crate) mod staging;
mod task;

pub(crate) use pcb::unsupported_pcb_excitation;
pub(crate) use preview::{preview_pcb, sealed_pcb_grid};

pub(crate) use plans::{checked_pcb_mesh, MAX_RUN_SECONDS,NATIVE_PCB_PROFILE, NATIVE_RUNTIME_PROFILE, make_native_plan, make_public_pcb_plan, native_runtime_identity, prepare_native_plan, solver_digest};
pub(crate) use plans::{CSXCAD_VERSION, OPENEMS_VERSION};
pub(crate) use field::{FieldMonitor, FieldPage, FieldSamples};
pub(crate) use radiation::{RadiationFrame, RadiationObservations, RadiationPage, radiation_chart, radiation_observations, verify_transform};
pub(crate) use reference::{PROFILE as NATIVE_REFERENCE_PROFILE, make_plan as make_reference_plan, prepare_reference_dipole,
    reference_fixture, validate_source as validate_reference_source};
pub(crate) use task::{SolverInputs, SolverTask};

const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
const RAW_LIMIT: u64 = 16 * 1024 * 1024;
pub(crate) const PCB_EXCITATION_LIMIT_SECONDS: u64 = 120;
const GRID_MAX_LINES: usize = 257;
const GRID_MAX_CELLS: usize = 1_000_000;
const RUN_SCHEMA: &str = "tracewave.openems-run/0.1";
const SINGLE_PORT_SCHEMA: &str = "tracewave.openems-single-port/0.1";
const TWO_PORT_SCHEMA: &str = "tracewave.openems-two-port/0.1";
const EXCITATION_FILES: [&str; 8] = ["pcb.xml", "native.log", "openEMS_run_stats.txt", "openEMS_stats.txt",
    "port_ut_1", "port_ut_2", "port_it_1", "port_it_2"];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NativeCase
{
    schema: String,
    name: String,
    mesh_mm: [Vec<f64>; 3],
    properties: Vec<Region>,
    ports: Vec<Port>,
    frequency_hz: Vec<f64>,
    gaussian_hz: [f64; 2],
    timesteps: u32,
    end_criterion: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    boundary_conditions: Option<[boundary::Boundary; 6]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    field_probe: Option<field::Request>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radiation: Option<radiation::Input>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "model", rename_all = "snake_case", deny_unknown_fields)]
enum Region
{
    Pec { start_mm: [f64; 3], stop_mm: [f64; 3] },
    PecPolygon { vertices_mm: Vec<[f64; 2]>, z_mm: f64 },
    PecPolygonSet { polygons_mm: Vec<Vec<[f64; 2]>>, z_mm: f64 },
    ConductingSheet { polygons_mm: Vec<Vec<[f64; 2]>>, z_mm: f64, conductivity_s_m: f64, thickness_m: f64 },
    Dielectric { start_mm: [f64; 3], stop_mm: [f64; 3], epsilon_r: f64, conductivity_s_m: f64 },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Port
{
    id: Uuid,
    name: String,
    reference_plane: String,
    resistance_ohm: f64,
    axis: usize,
    start_mm: [f64; 3],
    stop_mm: [f64; 3],
}

impl Project
{
    /// @brief 저장 PCB 또는 명시적 비교 입력의 각 포트를 여기하고 완료 결과를 게시한다.
    pub fn solve_openems(&self, executable: &Path, input: &Path, cancelled: &AtomicBool) -> Result<PathBuf>
    {
        let executable = executable.canonicalize()?;
        let exe_hash = sha256(&read_limited(&executable, RAW_LIMIT)?);
        let revision = self.saved_revision();
        let document = self.read_revision(revision)?;
        let supplied_bytes = read_limited(input, DOCUMENT_LIMIT)?;
        let supplied: Value = serde_json::from_slice(&supplied_bytes)?;
        let (case, projected) = if supplied["schema"] == pcb::SETTINGS_SCHEMA
        {
            let (case, projection) = pcb::project(&document, supplied, true)?;
            (case, Some(projection))
        }
        else
        {
            (serde_json::from_value(supplied)?, None)
        };
        let proof = json!({"project_id":self.id(),"revision_id":revision,"source_hash":canonical_hash(&document)?});
        let nf2ff_sha256 = case.radiation.as_ref().map(|_| solver_digest(&radiation::executable(&executable)?)).transpose()?;
        let input = RunInput {case, projected, supplied_bytes, proof, xml:None, run:Uuid::new_v4(), nf2ff_sha256};
        let control = RunControl {cancelled, deadline:None, progress:None};
        input.execute(&self.root, &SolverMode::OpenEms(executable), &exe_hash, &control)?.publish(&self.root)
    }
}

struct RunInput
{
    case: NativeCase,
    projected: Option<Value>,
    supplied_bytes: Vec<u8>,
    proof: Value,
    xml: Option<Vec<Vec<u8>>>,
    run: Uuid,
    nf2ff_sha256: Option<String>,
}

pub(crate) enum SolverMode
{
    OpenEms(PathBuf),
    Raw {id: Uuid, directory: PathBuf, manifest: Value},
}

#[derive(Default)]
struct SolverProgress
{
    process_id: AtomicU32,
    exited_id: AtomicU32,
    terminated_id: AtomicU32,
}

struct RunControl<'a>
{
    cancelled: &'a AtomicBool,
    deadline: Option<Instant>,
    progress: Option<&'a SolverProgress>,
}

impl RunControl<'_>
{
    fn check(&self) -> Result<()>
    {
        if self.cancelled.load(Ordering::Acquire)
        {
            return Err(Error::Cancelled("해석을 취소했습니다."));
        }
        if self.deadline.is_some_and(|limit| Instant::now() >= limit)
        {
            return Err(Error::Resource("접수한 해석 시간 예산을 초과했습니다."));
        }
        Ok(())
    }
}

pub(crate) struct StagedSolve
{
    stage: tempfile::TempDir,
    run: Uuid,
}

impl StagedSolve
{
    /// @brief 완료 산출물 크기가 연구의 남은 기록 예산 안인지 게시 전에 계산한다.
    pub fn check_output(&self, limit: u64) -> Result<u64>
    {
        bounded_output_bytes(&self.stage.path().join("output"),limit)
    }

    pub fn publish(self, root: &Path) -> Result<PathBuf>
    {
        let runs = root.join("runs");
        fs::create_dir_all(&runs)?;
        let runs = runs.canonicalize()?;
        if !runs.starts_with(root)
        {
            return Err(Error::Integrity("해석 결과 경로가 프로젝트 밖을 가리킵니다."));
        }
        let published = runs.join(self.run.to_string());
        crate::archive::publish_project_folder(&self.stage.path().join("output"), &published)?;
        Ok(published.join("manifest.json"))
    }
}

/// @brief 격리 출력에 링크가 없고 실제 파일 바이트가 저장 예산 안인지 확인한다.
pub(crate) fn bounded_output_bytes(root: &Path, limit: u64) -> Result<u64>
{
    let root = root.canonicalize()?;
    let mut folders = vec![root];
    let mut bytes = 0_u64;
    while let Some(folder) = folders.pop()
    {
        for item in fs::read_dir(folder)?
        {
            let item = item?;
            let kind = item.file_type()?;
            if kind.is_dir()
            {
                let path = item.path();
                if path.canonicalize()? != path
                {
                    return Err(Error::Integrity("해석 출력 폴더는 작업의 원래 경로에 있어야 합니다."));
                }
                folders.push(path);
            }
            else if kind.is_file()
            {
                bytes = bytes.checked_add(item.metadata()?.len()).filter(|size| *size <= limit)
                    .ok_or(Error::Resource("네이티브 출력이 연구의 남은 디스크 예산을 초과했습니다."))?;
            }
            else
            {
                return Err(Error::Integrity("해석 출력에는 파일과 일반 폴더만 허용합니다."));
            }
        }
    }
    Ok(bytes)
}

impl RunInput
{
    fn execute(self, root: &Path, mode: &SolverMode, exe_hash: &str, control: &RunControl<'_>) -> Result<StagedSolve>
    {
        control.check()?;
        let Self {case, projected, supplied_bytes, proof, xml, run, nf2ff_sha256} = self;
        case.validate()?;
        let ports = case.ports.len();
        if xml.as_ref().is_some_and(|prepared| prepared.len() != ports)
            || matches!(mode, SolverMode::Raw {manifest, ..} if manifest["runs"].as_array().is_none_or(|runs| runs.len() != ports))
        {
            return Err(Error::Integrity("포트 수와 봉인된 여기 입력 또는 원시 실행 수가 다릅니다."));
        }
        let recording = case.resolve_fields()?;
        let surface = case.resolve_radiation()?;
        let transform_xml = match (&nf2ff_sha256, &surface)
        {
            (Some(_), Some(surface)) => Some(surface.transform_xml()),
            (Some(_), None) => return Err(Error::Integrity("NF2FF 프로그램의 해시에 대응하는 폐곡면 계획이 없습니다.")),
            (None, _) => None,
        };
        let nf2ff_executable = if let (SolverMode::OpenEms(executable), Some(pinned)) = (mode, &nf2ff_sha256)
        {
            let path = radiation::executable(executable)?;
            if solver_digest(&path)? != *pinned
            {
                return Err(Error::Version("봉인한 NF2FF 프로그램과 현재 파일이 다릅니다."));
            }
            Some(path)
        }
        else
        {
            None
        };
        let excitation_files: Vec<_> = EXCITATION_FILES.into_iter()
            .filter(|name| ports == 2 || !matches!(*name, "port_ut_2" | "port_it_2"))
            .chain(recording.iter().flat_map(field::Recording::files))
            .chain(surface.iter().flat_map(|_| radiation::SURFACE_FILES))
            .chain(transform_xml.iter().flat_map(|_| radiation::TRANSFORM_FILES)).collect();
        let case_bytes = if projected.is_some() { canonical_bytes(&serde_json::to_value(&case)?)? } else { supplied_bytes.clone() };
        let stage = staging::create(root,run)?;
        let output = stage.path().join("output");
        fs::create_dir(&output)?;
        fs::write(output.join("case.json"), &case_bytes)?;
        if let Some(projection) = &projected
        {
            fs::write(output.join("settings.json"), &supplied_bytes)?;
            fs::write(output.join("projection.json"), canonical_bytes(projection)?)?;
        }
        let mut columns = Vec::with_capacity(ports);
        let mut execution = Vec::new();
        for driven in 0..ports
        {
            let excitation = format!("excitation-{}", driven + 1);
            let directory = output.join(&excitation);
            fs::create_dir(&directory)?;
            let generated;
            let source = if let Some(prepared) = &xml
            {
                prepared[driven].as_slice()
            }
            else
            {
                generated = case.xml(driven, recording.as_ref(), surface.as_ref());
                generated.as_bytes()
            };
            let (statistics, radiation_statistics) = match mode
            {
                SolverMode::OpenEms(executable) =>
                {
                    fs::write(directory.join("pcb.xml"), source)?;
                    let stats = run_column(executable, &directory, &case, driven+1, control)?;
                    let transformed = nf2ff_executable.as_ref().zip(transform_xml.as_ref())
                        .map(|(exe, xml)| transform_column(exe, &directory, xml, control)).transpose()?;
                    (stats, transformed)
                }
                SolverMode::Raw {directory:original, manifest, ..} =>
                {
                    let statistics = &manifest["runs"][driven];
                    if statistics["excited_port"] != driven + 1 || statistics["xml_sha256"] != sha256(source)
                    {
                        return Err(Error::Integrity("원시 실행에 기록된 여기 포트나 CSXCAD 해시가 다릅니다."));
                    }
                    copy_raw_excitation(original, &directory, &excitation, manifest, source, &excitation_files, control)?;
                    let transformed = if let Some(xml) = &transform_xml
                    {
                        let raw = read_limited(&directory.join(radiation::TRANSFORM_INPUT), RAW_LIMIT)?;
                        if raw != xml.as_bytes() || statistics["radiation_transform"]["state"] != "completed"
                        {
                            return Err(Error::Integrity("원시 결과의 봉인된 NF2FF 입력 또는 종료 기록이 다릅니다."));
                        }
                        Some(statistics["radiation_transform"].clone())
                    }
                    else
                    {
                        None
                    };
                    (statistics["statistics"].clone(), transformed)
                }
            };
            let mut waveforms = Vec::with_capacity(ports);
            for number in 1..=ports
            {
                let voltage = waveform(&directory.join(format!("port_ut_{number}")))?;
                let current = waveform(&directory.join(format!("port_it_{number}")))?;
                waveforms.push((voltage, current));
            }
            let mut evidence = json!({"excited_port":driven+1,"xml_sha256":sha256(source),"statistics":statistics});
            if let Some(stats) = radiation_statistics
            {
                evidence["radiation_transform"] = stats;
            }
            execution.push(evidence);
            columns.push(waveforms);
        }
        let (matrix, condition) = calculate(&case, &columns, control)?;
        control.check()?;
        if let SolverMode::OpenEms(executable) = mode
            && exe_hash != sha256(&read_limited(executable, RAW_LIMIT)?)
        {
            return Err(Error::Integrity("실행 중 네이티브 해석기 파일이 바뀌었습니다."));
        }
        if let (Some(path), Some(pinned)) = (&nf2ff_executable, &nf2ff_sha256)
            && solver_digest(path)? != *pinned
        {
            return Err(Error::Integrity("실행 중 봉인된 NF2FF 프로그램 파일이 바뀌었습니다."));
        }
        let mut provenance = proof;
        if let SolverMode::Raw {id, ..} = mode
        {
            provenance["execution_mode"] = json!("postprocess_only");
            provenance["raw_result_id"] = json!(id);
        }
        provenance["run_id"] = json!(run);
        provenance["case_sha256"] = json!(sha256(&case_bytes));
        provenance["openems_version"] = json!("0.37.0");
        provenance["csxcad_version"] = json!("0.7.0");
        provenance["engine_sha256"] = json!(exe_hash);
        if let Some(pinned) = &nf2ff_sha256
        {
            provenance["nf2ff_sha256"] = json!(pinned);
        }
        provenance["input_scope"] = json!(if projected.is_some() {"saved_pcb"} else {"explicit_project_fixture"});
        provenance["settings_sha256"] = json!(projected.as_ref().map(|_| sha256(&supplied_bytes)));
        let frequencies = &case.frequency_hz;
        let count = frequencies.len();
        let references: Vec<_> = case.ports.iter().map(|port| [port.resistance_ohm, 0.]).collect();
        let dataset = json!({
            "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1",
            "frequency_hz":frequencies,"port_ids":case.ports.iter().map(|port| port.id).collect::<Vec<_>>(),
            "port_names":case.ports.iter().map(|port| &port.name).collect::<Vec<_>>(),
            "reference_planes":case.ports.iter().map(|port| &port.reference_plane).collect::<Vec<_>>(),
            "values_ri":matrix,"valid_mask":vec![vec![vec![true;ports];ports];count],
            "sample_status":vec![vec![vec!["valid";ports];ports];count],
            "z0_ohm":vec![references;count],"wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
            "port_modes":vec!["single_ended";ports],"current_orientation":vec!["into_dut";ports],
            "sample_origin":vec!["computed";count],"source_refs":[case.name],"provenance":provenance,
            "conditions":{"max_incident_matrix_condition":condition},
        });
        let network = canonical_bytes(&dataset)?;
        let touchstone = touchstone(&case, &matrix);
        let touchstone_file = if ports == 1 {"network.s1p"} else {"network.s2p"};
        fs::write(output.join("network.json"), &network)?;
        fs::write(output.join(touchstone_file), touchstone.as_bytes())?;
        let mut artifacts = Vec::new();
        for file in ["case.json", "network.json", touchstone_file]
        {
            artifacts.push(artifact(&output, file)?);
        }
        if projected.is_some()
        {
            for file in ["settings.json", "projection.json"]
            {
                artifacts.push(artifact(&output, file)?);
            }
        }
        for index in 1..=ports
        {
            for name in &excitation_files
            {
                artifacts.push(artifact(&output, &format!("excitation-{index}/{name}"))?);
            }
        }
        let mut manifest = json!({
            "schema":RUN_SCHEMA,"state":"completed","provenance":provenance,"case_name":case.name,
            "completed_at":time::OffsetDateTime::now_utc().unix_timestamp_nanos().to_string(),
            "runs":execution,"artifacts":artifacts,"measurement_validated":false,
        });
        if let Some(recording) = recording
        {
            manifest["field_recording"] = recording.report();
        }
        if let Some(surface) = surface
        {
            manifest["radiation_recording"] = surface.report();
        }
        fs::write(output.join("manifest.json"), canonical_bytes(&manifest)?)?;
        control.check()?;
        Ok(StagedSolve {stage, run})
    }
}

/// @brief 원시 실행의 봉인 파일을 읽어 새 후처리 작업에 같은 바이트로 복제한다.
fn copy_raw_excitation(original: &Path, target: &Path, excitation: &str, manifest: &Value, xml: &[u8],
    files: &[&str], control: &RunControl<'_>) -> Result<()>
{
    if original.canonicalize()? != original
    {
        return Err(Error::Integrity("원시 실행의 폴더가 원래 게시 위치에서 바뀌었습니다."));
    }
    let artifacts = manifest["artifacts"].as_array().ok_or(Error::Integrity("원시 파일 봉인 목록이 없습니다."))?;
    for &name in files
    {
        control.check()?;
        let uri = format!("{excitation}/{name}");
        let reference = artifacts.iter().find(|file| file["uri"] == uri)
            .ok_or(Error::MissingArtifact("봉인된 네이티브 원시 여기 파일이 없습니다."))?;
        let bytes = read_run_file(original, &uri, RAW_LIMIT).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound =>
                Error::MissingArtifact("원시 결과의 봉인 파일을 찾을 수 없습니다."),
            error => error,
        })?;
        if reference["bytes"] != bytes.len() || reference["sha256"] != sha256(&bytes)
            || (name == "pcb.xml" && bytes.as_slice() != xml)
        {
            return Err(Error::Integrity("원시 결과의 여기 파일 바이트나 해시가 봉인과 다릅니다."));
        }
        fs::write(target.join(name), bytes)?;
    }
    Ok(())
}

impl Project
{
    /// @brief 완료한 네이티브 openEMS 결과의 이름과 생성 개정을 최신순으로 읽는다.
    pub fn openems_datasets(&self) -> Result<Vec<NetworkDataset>>
    {
        let runs = match self.root.join("runs").canonicalize()
        {
            Ok(runs) => runs,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        if !runs.starts_with(&self.root)
        {
            return Err(Error::Integrity("해석 결과 경로가 프로젝트 밖을 가리킵니다."));
        }
        let mut datasets = Vec::new();
        for entry in fs::read_dir(runs)?
        {
            let entry = entry?;
            let Ok(id) = Uuid::parse_str(&entry.file_name().to_string_lossy()) else
            {
                continue;
            };
            if !entry.file_type()?.is_dir() || entry.file_name().to_string_lossy() != id.to_string()
            {
                continue;
            }
            let manifest: Value = match read_run_file(&entry.path(), "manifest.json", DOCUMENT_LIMIT)
            {
                Ok(raw) => serde_json::from_slice(&raw)?,
                Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if manifest["schema"] != RUN_SCHEMA
            {
                continue;
            }
            let dataset = self.check_openems_manifest(id, &manifest)?;
            let completed = manifest["completed_at"].as_str().and_then(|value| value.parse::<i128>().ok()).unwrap_or(0);
            datasets.push((completed, dataset));
        }
        datasets.sort_unstable_by(|(left, a), (right, b)| (right, b.id).cmp(&(left, a.id)));
        Ok(datasets.into_iter().map(|(_, dataset)| dataset).collect())
    }

    /// @brief 실행 ID의 봉인된 복소 자료를 원래 저장 개정과 연결해 반환한다.
    pub fn openems_network(&self, id: Uuid) -> Result<Value>
    {
        let directory = self.root.join("runs").join(id.to_string()).canonicalize()?;
        if !directory.starts_with(&self.root)
        {
            return Err(Error::Integrity("해석 결과 경로가 프로젝트 밖을 가리킵니다."));
        }
        let manifest: Value = serde_json::from_slice(&read_run_file(&directory, "manifest.json", DOCUMENT_LIMIT)?)?;
        let metadata = self.check_openems_manifest(id, &manifest)?;
        let provenance = &manifest["provenance"];
        let content = if provenance.get("grid_candidate").is_some()
        {
            self.grid_source_for_solver_run(id,provenance)?
        }
        else
        {
            self.read_revision(metadata.created_revision)?
        };
        if provenance["source_hash"].as_str() != Some(&canonical_hash(&content)?)
        {
            return Err(Error::Integrity("해석 원본 개정의 해시가 다릅니다."));
        }
        let records = manifest["artifacts"].as_array().ok_or(Error::Schema("해석 산출물 목록이 필요합니다."))?;
        let mut network = records.iter().filter(|record| record["uri"] == "network.json");
        let artifact = network.next().ok_or(Error::Integrity("봉인한 해석 복소 자료가 없습니다."))?;
        if network.next().is_some()
        {
            return Err(Error::Integrity("해석 복소 자료 참조가 중복되었습니다."));
        }
        let length = artifact["bytes"].as_u64().filter(|length| (1..=DOCUMENT_LIMIT).contains(length))
            .ok_or(Error::Resource("복소 자료 크기가 한도를 벗어났습니다."))?;
        let raw = read_run_file(&directory, "network.json", length)?;
        if raw.len() as u64 != length || artifact["sha256"].as_str() != Some(&sha256(&raw))
        {
            return Err(Error::Integrity("해석 복소 자료의 크기 또는 해시가 다릅니다."));
        }
        let dataset: Value = serde_json::from_slice(&raw)?;
        if dataset["provenance"] != *provenance
        {
            return Err(Error::Integrity("해석 자료의 원본 연결이 매니페스트와 다릅니다."));
        }
        Ok(dataset)
    }

    /// @brief 네이티브 해석을 다시 실행하지 않고 첫 포트의 봉인된 S11을 반환한다.
    pub fn openems_reflection(&self, id: Uuid) -> Result<Reflection>
    {
        decode_reflection(&self.openems_network(id)?)
    }

    fn check_openems_manifest(&self, id: Uuid, manifest: &Value) -> Result<NetworkDataset>
    {
        let provenance = &manifest["provenance"];
        if manifest["schema"] != RUN_SCHEMA || manifest["state"] != "completed"
            || provenance["project_id"] != json!(self.id()) || provenance["run_id"] != json!(id)
        {
            return Err(Error::Integrity("다른 프로젝트의 자료이거나 완료한 네이티브 실행이 아닙니다."));
        }
        let created_revision = serde_json::from_value(provenance["revision_id"].clone())?;
        let name = manifest["case_name"].as_str().filter(|name| !name.is_empty()).unwrap_or("openEMS 두 포트");
        Ok(NetworkDataset { id, name: name.to_owned(), created_revision })
    }
}

fn read_run_file(directory: &Path, name: &str, limit: u64) -> Result<Vec<u8>>
{
    let directory = directory.canonicalize()?;
    let path = directory.join(name).canonicalize()?;
    if !path.starts_with(directory) || !path.is_file()
    {
        return Err(Error::Integrity("실행 산출물이 게시 폴더 밖을 가리킵니다."));
    }
    read_limited(&path, limit)
}

impl NativeCase
{
    fn boundaries(&self) -> [boundary::Boundary; 6]
    {
        self.boundary_conditions.unwrap_or([boundary::Boundary::Mur; 6])
    }

    fn resolve_fields(&self) -> Result<Option<field::Recording>>
    {
        let Some(request) = &self.field_probe else
        {
            return Ok(None);
        };
        validate_mesh(&self.mesh_mm)?;
        Ok(Some(request.resolve(&self.mesh_mm, self.boundaries(), self.frequency_band()?)?))
    }

    fn resolve_radiation(&self) -> Result<Option<radiation::Recording<'_>>>
    {
        let Some(input) = &self.radiation else
        {
            return Ok(None);
        };
        validate_mesh(&self.mesh_mm)?;
        Ok(Some(input.resolve(&self.mesh_mm, self.boundaries(), self.frequency_band()?)?))
    }

    fn frequency_band(&self) -> Result<[f64; 2]>
    {
        let error = || Error::Unit("기록할 해석 대역을 지정하십시오.");
        Ok([*self.frequency_hz.first().ok_or_else(error)?, *self.frequency_hz.last().ok_or_else(error)?])
    }

    fn validate(&self) -> Result<()>
    {
        let max_steps = if self.schema == SINGLE_PORT_SCHEMA {200_000} else {50_000};
        if !matches!((self.schema.as_str(),self.ports.len()), (SINGLE_PORT_SCHEMA,1) | (TWO_PORT_SCHEMA,2)) || self.name.is_empty()
            || self.properties.is_empty() || self.properties.len() > 256
            || !(500..=max_steps).contains(&self.timesteps)
            || !(0.0..0.1).contains(&self.end_criterion) || self.end_criterion == 0.0
            || self.gaussian_hz.iter().any(|s| !s.is_finite() || *s <= 0.0)
            || self.ports.windows(2).any(|pair| pair[0].id == pair[1].id)
        {
            return Err(Error::Schema("유효한 한 포트 또는 두 포트 입력과 실행 조건이 필요합니다."));
        }
        if self.frequency_hz.is_empty() || self.frequency_hz.len() > 1001
            || !increasing(&self.frequency_hz)
            || self.frequency_hz.iter().any(|f| *f <= 0.0 || (*f - self.gaussian_hz[0]).abs() >= self.gaussian_hz[1])
        {
            return Err(Error::Unit("주파수 표본이 오름차순이거나 여기 유효 구간에 있어야 합니다."));
        }
        validate_mesh(&self.mesh_mm)?;
        for property in &self.properties
        {
            let (start, stop) = match property
            {
                Region::Pec { start_mm, stop_mm } => (start_mm, stop_mm),
                Region::PecPolygon { vertices_mm, z_mm } =>
                {
                    self.check_polygons(std::slice::from_ref(vertices_mm), *z_mm)?;
                    continue;
                }
                Region::PecPolygonSet { polygons_mm, z_mm } =>
                {
                    self.check_polygons(polygons_mm, *z_mm)?;
                    continue;
                }
                Region::ConductingSheet { polygons_mm, z_mm, conductivity_s_m, thickness_m } =>
                {
                    if !(1e3..=1e9).contains(conductivity_s_m) || !(0. < *thickness_m && *thickness_m <= 0.0002)
                    {
                        return Err(Error::MaterialRange("동박 시트는 전도도 1000~1000000000 S/m와 0.2 mm 이하의 양수 두께가 필요합니다."));
                    }
                    self.check_polygons(polygons_mm, *z_mm)?;
                    continue;
                }
                Region::Dielectric { start_mm, stop_mm, epsilon_r, conductivity_s_m } =>
                {
                    if !epsilon_r.is_finite() || *epsilon_r <= 0.0
                        || !conductivity_s_m.is_finite() || *conductivity_s_m < 0.0
                        || start_mm.iter().zip(stop_mm).any(|(a, b)| a >= b)
                    {
                        return Err(Error::Unit("유전체의 부피와 물성을 명시해야 합니다."));
                    }
                    (start_mm, stop_mm)
                }
            };
            self.check_box(start, stop)?;
        }
        for port in &self.ports
        {
            self.check_box(&port.start_mm, &port.stop_mm)?;
            if port.axis > 2 || port.resistance_ohm <= 0.0 || !port.resistance_ohm.is_finite()
                || port.start_mm[port.axis] == port.stop_mm[port.axis]
                || port.name.is_empty() || port.reference_plane.is_empty()
            {
                return Err(Error::Unit("포트 저항·방향·기준면이 필요합니다."));
            }
        }
        if self.boundaries().contains(&boundary::Boundary::Pml8)
        {
            let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
            let mut include = |point: [f64; 3]| {
                for (range, coordinate) in bounds.iter_mut().zip(point)
                {
                    range[0] = range[0].min(coordinate);
                    range[1] = range[1].max(coordinate);
                }
            };
            for region in &self.properties
            {
                match region
                {
                    Region::Pec {start_mm, stop_mm} | Region::Dielectric {start_mm, stop_mm, ..} =>
                    {
                        include(*start_mm);
                        include(*stop_mm);
                    }
                    Region::PecPolygon {vertices_mm, z_mm} =>
                    {
                        for &[x,y] in vertices_mm
                        {
                            include([x,y,*z_mm]);
                        }
                    }
                    Region::PecPolygonSet {polygons_mm, z_mm} | Region::ConductingSheet {polygons_mm, z_mm, ..} =>
                    {
                        for &[x,y] in polygons_mm.iter().flatten()
                        {
                            include([x,y,*z_mm]);
                        }
                    }
                }
            }
            for port in &self.ports
            {
                include(port.start_mm);
                include(port.stop_mm);
            }
            if let Some(input) = &self.radiation
                && input.physical_board_bounds_mm.iter().zip(bounds).any(|([lo,hi],[start,stop])|
                    *lo > start + contour::TOLERANCE_MM || *hi < stop - contour::TOLERANCE_MM)
            {
                return Err(Error::Geometry("NF2FF에 기록한 기판 범위는 도체·유전체와 급전을 모두 포함해야 합니다."));
            }
            boundary::check_clearance(&self.mesh_mm, self.boundaries(), bounds)?;
        }
        Ok(())
    }

    fn check_box(&self, start: &[f64; 3], stop: &[f64; 3]) -> Result<()>
    {
        for axis in 0..3
        {
            let lines = &self.mesh_mm[axis];
            for coordinate in [start[axis], stop[axis]]
            {
                if !coordinate.is_finite() || !lines.iter().any(|line| (coordinate - line).abs() <= 1e-9)
                {
                    return Err(Error::Geometry("모든 영역과 포트 끝점이 고정 격자에 있어야 합니다."));
                }
            }
        }
        Ok(())
    }

    /** @brief 다각형 조각들이 같은 격자 평면의 단일 평면 도체를 나타내는지 확인한다. */
    fn check_polygons(&self, polygons: &[Vec<[f64; 2]>], z_mm: f64) -> Result<()>
    {
        if polygons.iter().map(Vec::len).sum::<usize>() > contour::MAX_POLYGON_SET_VERTICES
        {
            return Err(Error::Resource("도체의 전체 다각형 꼭짓점 수가 상한을 초과했습니다."));
        }
        let mut resolved = false;
        for vertices in polygons
        {
            let outline = contour::Contour::new(vertices.clone())?;
            if !outline.inside_mesh(&self.mesh_mm)
            {
                return Err(Error::Geometry("도체 다각형이 고정 격자 밖으로 나갑니다."));
            }
            resolved |= outline.resolved_by(&self.mesh_mm);
        }
        if !resolved || !self.mesh_mm[2].iter().any(|line| (z_mm - line).abs() <= contour::TOLERANCE_MM)
        {
            return Err(Error::Geometry("도체 다각형은 고정 격자 평면에서 하나 이상의 전기장 변을 덮어야 합니다."));
        }
        Ok(())
    }

    fn xml(&self, driven: usize, recording: Option<&field::Recording>, surface: Option<&radiation::Recording<'_>>) -> String
    {
        let [f0, fc] = self.gaussian_hz;
        let [xmin, xmax, ymin, ymax, zmin, zmax] = self.boundaries().map(boundary::Boundary::name);
        let mut xml = format!(
            concat!(
                "<openEMS><FDTD NumberOfTimesteps=\"{}\" endCriteria=\"{}\" OverSampling=\"5\" f_max=\"{}\">\n",
                "<Excitation Type=\"0\" f0=\"{}\" fc=\"{}\"/>\n",
                "<BoundaryCond xmin=\"{}\" xmax=\"{}\" ymin=\"{}\" ymax=\"{}\" zmin=\"{}\" zmax=\"{}\"/>\n",
                "</FDTD><ContinuousStructure CoordSystem=\"0\"><Properties>\n"
            ),
            self.timesteps, self.end_criterion, f0 + fc, f0, fc, xmin, xmax, ymin, ymax, zmin, zmax
        );
        for (index, region) in self.properties.iter().enumerate()
        {
            match region
            {
                Region::Pec { start_mm, stop_mm } =>
                {
                    let bounds = xml_box(*start_mm, *stop_mm, 5);
                    let _ = writeln!(xml, "<Metal Name=\"pec_{index}\">{bounds}</Metal>");
                }
                Region::PecPolygon { vertices_mm, z_mm } =>
                {
                    xml_metal_polygons(&mut xml, index, std::slice::from_ref(vertices_mm), *z_mm);
                }
                Region::PecPolygonSet { polygons_mm, z_mm } =>
                {
                    xml_metal_polygons(&mut xml, index, polygons_mm, *z_mm);
                }
                Region::ConductingSheet { polygons_mm, z_mm, conductivity_s_m, thickness_m } =>
                {
                    let _ = write!(xml, "<ConductingSheet Name=\"sheet_{index}\" Conductivity=\"{conductivity_s_m}\" Thickness=\"{thickness_m}\">");
                    xml_polygon_primitives(&mut xml, polygons_mm, *z_mm);
                    xml.push_str("</ConductingSheet>\n");
                }
                Region::Dielectric { start_mm, stop_mm, epsilon_r, conductivity_s_m } =>
                {
                    let bounds = xml_box(*start_mm, *stop_mm, 1);
                    let _ = writeln!(xml, "<Material Name=\"dielectric_{index}\"><Property Epsilon=\"{epsilon_r}\" Kappa=\"{conductivity_s_m}\"/>{bounds}</Material>");
                }
            }
        }
        for (index, port) in self.ports.iter().enumerate()
        {
            let number = index + 1;
            let axis = port.axis;
            let bounds = xml_box(port.start_mm, port.stop_mm, 10);
            let direction = (port.stop_mm[axis] - port.start_mm[axis]).signum();
            let _ = writeln!(xml, "<LumpedElement Name=\"port_resist_{number}\" Direction=\"{axis}\" Caps=\"1\" R=\"{}\">{bounds}</LumpedElement>", port.resistance_ohm);
            if index == driven
            {
                let mut excite = [0.;3];
                excite[axis] = -direction;
                let _ = writeln!(xml, "<Excitation Name=\"port_excite_{number}\" Type=\"0\" Excite=\"{}\">{bounds}</Excitation>",
                    comma(&excite));
            }
            let center: [f64;3] = std::array::from_fn(|i| (port.start_mm[i] + port.stop_mm[i]) * 0.5);
            let (mut u_start, mut u_end) = (center, center);
            u_start[axis] = port.start_mm[axis];
            u_end[axis] = port.stop_mm[axis];
            let (mut i_start, mut i_end) = (port.start_mm, port.stop_mm);
            i_start[axis] = center[axis];
            i_end[axis] = center[axis];
            let _ = writeln!(xml, "<ProbeBox Name=\"port_ut_{number}\" Type=\"0\" Weight=\"-1\">{}</ProbeBox>\n<ProbeBox Name=\"port_it_{number}\" Type=\"1\" Weight=\"{direction}\" NormDir=\"{axis}\">{}</ProbeBox>",
                xml_box(u_start, u_end, 10), xml_box(i_start, i_end, 10));
        }
        if let Some(recording) = recording
        {
            recording.write_xml(&mut xml);
        }
        if let Some(surface) = surface
        {
            surface.write_xml(&mut xml);
        }
        xml.push_str("</Properties><RectilinearGrid DeltaUnit=\"0.001\" CoordSystem=\"0\">");
        for (name, axis) in ["X", "Y", "Z"].into_iter().zip(&self.mesh_mm)
        {
            let _ = writeln!(xml, "<{name}Lines Qty=\"{}\">{}</{name}Lines>", axis.len(), comma(axis));
        }
        xml.push_str("</RectilinearGrid></ContinuousStructure></openEMS>");
        xml
    }
}

fn increasing(values: &[f64]) -> bool
{
    values.iter().all(|v| v.is_finite()) && values.windows(2).all(|pair| pair[0] < pair[1])
}

fn validate_mesh(mesh: &[Vec<f64>; 3]) -> Result<()>
{
    let mut cells = 1_usize;
    for axis in mesh
    {
        if !(3..=GRID_MAX_LINES).contains(&axis.len()) || !increasing(axis)
            || axis.iter().any(|coordinate| coordinate.abs() > 1e6)
        {
            return Err(Error::Schema("유효한 mm 정렬 격자가 필요합니다."));
        }
        cells *= axis.len() - 1;
    }
    if cells > GRID_MAX_CELLS
    {
        return Err(Error::Resource("첫 네이티브 해석 격자 상한을 초과했습니다."));
    }
    Ok(())
}

fn comma(values: &[f64]) -> String
{
    values.iter().map(f64::to_string).collect::<Vec<_>>().join(",")
}

fn xml_box(start: [f64; 3], stop: [f64; 3], priority: u8) -> String
{
    format!("<Primitives>{}</Primitives>", xml_plain_box(start, stop, priority))
}

fn xml_plain_box([x1, y1, z1]: [f64; 3], [x2, y2, z2]: [f64; 3], priority: u8) -> String
{
    format!("<Box Priority=\"{priority}\"><P1 X=\"{x1}\" Y=\"{y1}\" Z=\"{z1}\"/><P2 X=\"{x2}\" Y=\"{y2}\" Z=\"{z2}\"/></Box>")
}

fn xml_metal_polygons(xml: &mut String, index: usize, polygons: &[Vec<[f64; 2]>], z_mm: f64)
{
    let _ = write!(xml, "<Metal Name=\"pec_{index}\">");
    xml_polygon_primitives(xml, polygons, z_mm);
    xml.push_str("</Metal>\n");
}

fn xml_polygon_primitives(xml: &mut String, polygons: &[Vec<[f64; 2]>], z_mm: f64)
{
    xml.push_str("<Primitives>");
    for polygon in polygons
    {
        let _ = write!(xml, "<Polygon Priority=\"5\" NormDir=\"2\" Elevation=\"{z_mm}\">");
        for [x, y] in polygon
        {
            let _ = write!(xml, "<Vertex X1=\"{x}\" X2=\"{y}\"/>");
        }
        xml.push_str("</Polygon>");
    }
    xml.push_str("</Primitives>");
}

/// @brief 공통 취소 및 시간 상한으로 해석기의 직접 자식 프로세스를 관리한다.
fn run_native_child(executable: &Path, directory: &Path, args: &[&str], log_name: &str, failure: &'static str,
    limit: Duration, control: &RunControl<'_>) -> Result<(u32, f64)>
{
    control.check()?;
    let log = File::create(directory.join(log_name))?;
    let stderr = log.try_clone()?;
    let mut process = WorkerProcess::spawn(Command::new(executable).current_dir(directory)
        .args(args)
        .stdin(Stdio::null()).stdout(log).stderr(stderr))?;
    let start = Instant::now();
    let pid = process.id();
    if let Some(progress) = control.progress
    {
        progress.exited_id.store(0, Ordering::Release);
        progress.process_id.store(pid, Ordering::Release);
    }
    loop
    {
        let required = control.check().and_then(|()| {
            if start.elapsed() >= limit
            {
                return Err(Error::Resource("네이티브 해석 시간 상한을 초과했습니다."));
            }
            Ok(())
        });
        if let Err(error) = required
        {
            let killed = process.stop()?;
            if let Some(progress) = control.progress
            {
                progress.exited_id.store(pid, Ordering::Release);
                if killed
                {
                    progress.terminated_id.store(pid, Ordering::Release);
                }
            }
            return Err(error);
        }
        if let Some(status) = process.try_wait()?
        {
            if let Some(progress) = control.progress
            {
                progress.exited_id.store(pid, Ordering::Release);
            }
            if !status.success()
            {
                return Err(Error::Solver(failure));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok((pid, start.elapsed().as_secs_f64()))
}

fn transform_column(executable: &Path, directory: &Path, xml: &str, control: &RunControl<'_>) -> Result<Value>
{
    for name in radiation::SURFACE_FILES
    {
        control.check()?;
        artifact(directory, name)?;
    }
    fs::write(directory.join(radiation::TRANSFORM_INPUT), xml.as_bytes())?;
    let (pid, elapsed) = run_native_child(executable, directory, &[radiation::TRANSFORM_INPUT], radiation::TRANSFORM_LOG,
        "네이티브 NF2FF 변환이 실패 상태로 종료했습니다.", Duration::from_secs(120), control)?;
    let output = artifact(directory, radiation::FAR_FIELD_FILE)?;
    Ok(json!({"process_id":pid,"state":"completed","elapsed_seconds":elapsed,"hdf5_sha256":output["sha256"]}))
}

fn run_column(executable: &Path, directory: &Path, case: &NativeCase, port: usize, control: &RunControl<'_>) -> Result<Value>
{
    let args = ["pcb.xml", "--engine=multithreaded", "--numThreads=2", "--dump-statistics", "--exact-endcriteria"];
    let (pid, elapsed) = run_native_child(executable, directory, &args, "native.log",
        "openEMS가 실패 상태로 종료했습니다.", Duration::from_secs(PCB_EXCITATION_LIMIT_SECONDS), control)?;
    let bytes = read_limited(&directory.join("native.log"), RAW_LIMIT)?;
    let log = String::from_utf8_lossy(&bytes);
    if !log.contains("version v0.37.0") || !log.contains("CSXCAD -- Version: v0.7.0")
    {
        return Err(Error::Version("openEMS 0.37.0과 CSXCAD 0.7.0의 고정 실행이 필요합니다."));
    }
    let steps = log.lines().find_map(|line| line.trim().strip_prefix("Time for "))
        .and_then(|line| line.split_whitespace().next()).and_then(|count| count.parse::<u32>().ok())
        .ok_or(Error::Solver("네이티브 해석의 종료 반복 수가 없습니다."))?;
    if steps >= case.timesteps || log.contains("Max. number of timesteps was reached before the end-criteria")
    {
        return Err(Error::Diagnostic {
            code:"E_SOLVER", message:"네이티브 해석이 잔류 에너지 조건에 도달하지 못했습니다.",
            details:json!({"native_termination":{"state":"energy_threshold_unmet","excited_port":port,
                "process_id":pid,"timesteps":steps,"max_timesteps":case.timesteps,
                "target_energy_ratio":case.end_criterion,"elapsed_seconds":elapsed}}),
        });
    }
    Ok(json!({"process_id":pid,"state":"end_criterion_reached","timesteps":steps,
        "elapsed_seconds":elapsed}))
}

fn artifact(root: &Path, name: &str) -> Result<Value>
{
    let bytes = read_limited(&root.join(name), RAW_LIMIT).map_err(|error| match error
    {
        Error::Io(error) if name.ends_with(".h5") && error.kind() == std::io::ErrorKind::NotFound =>
            Error::MissingArtifact("openEMS가 계획한 필드 HDF5 원시 파일을 생성하지 않았습니다."),
        error => error,
    })?;
    field::check_raw(name, &bytes)?;
    Ok(json!({"uri":name,"bytes":bytes.len(),"sha256":sha256(&bytes)}))
}

type Complex = [f64; 2];
type Matrix = [[Complex; 2]; 2];
type ScatteringSample = Vec<Vec<Complex>>;
type Waveform = Vec<[f64; 2]>;

fn waveform(path: &Path) -> Result<Waveform>
{
    let raw = read_limited(path, RAW_LIMIT)?;
    waveform_bytes(&raw)
}

fn waveform_bytes(raw: &[u8]) -> Result<Waveform>
{
    let text = std::str::from_utf8(raw).map_err(|_| Error::Solver("포트 원시 파일을 해석할 수 없습니다."))?;
    let mut waveform: Waveform = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with(['%', '#']))
    {
        let mut fields = line.split_whitespace();
        let mut numeric = || fields.next().and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite()).ok_or(Error::Solver("유한한 포트 시간·값 표본이 필요합니다."));
        waveform.push([numeric()?, numeric()?]);
    }
    if waveform.len() < 3
    {
        return Err(Error::Solver("포트 시간 표본이 부족합니다."));
    }
    let dt = waveform[1][0] - waveform[0][0];
    if dt <= 0.0 || waveform.windows(2).any(|pair| {
        let step = pair[1][0] - pair[0][0];
        step <= 0.0 || (step - dt).abs() > dt * 5e-4
    })
    {
        return Err(Error::Solver("포트 원시 데이터의 시간 간격이 일정하지 않습니다."));
    }
    Ok(waveform)
}

fn spectrum(samples: &Waveform, frequency: f64) -> Complex
{
    let dt = samples[1][0] - samples[0][0];
    let [re, im] = samples.iter().fold([0.,0.], |[re, im], [time, amplitude]| {
        let (sin, cos) = (-std::f64::consts::TAU * frequency * time).sin_cos();
        [re + amplitude * cos, im + amplitude * sin]
    });
    [2.0 * dt * re, 2.0 * dt * im]
}

fn add(a: Complex, b: Complex) -> Complex
{
    [a[0] + b[0], a[1] + b[1]]
}

fn minus(a: Complex, b: Complex) -> Complex
{
    [a[0] - b[0], a[1] - b[1]]
}

fn scale(a: Complex, factor: f64) -> Complex
{
    [a[0] * factor, a[1] * factor]
}

fn times(a: Complex, b: Complex) -> Complex
{
    [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]]
}

fn norm(a: Complex) -> f64
{
    a[0].hypot(a[1])
}

fn div(a: Complex, b: Complex) -> Complex
{
    let [real, imaginary] = b;
    scale(times(a, [real, -imaginary]), 1.0 / (real * real + imaginary * imaginary))
}

fn scattering(mut a: Matrix, mut b: Matrix) -> Result<(Matrix, f64)>
{
    for column in 0..2
    {
        let amp = norm(a[column][column]);
        if amp <= 1e-18
        {
            return Err(Error::Solver("포트의 입사 스펙트럼이 너무 작습니다."));
        }
        for row in 0..2
        {
            a[row][column] = scale(a[row][column], 1.0 / amp);
            b[row][column] = scale(b[row][column], 1.0 / amp);
        }
    }
    let [[a11, a12], [a21, a22]] = a;
    let determinant = minus(times(a11, a22), times(a12, a21));
    let det = norm(determinant);
    let trace = a.iter().flatten().map(|a| norm(*a).powi(2)).sum::<f64>();
    let largest = 0.5 * (trace + (trace * trace - 4.0 * det * det).max(0.0).sqrt());
    let condition = largest / det;
    if !condition.is_finite() || condition > 1e8
    {
        return Err(Error::Solver("두 입사파의 행렬이 특이하거나 조건수가 높습니다."));
    }
    let s = b.map(|[b1, b2]| [
        div(minus(times(b1, a22), times(b2, a21)), determinant),
        div(minus(times(b2, a11), times(b1, a12)), determinant),
    ]);
    if s.iter().flatten().flatten().any(|value| !value.is_finite())
    {
        return Err(Error::Solver("복소 S행렬에 비유한 표본이 있습니다."));
    }
    Ok((s, condition))
}

fn calculate(case: &NativeCase, columns: &[Vec<(Waveform, Waveform)>], control: &RunControl<'_>)
    -> Result<(Vec<ScatteringSample>, f64)>
{
    if let [port] = case.ports.as_slice()
    {
        return calculate_reflection(&case.frequency_hz, port.resistance_ohm, &columns[0][0], control);
    }
    let mut networks = Vec::with_capacity(case.frequency_hz.len());
    let mut maximum = 0.0_f64;
    for &frequency in &case.frequency_hz
    {
        control.check()?;
        let (mut a, mut b) = ([[[0.;2];2];2], [[[0.;2];2];2]);
        for (excited, column) in columns.iter().enumerate()
        {
            for (index, (voltage, current)) in column.iter().enumerate()
            {
                let resistance = case.ports[index].resistance_ohm;
                let u = spectrum(voltage, frequency);
                let zi = scale(spectrum(current, frequency), resistance);
                let factor = 0.5 / resistance.sqrt();
                a[index][excited] = scale(add(u, zi), factor);
                b[index][excited] = scale(minus(u, zi), factor);
            }
        }
        let (matrix, condition) = scattering(a, b)?;
        maximum = maximum.max(condition);
        networks.push(matrix.map(|row| row.to_vec()).to_vec());
    }
    Ok((networks, maximum))
}

/// @brief 단일 급전의 입사 전압과 반사 전압을 같은 원래 기준 저항에서 구한다.
fn calculate_reflection(frequencies: &[f64], resistance: f64, (voltage,current): &(Waveform, Waveform),
    control: &RunControl<'_>) -> Result<(Vec<ScatteringSample>, f64)>
{
    let mut drives = Vec::with_capacity(frequencies.len());
    let mut spectrum_rows = Vec::with_capacity(frequencies.len());
    for &frequency in frequencies
    {
        control.check()?;
        let voltage = spectrum(voltage, frequency);
        let current = spectrum(current, frequency);
        let incident = scale(add(voltage, scale(current, resistance)), 0.5);
        let drive = norm(incident);
        let current_size = norm(current);
        if !drive.is_finite() || drive == 0. || !current_size.is_finite() || current_size <= 1e-24
        {
            return Err(Error::Solver("단일 포트의 입사 스펙트럼 또는 전류가 유효하지 않습니다."));
        }
        drives.push(drive);
        let s11 = div(minus(voltage, incident), incident);
        if !s11.iter().all(|value| value.is_finite())
        {
            return Err(Error::Solver("복소 S11에 비유한 표본이 있습니다."));
        }
        spectrum_rows.push(vec![vec![s11]]);
    }
    let strongest = drives.iter().copied().fold(0., f64::max);
    if strongest <= 1e-18 || drives.iter().any(|drive| *drive <= strongest * 1e-4)
    {
        return Err(Error::Solver("단일 포트의 입사 스펙트럼이 너무 작습니다."));
    }
    Ok((spectrum_rows, 1.))
}

fn touchstone(case: &NativeCase, matrices: &[ScatteringSample]) -> String
{
    let count = case.ports.len();
    let mut text = format!("[Version] 2.0\n# Hz S RI R {}\n[Number of Ports] {count}\n", case.ports[0].resistance_ohm);
    if count == 2
    {
        text.push_str("[Two-Port Data Order] 12_21\n");
    }
    let _ = write!(text, "[Number of Frequencies] {}\n[Reference]", matrices.len());
    for port in &case.ports
    {
        let _ = write!(text, " {}", port.resistance_ohm);
    }
    text.push_str("\n[Matrix Format] Full\n[Network Data]\n");
    for (frequency, matrix) in case.frequency_hz.iter().zip(matrices)
    {
        let _ = write!(text, "{frequency:.17e}");
        for [re, im] in matrix.iter().flatten()
        {
            let _ = write!(text, " {re:.17e} {im:.17e}");
        }
        text.push('\n');
    }
    text.push_str("[End]\n");
    text
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn non_diagonal_incident_matrix_retains_both_complex_ports()
    {
        let expected: Matrix = [[[0.15, 0.2], [0.3, -0.25]], [[-0.1, 0.4], [0.2, 0.1]]];
        let incident: Matrix = [[[2.0, 0.2], [0.1, -0.2]], [[0.2, 0.4], [3.0, -0.6]]];
        let outgoing = expected.map(|row| std::array::from_fn(|column| {
            add(times(row[0], incident[0][column]), times(row[1], incident[1][column]))
        }));
        let (actual, condition) = scattering(incident, outgoing).unwrap();
        assert!(condition < 2.0);
        for (actual, expected) in actual.iter().flatten().zip(expected.iter().flatten())
        {
            assert!(norm(minus(*actual, *expected)) < 1e-12);
        }
    }
}
