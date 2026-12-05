//! @brief 데스크톱으로 선택한 PCB 원문을 기존 봉인·읽기와 적용 경로에 연결한다.

use super::*;

/// @brief 사용자가 파일 선택기에서 지정한 이름과 제한 내 원문 바이트다.
pub struct SelectedPcbSources
{
    format: String,
    declarations: Vec<UploadFile>,
    content: Vec<Vec<u8>>,
}

impl SelectedPcbSources
{
    /// @brief 명시 형식과 선택한 보통 파일에서 원문을 읽어 해시를 확정한다.
    pub fn open(format: &str, paths: &[PathBuf]) -> Result<Self>
    {
        if !(1..=MAX_FILES).contains(&paths.len()) || (format != CAM_FORMAT && paths.len() != 1)
        {
            return Err(Error::Resource("선택 형식의 PCB 원문 파일 수를 확인하십시오."));
        }
        if !FORMATS.contains(&format) && !vendor::formats().any(|entry| entry == format)
        {
            return Err(Error::Unsupported("지원하는 PCB 가져오기 형식을 선택하십시오."));
        }
        let mut remaining = MAX_BYTES;
        let mut declared = Vec::new();
        let mut content = Vec::new();
        for path in paths
        {
            let name = json!(path.file_name().and_then(|name| name.to_str()));
            let name = source_filename(&name)?;
            if !fs::metadata(path)?.is_file()
            {
                return Err(Error::Schema("가져올 원문은 보통 파일이어야 합니다."));
            }
            let bytes = read_limited(path,remaining)?;
            remaining -= bytes.len() as u64;
            declared.push(json!({"path":name,"bytes":bytes.len(),"sha256":sha256(&bytes)}));
            content.push(bytes);
        }
        let (format,declarations) = declared_files(&json!({"format":format,"files":declared}))?;
        Ok(Self {format,declarations,content})
    }
}

impl Project
{
    /// @brief 접수한 원문 읽기 작업을 진행 중인 화면에서 다른 프로젝트로 넘기지 않는다.
    pub fn has_active_desktop_pcb_import(&self) -> bool
    {
        self.has_pcb_import_work()
    }

    /// @brief 선택한 바이트를 직접 봉인하고 현재 개정에 권위 읽기 작업을 접수한다.
    pub fn begin_desktop_pcb_import(&mut self, expected: Uuid, selection: SelectedPcbSources) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("원문을 선택하는 동안 프로젝트 개정이 바뀌었습니다."));
        }
        if self.state.pcb_imports.len() >= MAX_UPLOADS
        {
            return Err(Error::Resource("가져오기 원문 보존은 프로젝트당 16개입니다."));
        }
        let SelectedPcbSources {format,mut declarations,content} = selection;
        self.check_import_job_slot(&format)?;
        let runtime = reception::import_reader_identity(&format)?;
        let id = Uuid::new_v4();
        let base = format!("{}/pcb-imports/{id}/raw",self.api_path()?);
        let sources = declarations.iter_mut().zip(content).map(|(file,raw)| {
            file.received = file.bytes;
            (SourceFile {path:file.path.clone(),artifact:Artifact {uri:format!("{base}/{}",file.path),
                bytes:file.bytes,sha256:file.sha256.clone()}},raw)
        }).collect();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-pcb-parse-{id}");
        let lookup = external_key(epoch,&key)?;
        let digest = import_digest(self.id(),"pcb.import.parse",&json!({"upload_id":id}))?;
        let job = Job::accept(digest,Some(expected),Operation::PcbImportParse {upload_id:id,runtime},now);
        let mut state = self.state.clone();
        state.pcb_imports.insert(id,Upload {format,status:TransferState::Uploading,created_at:now,files:declarations,
            parse_job_id:None,applied_revision:None,source_files:Vec::new()});
        self.publish_import_job(state,id,lookup,job,sources)
    }

    /// @brief 현재 보기와 일치하는 원문 읽기만 실행하고 다시 열어도 같은 기록을 돌려준다.
    pub fn tick_desktop_pcb_import(&mut self, upload: Uuid) -> Result<Value>
    {
        let job = self.import_job_id(upload)?;
        self.run_pending_matching(OffsetDateTime::now_utc().unix_timestamp(),|pending| pending.id == job)?;
        self.pcb_import_get(upload)
    }

    /// @brief 원문은 유지하면서 아직 끝나지 않은 읽기 작업에 취소를 접수한다.
    pub fn cancel_desktop_pcb_import(&mut self, upload: Uuid) -> Result<Value>
    {
        let job = self.import_job_id(upload)?;
        if self.state.jobs.values().any(|entry| entry.id == job && matches!(entry.state(),"queued" | "running"))
        {
            let now = OffsetDateTime::now_utc().unix_timestamp();
            let epoch = self.issue_epoch(now)?.id;
            let key = format!("gpui-pcb-cancel-{job}");
            let reason = "PCB 원문 보기에서 읽기 취소";
            let digest = import_digest(self.id(),"job.cancel",&json!({"job_id":job,"reason":reason}))?;
            self.cancel_job(epoch,&key,digest,job,reason,now)?;
        }
        self.pcb_import_get(upload)
    }

    /// @brief 데스크톱이 기존 검토 해시와 명령 ID로 공개 적용과 같은 개정 및 영수증을 얻는다.
    pub fn apply_desktop_pcb_import(&mut self, input: &Value, hash: &str, command: Uuid) -> Result<Value>
    {
        let mut payload = input.clone();
        let fields = payload.as_object_mut().ok_or(Error::Schema("명시 PCB 원문 대응이 필요합니다."))?;
        fields.insert("review_hash".to_owned(),json!(hash));
        fields.insert("command_id".to_owned(),json!(command));
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-pcb-apply-{command}");
        let digest = import_digest(self.id(),"pcb.import.apply",&payload)?;
        self.pcb_import_apply(epoch,&key,digest,&payload,now)
    }

    fn import_job_id(&self, upload: Uuid) -> Result<Uuid>
    {
        self.state.pcb_imports.get(&upload).ok_or_else(unknown_upload)?.parse_job_id
            .ok_or(Error::Conflict("봉인하고 읽기 작업을 접수한 원문을 선택하십시오."))
    }
}

fn import_digest(project: Uuid, method: &str, input: &Value) -> Result<String>
{
    canonical_hash(&json!({"method":method,"context":{"project_id":project},"input":input}))
}
