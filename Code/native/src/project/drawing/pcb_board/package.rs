//! @brief 봉인 KiCad 보드와 동반 설정을 게시하고 해당 원본으로 새 검수 기록을 만든다.

use super::{BOARD_FORMAT, BOARD_PRODUCER, BOARD_PROFILE, Board, fill, review_hash, writer};
use crate::project::{Project, write_immutable};
use crate::canonical::sha256;
use crate::jobs::{Job, Operation};
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use uuid::Uuid;

const FILE_BYTES: u64 = 16 * 1024 * 1024;
const PACKAGE_BYTES: u64 = 64 * 1024 * 1024;
const MANIFEST_SCHEMA: &str = "rfad.exchange-package/0.1";
const SIDECAR_SCHEMA: &str = "rfad.exchange-sidecar/0.1";
const JSON: &str = "application/json";

#[derive(Clone,Copy)]
struct Kind
{
    name: &'static str,
    role: &'static str,
    media: &'static str,
}

const BOARD: Kind = Kind {name:"board.kicad_pcb",role:"pcb_geometry",media:"application/x-kicad-pcb"};
const SETTINGS: Kind = Kind {name:"board.kicad_pro",role:"recipient_settings",media:JSON};
const VALIDATION: Kind = Kind {name:"validation.json",role:"verification",media:JSON};
const SOURCE: Kind = Kind {name:"sidecar.json",role:"source",media:JSON};
const MANIFEST: Kind = Kind {name:"manifest.json",role:"manifest",media:JSON};
const RECEPTION: Kind = Kind {name:"verification-report.json",role:"verification",media:JSON};

struct File
{
    kind: Kind,
    raw: Vec<u8>,
}

impl File
{
    /// @brief 읽은 바이트, 고정 파일명과 닫힌 역할을 하나로 묶는다.
    fn new(kind: Kind, raw: Vec<u8>) -> Result<Self>
    {
        if raw.is_empty() || raw.len() as u64 > FILE_BYTES
        {
            return Err(Error::Resource("KiCad 패키지 개별 파일의 지원 범위는 1바이트~16 MiB입니다."));
        }
        Ok(Self {kind,raw})
    }

    fn json(kind: Kind, json: &Value) -> Result<Self>
    {
        Self::new(kind,canonical_bytes(json)?)
    }

    fn record(&self) -> Value
    {
        json!({"path":self.kind.name,"role":self.kind.role,"media_type":self.kind.media,
            "bytes":self.raw.len(),"sha256":sha256(&self.raw)})
    }

    fn reference(&self, parent: &str, run: Uuid, snapshot: &Value) -> Value
    {
        json!({"artifact_id":Uuid::new_v5(&run,self.kind.name.as_bytes()),"uri":format!("{parent}/{}",self.kind.name),
            "role":self.kind.role,"media_type":self.kind.media,"bytes":self.raw.len(),"sha256":sha256(&self.raw),
            "run_id":run,"snapshot_id":snapshot["snapshot_id"],"producer":BOARD_PRODUCER,"profile_id":BOARD_PROFILE,
            "status":"generated_unverified"})
    }
}

struct Original<'a>
{
    job: &'a Job,
    result: &'a Value,
    manifest: Value,
}

impl Project
{
    /// @brief 오래된 표시 전용 영수증 및 변경된 원본의 검토 토큰으로 파일을 발행하지 않는다.
    pub(crate) fn check_pcb_board_build(&self, input: &Value) -> Result<()>
    {
        let snapshot = self.board_snapshot(input)?;
        if input["review_hash"].as_str() != Some(review_hash(&snapshot)?.as_str())
        {
            return Err(Error::Conflict("검토한 KiCad 보드의 원본 또는 발행기가 변경되었습니다."));
        }
        let document = self.frozen_source(&snapshot)?;
        let board = Board::read(&document,&snapshot)?;
        board.preview(None)?;
        writer::Model::read(&board)?;
        Ok(())
    }

