//! @brief CAM 전층과 실제 드릴을 원자적으로 발행하고 소유 산출물만 다시 검수한다.

use super::{CAM_FORMAT, CAM_PROFILE, PRODUCER, review_hash};
use super::{model, reader, writer};
use super::super::{Board, package::publish_payloads, records};
use crate::canonical::sha256;
use crate::jobs::{Job,Operation};
use crate::project::Project;
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

const MANIFEST_SCHEMA: &str = "rfad.exchange-package/0.1";
const SIDECAR_SCHEMA: &str = "rfad.exchange-sidecar/0.1";

struct File
{
    name: String,
    role: &'static str,
    media: &'static str,
    raw: Vec<u8>,
}

impl File
{
    /// @brief 실제 사용 파일의 바이트에 닫힌 확장자와 역할을 결합한다.
    fn new(name: &str, raw: Vec<u8>) -> Result<Self>
    {
        let (role,media) = if name == "outline.gbr" || name.strip_prefix("layer-").and_then(|name| name.strip_suffix(".gbr"))
            .is_some_and(|index| index.len() == 2 && index.bytes().all(|byte| byte.is_ascii_digit()) && index.parse::<u8>().is_ok_and(|index| (1..=36).contains(&index)))
        {
            ("fabrication_geometry","application/x-gerber")
        }
        else
        {
            match name
            {
                "plated.xnc" | "nonplated.xnc" => ("drill","application/x-excellon"),
                "fabrication.gbrjob" => ("job","application/json"),
                "sidecar.json" => ("source","application/json"),
                "validation.json" | "verification-report.json" => ("verification","application/json"),
                "manifest.json" => ("manifest","application/json"),
                _ => return Err(Error::Schema("고정 CAM 프로파일에 등록할 수 없는 파일명입니다.")),
            }
        };
        if raw.is_empty() || raw.len() > model::FILE_LIMIT
        {
            return Err(Error::Resource("CAM 개별 파일의 유한 바이트 상한을 초과했습니다."));
        }
        Ok(Self {name:name.to_owned(),role,media,raw})
    }

    fn json(name: &str, value: &Value) -> Result<Self>
    {
        Self::new(name,canonical_bytes(value)?)
    }

    fn entry(&self) -> Value
    {
        json!({"path":self.name,"role":self.role,"media_type":self.media,"bytes":self.raw.len(),"sha256":sha256(&self.raw)})
    }

    fn artifact(&self, folder: &str, run: Uuid, snapshot: &Value) -> Value
    {
        json!({"artifact_id":Uuid::new_v5(&run,self.name.as_bytes()),"uri":format!("{folder}/{}",self.name),
            "role":self.role,"media_type":self.media,"bytes":self.raw.len(),"sha256":sha256(&self.raw),
            "run_id":run,"snapshot_id":snapshot["snapshot_id"],"producer":PRODUCER,"profile_id":CAM_PROFILE,
            "status":"generated_unverified"})
    }
}

impl Project
{
    /// @brief 순서까지 검토한 층 세트와 고정 스냅샷의 원본을 발행 접수와 대조한다.
    pub(crate) fn check_cam_build(&self, request: &Value) -> Result<()>
    {
        let snapshot = self.board_snapshot(request)?;
        let options = &request["options"];
        if request["review_hash"] != review_hash(&snapshot,options)?
        {
            return Err(Error::Conflict("검토한 CAM 스냅샷, 층 순서 또는 발행기가 변경되었습니다."));
        }
        let document = self.frozen_source(&snapshot)?;
        let order = records(&options["layer_ids"]);
        let board = Board::read_for(&document,&snapshot,Some(order))?;
        model::Model::read(&board,order)?;
        Ok(())
    }

