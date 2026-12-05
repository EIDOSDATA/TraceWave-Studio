//! @brief 현재 프로젝트의 보존 스냅샷과 출력 작업, 새 검수 및 요청 영수증을 조회한다.

use super::*;
use crate::mesh::CAD_PROFILE;
use crate::jobs::{CadPurpose, JobRequest};
use time::OffsetDateTime;

const PAGE_SIZE: usize = 25;
const JSON_LIMIT: u64 = 768*1024;

impl Project
{
    /// @brief 출력 작업 공간이 마지막으로 저장한 현재 개정의 명시 스냅샷을 접수한다.
    pub fn seal_output_revision(&mut self, expected: Uuid, request: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected || self.head() != expected
        {
            return Err(Error::Conflict("출력 원본을 고정하려면 현재 개정을 먼저 저장하십시오."));
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let description = "출력 작업 공간의 저장 개정";
        let digest = canonical_hash(&json!({"method":"snapshot.create","context":{"project_id":self.id()},
            "input":{"expected_revision":expected,"description":description}}))?;
        let epoch = self.issue_epoch(now)?.id;
        let ack = self.admit_job(JobRequest {epoch,key:request.to_string(),digest,expected:Some(expected),
            operation:Operation::Snapshot {description:description.to_owned(),snapshot_id:Uuid::new_v4()}},now)?;
        let id: Uuid = serde_json::from_value(ack["job_id"].clone())?;
        self.run_pending_matching(now, |job| job.id == id)?;
        let status = self.job_status(id,0)?;
        if status["state"] != "completed"
        {
            return Err(Error::Conflict("저장 개정을 고정할 수 없습니다. 출력 스냅샷 목록에서 상태를 확인하십시오."));
        }
        let result = &status["events"].as_array().and_then(|rows| rows.last())
            .ok_or(Error::Integrity("출력 원본의 완료 응답이 없습니다."))?["operation_result"];
        let id: Uuid = serde_json::from_value(result["snapshot_id"].clone())?;
        self.registered_snapshot(id)?.ok_or(Error::Integrity("방금 고정한 출력 원본을 찾을 수 없습니다."))
    }

    /// @brief 봉인 원본과 옵션을 공용 도면 배치에 전달한다.
    pub fn preview_output_drawing(&self, snapshot: &Value, format: &str, options: &Value) -> Result<Value>
    {
        self.drawing_preview(&json!({"profile":DRAWING_PROFILE,"snapshot":{"snapshot_id":snapshot["snapshot_id"],
            "content_hash":snapshot["content_hash"]},"format":format,"options":options}))
    }

    /// @brief 봉인 원본의 STEP 투영과 포함 범위를 공용 형상 검토로 조회한다.
    pub fn preview_output_step(&self, snapshot: &Value, has_cad_worker: bool) -> Result<Value>
    {
        let id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        let digest = snapshot["content_hash"].as_str().ok_or(Error::Integrity("봉인 STEP 원본의 내용 해시가 필요합니다."))?;
        let snapshot = self.frozen_snapshot(id,digest)?;
        let document = self.frozen_source(&snapshot)?;
        let mut preview = crate::cadrun::step_preview(&document,&snapshot,has_cad_worker)?;
        preview["omissions"] = json!(step_omissions(&preview["omissions"],&step_names(&document)));
        Ok(preview)
    }

    /// @brief 저장한 Unix 시각을 출력 화면 계약의 UTC 표기로 변환한다.
    pub fn output_timestamp(seconds: i64) -> Option<String>
    {
        let time = OffsetDateTime::from_unix_timestamp(seconds).ok()?;
        Some(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",time.year(),u8::from(time.month()),time.day(),
            time.hour(),time.minute(),time.second()))
    }