    /// @brief 독립 읽기를 통과한 파일 세트를 원자적으로 게시하고 원래 모델을 연결한다.
    pub(in crate::project) fn publish_pcb_board(&self, run: Uuid, input: &Value) -> Result<Value>
    {
        let snapshot = self.board_snapshot(input)?;
        let digest = review_hash(&snapshot)?;
        if input["review_hash"] != digest
        {
            return Err(Error::Conflict("검토한 KiCad 보드의 원본 또는 발행기가 변경되었습니다."));
        }
        let document = self.frozen_source(&snapshot)?;
        let board = Board::read(&document,&snapshot)?;
        board.preview(None)?;
        let model = writer::Model::read(&board)?;
        let geometry = File::new(BOARD,model.encode()?)?;
        let reader = model.verify(&geometry.raw)?;
        let report = verification(&reader);
        let settings = File::json(SETTINGS,&writer::project_settings())?;
        let mut files = vec![geometry,settings,File::json(VALIDATION,&report)?];
        let captured = json!({"snapshot":snapshot,"profile":BOARD_PROFILE,"format":BOARD_FORMAT,"options":input["options"],
            "source_hash":snapshot["content_hash"],"producer":BOARD_PRODUCER,"review_hash":digest,"version":writer::FORMAT_VERSION});
        let mut records = files.iter().map(File::record).collect::<Vec<_>>();
        let sidecar = json!({"schema":SIDECAR_SCHEMA,"snapshot":snapshot,"profile":BOARD_PROFILE,"run_id":run,
            "input_sha256":canonical_hash(&captured)?,"format":BOARD_FORMAT,"options":input["options"],"source_semantics":document,
            "source_bindings":{"names":board.names,"dimensions":[]},"omissions":board.omissions,"files":records,
            "verification":report,"native_input":captured});
        let source = File::json(SOURCE,&sidecar)?;
        records.push(source.record());
        files.push(source);
        let manifest = json!({"schema":MANIFEST_SCHEMA,"profile":BOARD_PROFILE,"source_snapshot":snapshot,"run_id":run,
            "status":"generated_unverified","format":BOARD_FORMAT,"files":records,"verification":report});
        files.push(File::json(MANIFEST,&manifest)?);
        let artifacts_folder = format!("{}/artifacts",self.api_path()?);
        let parent = self.owned_subfolder(&artifacts_folder)?;
        let target = parent.join(run.to_string());
        publish_files(&parent,&target,&files)?;
        let path = format!("{artifacts_folder}/{run}");
        let refs = files.iter().map(|file| file.reference(&path,run,&snapshot)).collect::<Vec<_>>();
        for (file,reference) in files.iter().zip(&refs)
        {
            let reopened = self.read_artifact_reference(reference,FILE_BYTES)?;
            if reopened != file.raw
            {
                return Err(Error::Integrity("KiCad 보드의 게시 파일 바이트가 원래 검토와 다릅니다."));
            }
            if file.kind.name == BOARD.name
            {
                model.verify(&reopened)?;
            }
        }
        Ok(json!({"snapshot":snapshot,"profile":BOARD_PROFILE,"format":BOARD_FORMAT,"status":"generated_unverified",
            "artifacts":refs,"prepared_artifacts":refs,"verification":report,"kernel_independent":false,
            "manufacturing_verified":false,"physics_verified":false}))
    }

    /// @brief 다른 재검수 형식과 구분되는 현재 프로젝트의 KiCad 작업을 찾는다.
    pub(crate) fn is_pcb_board_output(&self, id: Uuid) -> bool
    {
        self.state.jobs.values().any(|job| job.id == id && matches!(job.operation,Operation::PcbBoardBuild {..}))
    }

    /// @brief 선택한 KiCad 보드 발행과 매니페스트가 실제 완료 작업의 등록 내용인지 확인한다.
    pub(crate) fn check_pcb_board_reception(&self, id: Uuid, digest: &str) -> Result<()>
    {
        self.pcb_board_original(id,digest).map(|_| ())
    }