    /// @brief 전체 세트의 원본과 파일·검수 바이트를 한 실행 폴더에 함께 게시한다.
    pub(in crate::project) fn publish_cam(&self, run: Uuid, request: &Value) -> Result<Value>
    {
        let snapshot = self.board_snapshot(request)?;
        let options = &request["options"];
        let digest = review_hash(&snapshot,options)?;
        if request["review_hash"] != digest
        {
            return Err(Error::Conflict("검토한 CAM 스냅샷, 층 순서 또는 발행기가 변경되었습니다."));
        }
        let document = self.frozen_source(&snapshot)?;
        let order = records(&options["layer_ids"]);
        let board = Board::read_for(&document,&snapshot,Some(order))?;
        let model = model::Model::read(&board,order)?;
        let mut files = Vec::new();
        for (name,plot) in &model.plots
        {
            files.push(File::new(name,writer::gerber(plot)?)?);
        }
        for (name,drills) in &model.drills
        {
            files.push(File::new(name,writer::xnc(drills)?)?);
        }
        files.push(File::json("fabrication.gbrjob",&model.job)?);
        let report = verification(&model,&files)?;
        files.push(File::json("validation.json",&report)?);
        let captured = json!({"snapshot":snapshot,"profile":CAM_PROFILE,"format":CAM_FORMAT,"options":options,
            "source_hash":snapshot["content_hash"],"producer":PRODUCER,"review_hash":digest});
        let mut entries = files.iter().map(File::entry).collect::<Vec<_>>();
        let sidecar = json!({"schema":SIDECAR_SCHEMA,"snapshot":snapshot,"run_id":run,"profile":CAM_PROFILE,"format":CAM_FORMAT,
            "source_semantics":document,"input_sha256":canonical_hash(&captured)?,"native_input":captured,"options":options,
            "source_bindings":{"names":board.names,"dimensions":[]},"omissions":board.omissions,"files":entries,"verification":report});
        let source = File::json("sidecar.json",&sidecar)?;
        entries.push(source.entry());
        files.push(source);
        let manifest = json!({"schema":MANIFEST_SCHEMA,"profile":CAM_PROFILE,"format":CAM_FORMAT,"source_snapshot":snapshot,
            "run_id":run,"status":"generated_unverified","files":entries,"verification":report});
        files.push(File::json("manifest.json",&manifest)?);
        let refs = self.cam_publish_files(run,&snapshot,&files)?;
        Ok(json!({"snapshot":snapshot,"profile":CAM_PROFILE,"format":CAM_FORMAT,"status":"generated_unverified",
            "artifacts":refs,"prepared_artifacts":refs,"verification":report,"kernel_independent":false,
            "manufacturing_verified":false,"physics_verified":false}))
    }

    pub(crate) fn is_cam_output(&self, id: Uuid) -> bool
    {
        self.state.jobs.values().any(|job| job.id == id && matches!(job.operation,Operation::PcbCamBuild {..}))
    }

    /// @brief 재검수 원본이 현재 프로젝트가 소유한 완료 발행인지 확인한다.
    pub(crate) fn check_cam_reception(&self, id: Uuid, digest: &str) -> Result<()>
    {
        self.cam_original(id,digest).map(|_| ())
    }