    /// @brief 현재 또는 선택한 스냅샷의 층과 실제 출력 지원 범위를 반환한다.
    pub fn export_context(&self, input: &Value, has_cad_worker: bool) -> Result<Value>
    {
        let offset = page_offset(input,"snapshot_offset",1024)?;
        let document = self.read_revision(self.head())?;
        let (snapshot,source) = if let Some(selection) = input.get("snapshot")
        {
            let id: Uuid = serde_json::from_value(selection["snapshot_id"].clone())?;
            let digest = selection["content_hash"].as_str().filter(|hash| crate::archive::valid_digest(hash))
                .ok_or(Error::Integrity("출력 문맥의 정규 스냅샷 해시가 필요합니다."))?;
            let snapshot = self.frozen_snapshot(id,digest)?;
            let source = self.frozen_source(&snapshot)?;
            (snapshot,source)
        }
        else
        {
            (Value::Null,document.clone())
        };
        let layers = list(&source["stackup"])?.iter().map(|layer| {
            json!({"id":layer["id"],"name":layer["name"],"role":layer["role"]})
        }).collect::<Vec<_>>();
        let defaults = layers.iter().rev().find(|layer| layer["role"] == "conductor").map(|layer| {
            vec![json!({"kind":"layer","layer_id":layer["id"]})]
        }).unwrap_or_else(|| vec![json!({"kind":"outline"})]);
        let snapshot_ids = self.snapshots().filter_map(|row| row["snapshot_id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
            .chain(crate::archive::original_snapshots(&self.root)?.into_keys()).collect::<BTreeSet<_>>();
        let mut snapshots = snapshot_ids.into_iter().map(|id| self.registered_snapshot(id).and_then(|value| {
            value.ok_or(Error::Integrity("출력에 연결한 고정 스냅샷을 찾을 수 없습니다."))
        })).collect::<Result<Vec<_>>>()?;
        snapshots.sort_by(|a,b| (b["sealed_at"].as_i64(),b["snapshot_id"].as_str()).cmp(&(a["sealed_at"].as_i64(),a["snapshot_id"].as_str())));
        let description = if snapshot.is_null() {"현재 편집 개정"} else {snapshot["description"].as_str()
            .filter(|text| !text.trim().is_empty()).unwrap_or("보존된 출력 스냅샷")};
        let pcb = &source["pcb"];
        let artwork = pcb["artwork_layers"].as_array().into_iter().flatten().map(|row| {
            json!({"id":row["id"],"name":row["name"],"role":row["role"],"side":row["side"],"use_state":row["use_state"]})
        }).collect::<Vec<_>>();
        let footprints = pcb["footprints"].as_array().into_iter().flatten().map(|row| {
            json!({"id":row["id"],"name":row["name"]})
        }).collect::<Vec<_>>();
        let cam = layers.iter().filter(|row| row["role"] == "conductor").map(|row| &row["id"])
            .chain(artwork.iter().filter(|row| row["use_state"] == "used").map(|row| &row["id"])).collect::<Vec<_>>();
        let mut annotations = drawing::drawing_annotation_catalog(&source)?;
        annotations["saved"] = drawing::annotations::saved_recipe(&document).clone();
        bounded(json!({"project_id":self.id(),"revision_id":document["revision_id"],"project_name":document["metadata"]["name"],
            "revision_label":"현재 편집 개정","layers":layers,"source_snapshot":snapshot,"source_name":source["metadata"]["name"],
            "source_revision_id":source["revision_id"],"source_revision_label":description,
            "profiles":[{"id":DRAWING_PROFILE,"label":"연관 기술 도면","formats":["pdf","svg","dxf"],"build_formats":DRAWING_BUILD_FORMATS,
                    "preview_views":["outline","layer","stackup","detail"],"supported":true},
                {"id":CAD_PROFILE,"label":"STEP 기계 형상","formats":["step"],"supported":true},
                {"id":BOARD_PROFILE,"label":"KiCad 보드","formats":[BOARD_FORMAT],"build_formats":[BOARD_FORMAT],"supported":true},
                {"id":FOOTPRINT_PROFILE,"label":"KiCad 풋프린트","formats":[FOOTPRINT_FORMAT],"build_formats":[FOOTPRINT_FORMAT],"supported":true},
                {"id":CAM_PROFILE,"label":"Gerber / XNC / Job","formats":[CAM_FORMAT],"build_formats":[CAM_FORMAT],"supported":true}],
            "pcb":{"artwork_layers":artwork,"footprints":footprints,"default_cam_layer_ids":cam},
            "runtime_configured":true,"cad_runtime_configured":has_cad_worker,
            "snapshots":snapshots.iter().skip(offset).take(PAGE_SIZE).collect::<Vec<_>>(),"snapshot_offset":offset,
            "snapshot_total":snapshots.len(),"snapshot_next_offset":(offset+PAGE_SIZE<snapshots.len()).then_some(offset+PAGE_SIZE),
            "drawing_annotations":annotations,"default_options":{"mode":"drawing","sheet":"A4","orientation":"landscape","scale":1,
                "views":defaults,"dimensions":true,"notes":true},"limits":{"views":8,"file_bytes":16*1024*1024,
                "package_bytes":64*1024*1024,"response_bytes":JSON_LIMIT,"concurrency":1}}))
    }

    /// @brief 발행과 재검수만 열거하고 원래 형식에 따라 함께 조회한다.
    pub fn export_list(&self, input: &Value) -> Result<Value>
    {
        let offset = page_offset(input,"offset",512)?;
        let selected = input.get("format").filter(|value| !value.is_null()).map(|value| value.as_str().filter(|format| {
            matches!(*format,"step" | "svg" | "pdf" | "dxf" | "kicad_pcb" | "kicad_mod" | "gerber_job")
        }).ok_or(Error::Schema("출력 기록의 선택 형식이 유효하지 않습니다."))).transpose()?;
        let mut jobs = self.state.jobs.values().filter(|job| operation(job).is_some()).collect::<Vec<_>>();
        jobs.sort_by_key(|job| std::cmp::Reverse((job.accepted_at,job.id)));
        let matching = jobs.iter().filter(|job| operation(job).is_some_and(|(_,format,_,_)| Some(format)==selected))
            .map(|job| job.id).collect::<BTreeSet<_>>();
        let jobs = jobs.into_iter().filter(|job| {
            selected.is_none() || matching.contains(&job.id)
                || operation(job).and_then(|(_,_,_,original)| original).is_some_and(|id| matching.contains(&id))
        }).collect::<Vec<_>>();
        let count = jobs.len();
        let items = jobs.into_iter().skip(offset).take(PAGE_SIZE).map(|job| self.output_item(job)).collect::<Result<Vec<_>>>()?;
        bounded(json!({"project_id":self.id(),"items":items,"offset":offset,"total":count,
            "next_offset":(offset+PAGE_SIZE<count).then_some(offset+PAGE_SIZE)}))
    }

    /// @brief 작업 목록에서 출력의 원래 형식과 검수 대상의 형식을 확인한다.
    pub fn desktop_output_record_format(&self, id: Uuid) -> Result<&'static str>
    {
        let job = self.state.jobs.values().find(|job| job.id == id)
            .ok_or(Error::Conflict("선택한 출력 기록이 없습니다."))?;
        let (_,format,_,original) = operation(job).ok_or(Error::Conflict("선택한 작업의 출력 형식이 없습니다."))?;
        if let Some(original) = original
        {
            let (_,format,_,_) = self.state.jobs.values().find(|job| job.id == original).and_then(operation)
                .ok_or(Error::Integrity("재검수의 원래 출력 형식이 없습니다."))?;
            Ok(format)
        }
        else
        {
            Ok(format)
        }
    }

    /// @brief 소유한 출력과 검수의 봉인 매니페스트 및 보고서를 읽는다.
    pub fn export_get(&self, id: Uuid) -> Result<Value>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && operation(job).is_some())
            .ok_or(Error::Conflict("현재 프로젝트에 출력 또는 재검수 작업이 없습니다."))?;
        let mut item = self.output_item(job)?;
        let result = saved_result(job);
        let drawing = item["profile"] == DRAWING_PROFILE;
        let pcb = KiCadFormat::from_profile(&item["profile"]).is_some() || item["profile"] == CAM_PROFILE;
        let manifest = self.output_json(result,"manifest",drawing || pcb)?;
        let role = if item["operation_method"] == "export.verify" || drawing || pcb {"verification"} else {"validation"};
        let mut report = self.output_json(result,role,drawing || pcb)?;
        let mut omissions = Vec::new();
        if result.is_object()
        {
            let original = match operation(job).and_then(|(_,_,_,original)| original)
            {
                Some(id) =>
                {
                    let original = self.state.jobs.values().find(|job| job.id == id && job.state() == "completed")
                        .map(saved_result).ok_or(Error::Integrity("재검수에서 원래 발행을 찾을 수 없습니다."))?;
                    if original["snapshot"] != result["snapshot"]
                        || !original["artifacts"].as_array().into_iter().flatten().any(|reference| {
                            reference["role"] == "manifest" && reference["sha256"] == result["source_manifest_sha256"]
                        })
                    {
                        return Err(Error::Integrity("재검수의 원래 스냅샷과 매니페스트가 다릅니다."));
                    }
                    original
                }
                None => result,
            };
            let snapshot = &result["snapshot"];
            let document = self.frozen_source(snapshot)?;
            let sidecar = self.output_json(original,if drawing || pcb {"source"} else {"sidecar"},drawing || pcb)?;
            if sidecar["snapshot"] != *snapshot || sidecar["source_semantics"] != document
            {
                return Err(Error::Integrity("출력 조회의 원래 부속 파일과 스냅샷이 다릅니다."));
            }
            omissions = if drawing
            {
                drawing::drawing_omissions(&document)?
            }
            else if pcb
            {
                list(&sidecar["omissions"])?.to_vec()
            }
            else
            {
                step_display(&mut report,&sidecar,&document)?
            };
        }
        item["project_id"] = json!(self.id());
        item["result"] = result.clone();
        item["omissions"] = json!(omissions);
        item["manifest"] = manifest;
        item["report"] = report;
        item["verification"] = result["verification"].clone();
        item["error"] = job.events.iter().rev().find_map(|event| event.get("error")).cloned().unwrap_or(Value::Null);
        bounded(item)
    }

