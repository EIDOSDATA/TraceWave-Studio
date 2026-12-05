//! @brief 데스크톱 출력 요청과 접수 영수증을 프로젝트 작업으로 함께 보존한다.

use super::*;
use crate::cadrun::cad_worker_digest;
use crate::jobs::{CadPurpose, JobRequest};
use crate::mesh::CAD_PROFILE;
use time::OffsetDateTime;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct DesktopOutput
{
    epoch: Uuid,
    key: String,
}

/// @brief 데스크톱이 명시적으로 확인한 출력과 별도 재검수다.
pub enum DesktopOutputRequest<'a>
{
    Drawing {review: &'a Value},
    Step {review: &'a Value},
    Pcb {review: &'a Value},
    Verify {job: Uuid, manifest: &'a str},
}

impl Project
{
    /// @brief 고정된 제조 원본의 공용 계약을 호출하고 데스크톱의 드릴 및 Job 자료를 연결한다.
    pub fn preview_output_pcb(&self, snapshot: &Value, format: &str, options: &Value, display_layer: Option<Uuid>) -> Result<Value>
    {
        let profile = match format
        {
            BOARD_FORMAT => BOARD_PROFILE,
            FOOTPRINT_FORMAT => FOOTPRINT_PROFILE,
            CAM_FORMAT => CAM_PROFILE,
            _ => return Err(Error::Unsupported("지원하는 PCB 제조 교환 형식을 선택하십시오.")),
        };
        let mut input = json!({"snapshot":snapshot_ref(snapshot),"profile":profile,"format":format,"options":options});
        if let Some(layer) = display_layer
        {
            input["view_layer_id"] = json!(layer);
        }
        if let Some(kind) = KiCadFormat::from_profile(&input["profile"])
        {
            self.kicad_preview(kind,&input)
        }
        else
        {
            let mut review = self.pcb_cam_preview(&input)?;
            if !review["pcb_preview"].is_null()
            {
                review["desktop_cam"] = self.desktop_cam_details(&input)?;
            }
            Ok(review)
        }
    }

    fn pcb_output_operation(&self, input: &Value) -> Result<Operation>
    {
        match KiCadFormat::from_profile(&input["profile"])
        {
            Some(format) if input["format"] == format.name() =>
            {
                self.check_kicad_build(format,input)?;
                let input = input.clone();
                match format
                {
                    KiCadFormat::Board => Ok(Operation::PcbBoardBuild {input}),
                    KiCadFormat::Footprint => Ok(Operation::PcbFootprintBuild {input}),
                }
            }
            None if input["profile"] == CAM_PROFILE && input["format"] == CAM_FORMAT =>
            {
                self.check_cam_build(input)?;
                Ok(Operation::PcbCamBuild {input:input.clone()})
            }
            _ => Err(Error::Unsupported("검토한 PCB 교환의 프로파일과 실제 형식이 다릅니다.")),
        }
    }

    /// @brief 기술 도면 공개 요청과 데스크톱 요청이 같은 발행 검사를 사용한다.
    pub(crate) fn drawing_operation(&self, input: &Value, build: bool) -> Result<Operation>
    {
        if build
        {
            self.admit_drawing_build(input)?;
            return Ok(Operation::DrawingBuild {input:input.clone()});
        }
        Ok(Operation::CadPreview {preview:self.drawing_preview(input)?})
    }

    /// @brief 공개 STEP 검토에서 사용한 봉인 원본으로 CAD 출력 작업을 구성한다.
    pub(crate) fn cad_output_operation(&self, id: Uuid, hash: &str, purpose: CadPurpose, worker: &Path) -> Result<Operation>
    {
        let worker_sha256 = cad_worker_digest(worker)?;
        let snapshot = self.cad_snapshot(id,hash,purpose)?;
        Ok(Operation::Cad {snapshot,worker_sha256,purpose})
    }

    /// @brief 기술 도면과 STEP이 각자의 실제 원본을 재수신하는 작업을 구성한다.
    pub(crate) fn output_verification_operation(&self, job: Uuid, manifest: &str, worker: Option<&Path>) -> Result<Operation>
    {
        if self.is_drawing_output(job)
        {
            self.check_drawing_reception(job,manifest)?;
            return Ok(Operation::DrawingVerify {original_job_id:job,manifest_sha256:manifest.to_owned()});
        }
        if self.kicad_output_format(job).is_some()
        {
            let manifest_sha256 = manifest.to_owned();
            return match self.check_kicad_reception(job,manifest)?
            {
                KiCadFormat::Board => Ok(Operation::PcbBoardVerify {original_job_id:job,manifest_sha256}),
                KiCadFormat::Footprint => Ok(Operation::PcbFootprintVerify {original_job_id:job,manifest_sha256}),
            };
        }
        if self.is_cam_output(job)
        {
            self.check_cam_reception(job,manifest)?;
            return Ok(Operation::PcbCamVerify {original_job_id:job,manifest_sha256:manifest.to_owned()});
        }
        let worker_sha256 = cad_worker_digest(worker.ok_or(Error::Unsupported("STEP 재검수에는 OCCT 작업자를 연결하십시오."))?)?;
        self.step_source(job,manifest)?;
        Ok(Operation::CadVerify {original_job_id:job,manifest_sha256:manifest.to_owned(),worker_sha256})
    }

    /// @brief 사용자가 검토한 원본이나 매니페스트로 작업을 한 번 접수한다.
    pub fn begin_desktop_output(&mut self, request: DesktopOutputRequest<'_>, worker: Option<&Path>) -> Result<Value>
    {
        if self.state.desktop_output.is_some()
        {
            return Err(Error::Conflict("이미 접수한 데스크톱 출력 작업을 먼저 확인하십시오."));
        }
        let (method,input,operation) = match request
        {
            DesktopOutputRequest::Drawing {review} =>
            {
                if review["profile"] != DRAWING_PROFILE || review["project_id"] != json!(self.id()) || review["can_build"] != true
                {
                    return Err(Error::Conflict("현재 프로젝트의 게시 가능한 기술 도면을 먼저 검토하십시오."));
                }
                let input = json!({"snapshot":snapshot_ref(&review["snapshot"]),"profile":DRAWING_PROFILE,
                    "format":review["format"],"options":review["options"],"review_hash":review["review_hash"]});
                let operation = self.drawing_operation(&input,true)?;
                ("export.build",input,operation)
            }
            DesktopOutputRequest::Step {review} =>
            {
                if review["profile"] != CAD_PROFILE || review["snapshot"]["project_id"] != json!(self.id())
                {
                    return Err(Error::Conflict("현재 프로젝트의 STEP 형상을 먼저 검토하십시오."));
                }
                let worker = worker.ok_or(Error::Unsupported("STEP 게시에는 OCCT 작업자를 연결하십시오."))?;
                let reference = snapshot_ref(&review["snapshot"]);
                let id = serde_json::from_value(reference["snapshot_id"].clone())?;
                let hash = reference["content_hash"].as_str().ok_or(Error::Integrity("STEP 원본의 내용 해시가 필요합니다."))?;
                let input = json!({"snapshot":reference,"profile":CAD_PROFILE,"format":"step"});
                let operation = self.cad_output_operation(id,hash,CadPurpose::Step,worker)?;
                ("export.build",input,operation)
            }
            DesktopOutputRequest::Pcb {review} =>
            {
                if review["project_id"] != json!(self.id()) || review["can_build"] != true
                {
                    return Err(Error::Conflict("현재 프로젝트에서 게시할 PCB 제조 원본을 먼저 검토하십시오."));
                }
                let input = json!({"snapshot":snapshot_ref(&review["snapshot"]),"profile":review["profile"],
                    "format":review["format"],"options":review["options"],"review_hash":review["review_hash"]});
                let operation = self.pcb_output_operation(&input)?;
                ("export.build",input,operation)
            }
            DesktopOutputRequest::Verify {job,manifest} =>
            {
                if !crate::archive::valid_digest(manifest)
                {
                    return Err(Error::Integrity("선택한 출력의 정규 매니페스트 해시가 필요합니다."));
                }
                let input = json!({"job_id":job,"manifest_sha256":manifest});
                let operation = self.output_verification_operation(job,manifest,worker)?;
                ("export.verify",input,operation)
            }
        };
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let digest = canonical_hash(&json!({"method":method,"context":{"project_id":self.id()},"input":input}))?;
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-output-{}",Uuid::new_v4());
        let desktop = DesktopOutput {epoch,key:key.clone()};
        self.admit_job_with_output(JobRequest {epoch,key,digest,expected:None,operation},now,Some(desktop))?;
        self.desktop_output()?.ok_or(Error::Integrity("데스크톱 출력의 접수 기록을 찾을 수 없습니다."))
    }

    /// @brief 재시작 후 원래 접수 영수증과 작업의 현재 상태를 복원한다.
    pub fn desktop_output(&self) -> Result<Option<Value>>
    {
        let Some((receipt,job)) = self.desktop_job()? else
        {
            return Ok(None);
        };
        let (method,format) = match job.operation
        {
            Operation::DrawingBuild {ref input} =>
            {
                let format = drawing::DrawingFormat::parse(&input["format"]).ok_or(Error::Integrity("보존한 도면 형식이 없습니다."))?;
                ("export.build",format.name())
            }
            Operation::Cad {..} => ("export.build","step"),
            Operation::DrawingVerify {original_job_id,..} =>
            {
                let format = self.drawing_output_format(original_job_id).ok_or(Error::Integrity("재검수의 원래 도면 형식이 없습니다."))?;
                ("export.verify",format.name())
            }
            Operation::CadVerify {..} => ("export.verify","step"),
            Operation::PcbBoardBuild {..} => ("export.build",BOARD_FORMAT),
            Operation::PcbFootprintBuild {..} => ("export.build",FOOTPRINT_FORMAT),
            Operation::PcbCamBuild {..} => ("export.build",CAM_FORMAT),
            Operation::PcbBoardVerify {..} => ("export.verify",BOARD_FORMAT),
            Operation::PcbFootprintVerify {..} => ("export.verify",FOOTPRINT_FORMAT),
            Operation::PcbCamVerify {..} => ("export.verify",CAM_FORMAT),
            _ => return Err(Error::Integrity("데스크톱 출력의 접수 작업 종류가 다릅니다.")),
        };
        let error = job.events.last().and_then(|event| event.get("error"));
        Ok(Some(json!({"job_id":job.id,"state":job.state(),"active":active(job),"operation_method":method,"format":format,
            "receipt":job.ack(),"request_key_epoch":receipt.epoch,"request_key":receipt.key,"error":error})))
    }

    /// @brief 활성 출력의 수명을 다른 프로젝트 화면에 넘기기 전에 확인한다.
    pub fn has_active_desktop_output(&self) -> Result<bool>
    {
        Ok(self.desktop_job()?.is_some_and(|(_,job)| active(job)))
    }

    /// @brief 일치하는 작업만 진행하고, 재시작한 CAD의 중단 여부도 공용 기록자에서 처리한다.
    pub fn tick_desktop_output(&mut self, id: Uuid, worker: Option<&Path>) -> Result<Option<Value>>
    {
        let Some((_,job)) = self.desktop_job()?.filter(|(_,job)| job.id == id && active(job)) else
        {
            return self.desktop_output();
        };
        let now = OffsetDateTime::now_utc().unix_timestamp();
        if job.operation.uses_cad_worker()
        {
            if job.state() == "queued" && worker.is_none()
            {
                return self.desktop_output();
            }
            self.tick_cad(worker,now)?;
        }
        else
        {
            self.run_pending_matching(now,|job| job.id == id)?;
        }
        self.desktop_output()
    }

    /// @brief 원래 발행 파일을 유지한 채 진행 중인 작업에 취소를 접수한다.
    pub fn cancel_desktop_output(&mut self, id: Uuid) -> Result<Option<Value>>
    {
        let (_,job) = self.desktop_job()?.filter(|(_,job)| job.id == id)
            .ok_or(Error::Conflict("취소할 데스크톱 출력 접수가 다릅니다."))?;
        if active(job) && job.state() != "cancel_requested"
        {
            let now = OffsetDateTime::now_utc().unix_timestamp();
            let epoch = self.issue_epoch(now)?.id;
            let key = Uuid::new_v4().to_string();
            let reason = "출력 작업 공간에서 취소";
            let digest = canonical_hash(&json!({"method":"job.cancel","context":{"project_id":self.id()},
                "input":{"job_id":id,"reason":reason}}))?;
            self.cancel_job(epoch,&key,digest,id,reason,now)?;
        }
        self.desktop_output()
    }

    /// @brief 종료한 작업의 화면 접수만 닫고 원래 영수증·이벤트·산출물을 보존한다.
    pub fn acknowledge_desktop_output(&mut self, id: Uuid) -> Result<()>
    {
        if !self.desktop_job()?.is_some_and(|(_,job)| job.id == id && !active(job))
        {
            return Err(Error::Conflict("종료한 출력 작업의 접수만 닫을 수 있습니다."));
        }
        let mut state = self.state.clone();
        state.desktop_output = None;
        self.publish_state(state)
    }

    fn desktop_job(&self) -> Result<Option<(&DesktopOutput,&Job)>>
    {
        let Some(receipt) = &self.state.desktop_output else
        {
            return Ok(None);
        };
        let key = external_key(receipt.epoch,&receipt.key)?;
        let job = self.state.jobs.get(&key).ok_or(Error::Integrity("보존한 데스크톱 접수의 원래 작업이 없습니다."))?;
        Ok(Some((receipt,job)))
    }
}

fn active(job: &Job) -> bool
{
    matches!(job.state(),"queued" | "preparing" | "running" | "postprocessing" | "cancel_requested")
}

fn snapshot_ref(snapshot: &Value) -> Value
{
    json!({"snapshot_id":snapshot["snapshot_id"],"content_hash":snapshot["content_hash"]})
}