    fn cam_original(&self, id: Uuid, digest: &str) -> Result<(&Job,&Value,Value)>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && job.state() == "completed"
            && matches!(job.operation,Operation::PcbCamBuild {..}))
            .ok_or(Error::NotFound("현재 프로젝트의 완료한 CAM 발행이 필요합니다."))?;
        let result = job.events.last().and_then(|event| event.get("operation_result"))
            .ok_or(Error::Integrity("CAM 작업의 완료 자료가 없습니다."))?;
        let prefix = format!("{}/artifacts/{}",self.api_path()?,job.run_id);
        let reference = artifact(result,&prefix,"manifest.json")?;
        if reference["sha256"] != digest || reference["run_id"] != json!(job.run_id)
        {
            return Err(Error::Integrity("CAM 검수의 원래 매니페스트 위치 또는 SHA-256이 다릅니다."));
        }
        let manifest: Value = serde_json::from_slice(&self.read_artifact_reference(reference,model::FILE_LIMIT as u64)?)?;
        super::super::registration::check(result, &manifest, &prefix, job.run_id, PRODUCER)?;
        Ok((job,result,manifest))
    }

    /// @brief 보존한 모든 파일을 다시 읽어 실제 배치, 완성 치수와 원본의 결합을 검수한다.
    pub(in crate::project) fn verify_cam(&self, run: Uuid, original: Uuid, digest: &str) -> Result<Value>
    {
        let (job,result,manifest) = self.cam_original(original,digest)?;
        let Operation::PcbCamBuild {input} = &job.operation else
        {
            return Err(Error::Integrity("CAM 재검수의 원래 발행 종류가 다릅니다."));
        };
        let snapshot = &result["snapshot"];
        if snapshot != &self.board_snapshot(input)? || manifest["source_snapshot"] != *snapshot
            || manifest["schema"] != MANIFEST_SCHEMA || manifest["run_id"] != json!(job.run_id)
            || manifest["profile"] != CAM_PROFILE || manifest["format"] != CAM_FORMAT || manifest["status"] != "generated_unverified"
        {
            return Err(Error::Integrity("CAM 재검수의 고정 원본과 매니페스트가 다릅니다."));
        }
        let document = self.frozen_source(snapshot)?;
        let order = records(&input["options"]["layer_ids"]);
        let board = Board::read_for(&document,snapshot,Some(order))?;
        let model = model::Model::read(&board,order)?;
        let names = model.plots.iter().map(|(name,_)| name.as_str()).chain(model.drills.iter().map(|(name,_)| *name))
            .chain(["fabrication.gbrjob","validation.json","sidecar.json"]).collect::<Vec<_>>();
        let entries = manifest["files"].as_array().filter(|rows| rows.len() == names.len())
            .ok_or(Error::Integrity("CAM 재검수의 실제 파일 수가 매니페스트와 다릅니다."))?;
        let prefix = format!("{}/artifacts/{}",self.api_path()?,job.run_id);
        super::super::package::check_folder(&self.root.join(&prefix),entries.len()+1)?;
        let mut files = Vec::new();
        let mut total = 0u64;
        for (name,entry) in names.into_iter().zip(entries)
        {
            total += entry["bytes"].as_u64().filter(|size| (1..=model::FILE_LIMIT as u64).contains(size))
                .ok_or(Error::Resource("CAM 재검수의 개별 파일이 16 MiB 상한을 벗어났습니다."))?;
            if total > 64*1024*1024
            {
                return Err(Error::Resource("CAM 재검수의 전체 파일이 64 MiB 상한을 초과했습니다."));
            }
            let reference = artifact(result,&prefix,name)?;
            if reference["run_id"] != manifest["run_id"] || reference["snapshot_id"] != snapshot["snapshot_id"]
            {
                return Err(Error::Integrity("CAM 실제 파일의 원래 작업 또는 스냅샷이 다릅니다."));
            }
            let raw = self.read_artifact_reference(reference,model::FILE_LIMIT as u64)?;
            let file = File::new(name,raw)?;
            if file.entry() != *entry
            {
                return Err(Error::Integrity("원래 CAM 실제 파일의 등록 내용이 다릅니다."));
            }
            files.push(file);
        }
        let sidecar: Value = serde_json::from_slice(&files[entries.len()-1].raw)?;
        let previous_report: Value = serde_json::from_slice(&files[entries.len()-2].raw)?;
        let captured = &sidecar["native_input"];
        if sidecar["schema"] != SIDECAR_SCHEMA || sidecar["snapshot"] != *snapshot || sidecar["source_semantics"] != document
            || sidecar["run_id"] != manifest["run_id"] || sidecar["profile"] != CAM_PROFILE || sidecar["format"] != CAM_FORMAT
            || sidecar["options"] != input["options"] || captured["review_hash"] != input["review_hash"] || captured["producer"] != PRODUCER
            || captured["snapshot"] != *snapshot || sidecar["input_sha256"] != canonical_hash(captured)?
            || sidecar["omissions"] != json!(board.omissions) || sidecar["source_bindings"]["names"] != json!(board.names)
            || sidecar["verification"] != previous_report || manifest["verification"] != previous_report
            || result["verification"] != previous_report || sidecar["files"] != json!(&entries[..entries.len()-1])
        {
            return Err(Error::Integrity("CAM sidecar, 이전 검수 또는 고정 원문이 원래 발행과 다릅니다."));
        }
        let mut report = verification(&model,&files[..entries.len()-2])?;
        report["original_job_id"] = json!(original);
        report["original_run_id"] = manifest["run_id"].clone();
        report["source_manifest_sha256"] = json!(digest);
        report["snapshot"] = snapshot.clone();
        let refs = self.cam_publish_files(run,snapshot,&[File::json("verification-report.json",&report)?])?;
        Ok(json!({"snapshot":snapshot,"profile":CAM_PROFILE,"format":CAM_FORMAT,"status":"passed_profile",
            "verification":report,"original_job_id":original,"source_manifest_sha256":digest,
            "artifacts":refs,"prepared_artifacts":refs,"kernel_independent":false,
            "manufacturing_verified":false,"physics_verified":false}))
    }

    fn cam_publish_files(&self, run: Uuid, snapshot: &Value, files: &[File]) -> Result<Vec<Value>>
    {
        let outer = format!("{}/artifacts",self.api_path()?);
        let parent = self.owned_subfolder(&outer)?;
        let target = parent.join(run.to_string());
        let data = files.iter().map(|file| (file.name.as_str(),file.raw.as_slice())).collect::<Vec<_>>();
        publish_payloads(&parent,&target,&data,".tracewave-cam-")?;
        let prefix = format!("{outer}/{run}");
        let refs = files.iter().map(|file| file.artifact(&prefix,run,snapshot)).collect::<Vec<_>>();
        for (file,reference) in files.iter().zip(&refs)
        {
            if self.read_artifact_reference(reference,model::FILE_LIMIT as u64)? != file.raw
            {
                return Err(Error::Integrity("게시한 CAM 파일의 바이트가 실제 검토와 다릅니다."));
            }
        }
        Ok(refs)
    }
}