    fn output_json(&self, result: &Value, role: &str, drawing: bool) -> Result<Value>
    {
        let Some(reference) = result["artifacts"].as_array().into_iter().flatten().find(|artifact| artifact["role"] == role) else
        {
            return Ok(Value::Null);
        };
        if drawing
        {
            self.drawing_json(reference)
        }
        else
        {
            Ok(serde_json::from_slice(&self.read_artifact_reference(reference,1024*1024)?)?)
        }
    }

    /// @brief 발행과 검수의 원 요청을 같은 키로만 조회하며 미확정 상태를 구분한다.
    pub(crate) fn export_receipt(&self, epoch: Uuid, key: &str, workspace_epoch: Option<Uuid>, now: i64) -> Result<Value>
    {
        let request = external_key(epoch,key)?;
        let job = self.state.jobs.get(&request);
        if let Some(job) = job
        {
            if operation(job).is_none() && !matches!(&job.operation,Operation::Snapshot {..} | Operation::CadPreview {..})
            {
                return Err(Error::Conflict("같은 요청 키가 출력 이외의 작업에 사용되었습니다."));
            }
            if job.expires_at > now
            {
                return Ok(json!({"status":"found","authoritative":true,"response":job.ack()}));
            }
        }
        else if self.state.receipts.contains_key(&request) || self.state.cancellations.contains_key(&request)
            || self.state.archive_receipts.contains_key(&request) || self.state.study_receipts.contains_key(&request)
            || self.state.measurement_receipts.contains_key(&request) || self.state.selection_receipts.contains_key(&request)
            || self.state.pcb_import_receipts.contains_key(&request) || self.state.rf_validation_receipts.contains_key(&request)
        {
            return Err(Error::Conflict("같은 요청 키가 출력 이외의 작업에 사용되었습니다."));
        }
        let active = workspace_epoch == Some(epoch) || self.state.epoch.is_some_and(|value| value.id == epoch && value.expires_at > now);
        let status = if job.is_none() && active {"unresolved"} else {"expired"};
        Ok(json!({"status":status,"authoritative":true,"response":null,
            "reason":"영수증 미발견은 미접수의 증거가 아닙니다. 새 키로 자동 반복하지 마십시오."}))
    }

