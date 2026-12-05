//! @brief 읽기 전용 인계의 공개 요청과 발행 영수증을 프로젝트 기록자에 전달한다.

use super::*;

pub(super) fn capabilities() -> Value
{
    json!({"profile":HANDOFF_PROFILE,"snapshot_required":true,"preview_required":true,"max_package_bytes":8*1024*1024,
        "max_files":512,"read_only_handoff":true,"project_restore_supported":false,"physical_validation":false})
}

impl Session
{
    pub(super) fn handoff_request(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let data = &params["input"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Schema("인계 요청에는 소유 프로젝트 ID가 필요합니다."));
        }
        if method == PACKAGE_BUILD
        {
            let (key,epoch) = mutation_identity(params)?;
            if !fields(data,&["snapshot","records","inclusion","rights_confirmed","review_hash"])
            {
                return Err(Error::Schema("인계 발행에는 검토한 스냅샷, 포함 범위와 해시가 필요합니다."));
            }
            let review = archive_digest(&data["review_hash"])?;
            let mut input = data.clone();
            input.as_object_mut().expect("검증한 인계 입력 객체").remove("review_hash");
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":data}))?;
            return self.project_mut().publish_handoff_package(epoch,key,digest,&input,review,now);
        }
        if !fields(params,&["contract_version","context","input"])
        {
            return Err(Error::Schema("인계 조회의 입력 필드가 다릅니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 인계 조회 API 버전입니다."));
        }
        match method
        {
            PACKAGE_PREVIEW => self.project().handoff_package_preview(data),
            PACKAGE_LIST if empty(data) => Ok(self.project().publication_list(HANDOFF_PROFILE)),
            PACKAGE_READ if fields(data,&["package_id","sha256","offset"]) =>
            {
                let id = identity(&data["package_id"])?;
                let sha256 = archive_digest(&data["sha256"])?;
                let offset = data["offset"].as_u64().filter(|value| value % ARCHIVE_CHUNK_BYTES == 0)
                    .ok_or(Error::Resource("인계 파일의 청크 시작 위치가 필요합니다."))?;
                self.project().publication_chunk(HANDOFF_PROFILE,id,sha256,offset)
            }
            PACKAGE_RECEIPT if fields(data,&["request_key","request_key_epoch"]) =>
            {
                let epoch = identity(&data["request_key_epoch"])?;
                let key = request_key(&data["request_key"])?;
                if let Authority::Workspace {workspace,..} = &self.authority
                {
                    let request = external_key(epoch,key)?;
                    if workspace.has_request(request) || workspace.receiver.projects()?.iter().any(|(_,_,project)| {
                        project.project_id != self.project().id() && project.requests.contains(&request)
                    })
                    {
                        return Err(Error::Conflict("다른 프로젝트 또는 작업 영역에서 접수한 인계 영수증입니다."));
                    }
                }
                self.project().publication_receipt(HANDOFF_PROFILE,epoch,key,now)
            }
            _ => Err(Error::Schema("인계 파일을 조회하려면 발행 ID와 해시 및 범위를 확인하십시오.")),
        }
    }
}