/// @brief 파일의 독립 파서가 해석한 좌표, 속성과 완성 치수가 봉인 모델을 복원하는지 확인한다.
fn verification(model: &model::Model, files: &[File]) -> Result<Value>
{
    if files.len() != model.plots.len()+model.drills.len()+1
    {
        return Err(Error::Integrity("CAM의 실제 파일 수가 고정 층 목록과 다릅니다."));
    }
    let mut functions = BTreeMap::new();
    let mut images = Vec::new();
    for (file,(name,expected)) in files.iter().zip(&model.plots)
    {
        let actual = reader::gerber(&file.raw)?;
        if file.name != *name || &actual != expected
        {
            return Err(Error::Integrity("Gerber의 실제 파일명, 속성 또는 좌표가 고정 입력과 다릅니다."));
        }
        images.push(json!({"path":name,"objects":actual.objects.len(),"function":actual.function,"polarity":actual.polarity}));
        functions.insert(name.clone(),(actual.function,actual.polarity));
    }
    let mut holes = 0;
    for (file,(name,expected)) in files[model.plots.len()..].iter().zip(&model.drills)
    {
        let actual = reader::xnc(&file.raw)?;
        if file.name != *name || &actual != expected
        {
            return Err(Error::Integrity("XNC의 실제 도금 그룹, 원래 홀 또는 완성 치수가 고정 입력과 다릅니다."));
        }
        holes += actual.objects.len();
        functions.insert((*name).to_owned(),(actual.function,"Positive".to_owned()));
    }
    let job = files.last().ok_or(Error::Integrity("CAM의 실제 Job 파일이 없습니다."))?;
    if job.name != "fabrication.gbrjob"
    {
        return Err(Error::Integrity("CAM의 마지막 제조 자료는 고정 Job 파일이어야 합니다."));
    }
    reader::job(&job.raw,&model.job,&functions)?;
    Ok(json!({"schema":"rfad.exchange-verification/0.1","status":"passed_profile","profile":CAM_PROFILE,
        "checks":["전층 목록과 실제 파일 역할","독립 Gerber·XNC·Job 읽기","공통 좌표와 원래 객체 및 net",
            "구리와 제조 개구 경계","실제 완성 홀과 도금 그룹"],
        "reader":{"reader":"bounded Gerber/XNC/Job parsers","files":files.len(),"holes":holes,"images":images},
        "kernel_independent":false,"manufacturing_verified":false,"physics_verified":false,"recipient_application_verified":false,
        "limits":{"coordinate_quantum_mm":model::QUANTUM_MM,"manufacturing_tolerance":null,"tool_diameter_inferred":false,
            "original_rf_semantics":"sidecar_only","partial_cam_package":false}}))
}

fn artifact<'a>(result: &'a Value, directory: &str, name: &str) -> Result<&'a Value>
{
    let expected = format!("{directory}/{name}");
    let mut refs = records(&result["artifacts"]).iter().filter(|entry| entry["uri"] == expected);
    let reference = refs.next().ok_or(Error::Integrity("CAM의 등록 원본 파일이 없습니다."))?;
    if refs.next().is_some()
    {
        return Err(Error::Integrity("CAM 등록 파일 참조가 중복되었습니다."));
    }
    Ok(reference)
}