    fn output_item(&self, job: &Job) -> Result<Value>
    {
        let (method,format,profile,original) = operation(job).ok_or(Error::Integrity("출력 작업 유형이 유효하지 않습니다."))?;
        let result = saved_result(job);
        let snapshot = match &job.operation
        {
            Operation::Cad {snapshot,..} => snapshot.clone(),
            Operation::DrawingBuild {input} | Operation::PcbBoardBuild {input} | Operation::PcbFootprintBuild {input}
                | Operation::PcbCamBuild {input} if result.is_null() =>
            {
                let id: Uuid = serde_json::from_value(input["snapshot"]["snapshot_id"].clone())?;
                self.registered_snapshot(id)?.unwrap_or_default()
            }
            _ if result.is_object() => result["snapshot"].clone(),
            _ =>
            {
                original.and_then(|id| self.state.jobs.values().find(|job| job.id == id))
                    .map(|job| saved_result(job)["snapshot"].clone()).unwrap_or_default()
            }
        };
        let manifest = result["artifacts"].as_array().into_iter().flatten().find(|artifact| artifact["role"] == "manifest");
        let label = if method == "export.verify" {"재검수".to_owned()} else {format!("{} 출력",format.to_ascii_uppercase())};
        Ok(json!({"job_id":job.id,"operation_method":method,"state":job.state(),"label":label,"format":format,"profile":profile,
            "snapshot":snapshot,"manifest_sha256":manifest.map(|reference| &reference["sha256"]),"status":result["status"],
            "created_at":job.accepted_at,"can_verify":method != "export.verify" && manifest.is_some()}))
    }
}