    fn pcb_board_original(&self, id: Uuid, digest: &str) -> Result<Original<'_>>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && job.state() == "completed"
            && matches!(job.operation,Operation::PcbBoardBuild {..}))
            .ok_or(Error::NotFound("현재 프로젝트의 완료된 KiCad 보드 발행이 필요합니다."))?;
        let result = job.events.last().and_then(|event| event.get("operation_result"))
            .ok_or(Error::Integrity("등록한 KiCad 보드 발행에 결과가 없습니다."))?;
        let reference = artifact(result,MANIFEST.role)?;
        if reference["sha256"] != digest || reference["uri"] != format!("{}/artifacts/{}/{}",self.api_path()?,job.run_id,MANIFEST.name)
            || reference["run_id"] != json!(job.run_id)
        {
            return Err(Error::Integrity("KiCad 재검수에 등록된 원래 매니페스트의 위치 또는 해시가 다릅니다."));
        }
        let manifest: Value = serde_json::from_slice(&self.read_artifact_reference(reference,FILE_BYTES)?)?;
        Ok(Original {job,result,manifest})
    }

    /// @brief 읽기 검증을 독립 작업에 기록하고 원래 보드와 보고서는 수정하지 않는다.
    pub(in crate::project) fn verify_pcb_board(&self, run: Uuid, id: Uuid, digest: &str) -> Result<Value>
    {
        let original = self.pcb_board_original(id,digest)?;
        let Operation::PcbBoardBuild {input} = &original.job.operation else
        {
            return Err(Error::Integrity("KiCad 보드의 재검수 원본 작업이 다릅니다."));
        };
        let snapshot = &original.result["snapshot"];
        let registered = self.board_snapshot(input)?;
        let manifest = &original.manifest;
        if snapshot != &registered || manifest["source_snapshot"] != *snapshot || manifest["format"] != BOARD_FORMAT
            || manifest["profile"] != BOARD_PROFILE || manifest["status"] != "generated_unverified"
            || manifest["schema"] != MANIFEST_SCHEMA || manifest["run_id"] != json!(original.job.run_id)
        {
            return Err(Error::Integrity("KiCad 보드의 원래 매니페스트와 봉인 개정이 다릅니다."));
        }
        let entries = manifest["files"].as_array().filter(|rows| rows.len() == 4)
            .ok_or(Error::Integrity("KiCad 보드의 원래 매니페스트에는 등록 파일 네 개가 필요합니다."))?;
        let original_folder = format!("{}/artifacts/{}",self.api_path()?,original.job.run_id);
        let reader_folder = self.root.join(&original_folder);
        check_folder(&reader_folder,5)?;
        let mut payloads = Vec::new();
        for (kind,entry) in [BOARD,SETTINGS,VALIDATION,SOURCE].into_iter().zip(entries)
        {
            let reference = artifact(original.result,kind.role)?;
            if reference["uri"] != format!("{original_folder}/{}",kind.name) || reference["run_id"] != manifest["run_id"]
                || reference["snapshot_id"] != snapshot["snapshot_id"]
            {
                return Err(Error::Integrity("KiCad 보드에 등록한 원래 파일의 소유가 다릅니다."));
            }
            let file = File::new(kind,self.read_artifact_reference(reference,FILE_BYTES)?)?;
            if file.record() != *entry
            {
                return Err(Error::Integrity("KiCad 보드에 등록한 원래 파일의 역할 또는 해시가 다릅니다."));
            }
            payloads.push(file);
        }
        check_file_bytes(&payloads)?;
        let document = self.frozen_source(snapshot)?;
        let sidecar: Value = serde_json::from_slice(&payloads[3].raw)?;
        let old_report: Value = serde_json::from_slice(&payloads[2].raw)?;
        let settings: Value = serde_json::from_slice(&payloads[1].raw)?;
        let saved_input = &sidecar["native_input"];
        if sidecar["schema"] != SIDECAR_SCHEMA || sidecar["snapshot"] != *snapshot || sidecar["run_id"] != manifest["run_id"]
            || sidecar["profile"] != BOARD_PROFILE || sidecar["format"] != BOARD_FORMAT || sidecar["source_semantics"] != document
            || sidecar["options"] != input["options"] || saved_input["producer"] != BOARD_PRODUCER
            || saved_input["snapshot"] != *snapshot || saved_input["review_hash"] != input["review_hash"]
            || sidecar["input_sha256"] != canonical_hash(saved_input)? || settings != writer::project_settings()
            || sidecar["verification"] != old_report || manifest["verification"] != old_report
            || original.result["verification"] != old_report || sidecar["files"] != json!(&entries[..3])
        {
            return Err(Error::Integrity("KiCad 재검수의 원문, 기술 설정 또는 이전 검수 자료가 원래 발행과 다릅니다."));
        }
        let board = Board::read(&document,snapshot)?;
        if sidecar["source_bindings"]["names"] != json!(board.names) || sidecar["omissions"] != json!(board.omissions)
        {
            return Err(Error::Integrity("KiCad 원문 이름과 제외 자료가 봉인된 원본과 다릅니다."));
        }
        let model = writer::Model::read(&board)?;
        let reader = model.verify(&payloads[0].raw)?;
        let mut report = verification(&reader);
        report["snapshot"] = snapshot.clone();
        report["original_job_id"] = json!(id);
        report["original_run_id"] = json!(original.job.run_id);
        report["source_manifest_sha256"] = json!(digest);
        let file = File::json(RECEPTION,&report)?;
        let artifact_folder = format!("{}/artifacts",self.api_path()?);
        let parent = self.owned_subfolder(&artifact_folder)?;
        let target = parent.join(run.to_string());
        publish_files(&parent,&target,std::slice::from_ref(&file))?;
        let parent = format!("{artifact_folder}/{run}");
        let reference = file.reference(&parent,run,snapshot);
        if self.read_artifact_reference(&reference,FILE_BYTES)? != file.raw
        {
            return Err(Error::Integrity("게시한 KiCad 재검수 보고서의 바이트가 다릅니다."));
        }
        Ok(json!({"snapshot":snapshot,"profile":BOARD_PROFILE,"format":BOARD_FORMAT,"status":"passed_profile","verification":report,
            "original_job_id":id,"source_manifest_sha256":digest,"artifacts":[reference],"prepared_artifacts":[reference],
            "kernel_independent":false,"manufacturing_verified":false,"physics_verified":false}))
    }
}

