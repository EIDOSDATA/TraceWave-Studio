//! @brief PCB 원문의 공개 전송과 권위 조회를 프로젝트 기록자에 연결한다.

use super::*;
use crate::project::{PCB_IMPORT_WORKSPACE_LIMIT, PcbTransfer};

const BEGIN: &str = "pcb.import.begin";
const CHUNK: &str = "pcb.import.chunk";
const ABANDON: &str = "pcb.import.abandon";
const CONTEXT: &str = "pcb.import.context";
const GET: &str = "pcb.import.get";
const RECEIPT: &str = "pcb.import.receipt";
pub(super) const MUTATIONS: &[&str] = &[BEGIN,CHUNK,ABANDON];
pub(super) const READS: &[&str] = &[CONTEXT,GET,RECEIPT];

impl Session
{
    pub(super) fn pcb_import_request(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let input = &params["input"];
        if !fields(context,&["project_id"])
        {
            return Err(Error::Schema("PCB 가져오기에는 소유 프로젝트 ID가 필요합니다."));
        }
        let project = identity(&context["project_id"])?;
        if project != self.project().id()
        {
            return Err(Error::Conflict("이 연결에서 연 프로젝트의 원문만 가져올 수 있습니다."));
        }
        if MUTATIONS.contains(&method)
        {
            let (key,epoch) = mutation_identity(params)?;
            let transfer = match method
            {
                BEGIN if fields(input,&["format","files"]) =>
                {
                    let mut workspace_full = false;
                    if let Authority::Workspace {workspace,..} = &self.authority
                    {
                        let count: usize = workspace.receiver.projects()?.iter()
                            .map(|(_,_,location)| location.pcb_import_count).sum();
                        workspace_full = count >= PCB_IMPORT_WORKSPACE_LIMIT;
                    }
                    PcbTransfer::Begin {input,workspace_full}
                }
                CHUNK if fields(input,&["upload_id","path","offset","content_base64"]) =>
                {
                    PcbTransfer::Chunk {upload:identity(&input["upload_id"])?,path:&input["path"],
                        offset:&input["offset"],content:&input["content_base64"]}
                }
                ABANDON if fields(input,&["upload_id"]) => PcbTransfer::Abandon(identity(&input["upload_id"])?),
                _ => return Err(Error::Schema("PCB 전송의 입력 필드가 다릅니다.")),
            };
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":input}))?;
            return self.project_mut().pcb_import_transfer(epoch,key,digest,transfer,now);
        }
        if !fields(params,&["contract_version","context","input"])
        {
            return Err(Error::Schema("PCB 원문 조회의 입력 필드가 다릅니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 PCB 가져오기 API입니다."));
        }
        match method
        {
            CONTEXT if empty(input) => self.project().pcb_import_context(),
            GET if fields(input,&["upload_id"]) => self.project().pcb_import_get(identity(&input["upload_id"])?),
            RECEIPT if fields(input,&["request_key","request_key_epoch"]) =>
            {
                let epoch = identity(&input["request_key_epoch"])?;
                let key = external_key(epoch,request_key(&input["request_key"])?)?;
                if let Authority::Workspace {workspace,..} = &self.authority
                {
                    if workspace.has_request(key) || workspace.receiver.projects()?.iter().any(|(_,_,other)| {
                        other.project_id != project && other.requests.contains(&key)
                    })
                    {
                        return Err(Error::Conflict("다른 프로젝트 또는 작업 영역의 가져오기 영수증입니다."));
                    }
                }
                self.project().pcb_import_receipt(key,now)
            }
            _ => Err(Error::Schema("PCB 원문 조회의 입력 필드가 다릅니다.")),
        }
    }
}