pub(super) fn operation(job: &Job) -> Option<(&'static str,&'static str,&'static str,Option<Uuid>)>
{
    Some(match job.operation
    {
        Operation::Cad {purpose,..} =>
        {
            let method = if purpose == CadPurpose::Step {"export.build"} else {"geometry.build"};
            (method,"step",CAD_PROFILE,None)
        }
        Operation::DrawingBuild {ref input} =>
        {
            ("export.build",drawing::DrawingFormat::parse(&input["format"])?.name(),DRAWING_PROFILE,None)
        }
        Operation::CadVerify {original_job_id,..} => ("export.verify","verification",CAD_PROFILE,Some(original_job_id)),
        Operation::DrawingVerify {original_job_id,..} => ("export.verify","verification",DRAWING_PROFILE,Some(original_job_id)),
        Operation::PcbBoardBuild {..} => ("export.build",BOARD_FORMAT,BOARD_PROFILE,None),
        Operation::PcbBoardVerify {original_job_id,..} => ("export.verify","verification",BOARD_PROFILE,Some(original_job_id)),
        Operation::PcbFootprintBuild {..} => ("export.build",FOOTPRINT_FORMAT,FOOTPRINT_PROFILE,None),
        Operation::PcbFootprintVerify {original_job_id,..} => ("export.verify","verification",FOOTPRINT_PROFILE,Some(original_job_id)),
        Operation::PcbCamBuild {..} => ("export.build",CAM_FORMAT,CAM_PROFILE,None),
        Operation::PcbCamVerify {original_job_id,..} => ("export.verify","verification",CAM_PROFILE,Some(original_job_id)),
        _ => return None,
    })
}

fn saved_result(job: &Job) -> &Value
{
    if job.state() == "completed"
    {
        return job.events.iter().rev().find_map(|event| event.get("operation_result")).unwrap_or(&Value::Null);
    }
    &Value::Null
}

/// @brief 몸체와 제외 항목에 봉인 원본의 이름과 식별자를 붙인다.
fn step_display(report: &mut Value, sidecar: &Value, document: &Value) -> Result<Vec<Value>>
{
    let names = step_names(document);
    let mapped = list(&sidecar["body_map"])?.iter().filter_map(|row| Some((row["id"].as_str()?,row)))
        .collect::<BTreeMap<_,_>>();
    let validation = if report.get("verification").is_some() {&mut report["verification"]} else {report};
    let bodies = validation["bodies"].as_array_mut().filter(|rows| !rows.is_empty() && rows.len() <= 256 && rows.len() == mapped.len())
        .ok_or(Error::Integrity("STEP 검수 보고서의 원본 몸체 목록이 다릅니다."))?;
    let mut matched = BTreeSet::new();
    for (index,body) in bodies.iter_mut().enumerate()
    {
        let id = body["id"].as_str().ok_or(Error::Integrity("STEP 검수 몸체의 식별자가 없습니다."))?;
        if !matched.insert(id.to_owned())
        {
            return Err(Error::Integrity("STEP 검수 보고서에 같은 몸체가 중복되었습니다."));
        }
        let source = mapped.get(id).ok_or(Error::Integrity("STEP 검수 몸체와 원본의 연결이 없습니다."))?;
        let ids = list(&source["source_entity_ids"])?;
        let mut labels = Vec::new();
        for name in ids.iter().filter_map(|id| names.get(id.as_str()?).copied())
        {
            if !labels.contains(&name)
            {
                labels.push(name);
            }
        }
        body["label"] = json!(if labels.is_empty() {format!("출력 바디 {}",index+1)} else {labels.join(" / ")});
        body["source_entity_ids"] = json!(ids);
    }
    Ok(step_omissions(&sidecar["omissions"],&names))
}

fn step_names(document: &Value) -> BTreeMap<&str,&str>
{
    let setup = &document["extensions"]["rfad.physical_setup"];
    let groups = [&document["geometry"],&document["stackup"],&document["ports"],&setup["surfaces"],&setup["parts"],
        &document["pcb"]["holes"],&document["board"]["cutouts"]];
    groups.into_iter().flat_map(|rows| rows.as_array().into_iter().flatten())
        .chain(std::iter::once(&document["board"]))
        .filter_map(|row| Some((row["id"].as_str()?,row["name"].as_str()?))).collect()
}

fn step_omissions(value: &Value, names: &BTreeMap<&str,&str>) -> Vec<Value>
{
    value.as_array().into_iter().flatten().map(|row| {
        let name = row["id"].as_str().and_then(|id| names.get(id).copied());
        json!({"id":row["id"],"reason":row["reason"],"reason_label":row["reason"],"name":name,
            "name_state":if name.is_some() {"stored"} else {"unresolved"},
            "label":name.unwrap_or("원본 항목 (이름 확인 불가)")})
    }).collect()
}

fn list(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("출력 원본의 목록 형식이 다릅니다."))
}

fn page_offset(input: &Value, field: &str, maximum: u64) -> Result<usize>
{
    input.get(field).map_or(Ok(0), |value| {
        value.as_u64().filter(|number| *number <= maximum).map(|number| number as usize)
            .ok_or(Error::Schema("출력 목록의 시작 순번이 지원 범위를 벗어났습니다."))
    })
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() as u64 > JSON_LIMIT
    {
        return Err(Error::Resource("출력 조회 원문이 전송 크기 상한을 초과했습니다."));
    }
    Ok(value)
}