fn verification(reader: &Value) -> Value
{
    json!({"schema":"rfad.exchange-verification/0.1","status":"passed_profile","profile":BOARD_PROFILE,
        "checks":["원래 PCB 스냅샷과 재료·층·net 대응","독립 S-expression 읽기","공통 원점과 실제 mm",
            "보드 외곽·트랙·패드·기계 홀·슬롯의 보존","공구·제조·RF 물성의 미정 원문 보존"],
        "reader":reader,"kernel_independent":false,"manufacturing_verified":false,"physics_verified":false,
        "recipient_application_verified":false,
        "limits":{"coordinate_quantum_mm":fill::QUANTUM_MM,"polygon_cache_chord_mm":fill::CHORD_MM,"manufacturing_tolerance":null,"tool_diameter_inferred":false,
            "kicad_refill_verified_by_this_report":false,"kicad_settings_are_manufacturing_rules":false,
            "original_rf_semantics":"sidecar_only","unknown_receiver_material_defaults":"not_authoritative"}})
}

fn artifact<'a>(result: &'a Value, role: &str) -> Result<&'a Value>
{
    let mut selected = result["artifacts"].as_array().into_iter().flatten().filter(|row| row["role"] == role);
    let file = selected.next().ok_or(Error::Integrity("KiCad 보드 발행의 필수 파일 참조가 없습니다."))?;
    if selected.next().is_some()
    {
        return Err(Error::Integrity("KiCad 보드 발행에 필수 역할 파일이 둘 이상 있습니다."));
    }
    Ok(file)
}

fn check_file_bytes(files: &[File]) -> Result<()>
{
    if files.iter().map(|file| file.raw.len() as u64).sum::<u64>() > PACKAGE_BYTES
    {
        return Err(Error::Resource("KiCad 전체 패키지가 64 MiB 상한을 초과했습니다."));
    }
    Ok(())
}

fn check_folder(path: &Path, count: usize) -> Result<()>
{
    if !fs::symlink_metadata(path)?.file_type().is_dir() || path.canonicalize()? != path
    {
        return Err(Error::Integrity("KiCad 발행 폴더가 프로젝트의 일반 저장 위치와 다릅니다."));
    }
    let paths = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
    if paths.len() != count
    {
        return Err(Error::Integrity("KiCad 발행 폴더에 기록에 없는 파일이 있습니다."));
    }
    for entry in paths
    {
        if !entry.file_type()?.is_file()
        {
            return Err(Error::Integrity("KiCad 발행 폴더에 일반 파일이 아닌 항목이 있습니다."));
        }
    }
    Ok(())
}

/// @brief 임시 폴더에 전부 저장하고 원래 요청 폴더가 있으면 읽기 검수로 복구한다.
fn publish_files(parent: &Path, target: &Path, files: &[File]) -> Result<()>
{
    check_file_bytes(files)?;
    match fs::symlink_metadata(target)
    {
        Ok(_) => (),
        Err(error) if error.kind() == ErrorKind::NotFound =>
        {
            let temporary = tempfile::Builder::new().prefix(".tracewave-kicad-").tempdir_in(parent)?;
            let staged = temporary.path().join("publish");
            fs::create_dir(&staged)?;
            for file in files
            {
                write_immutable(&staged.join(file.kind.name),&file.raw)?;
            }
            crate::archive::publish_project_folder(&staged,target)?;
        }
        Err(error) => return Err(error.into()),
    }
    check_folder(target,files.len())
}
