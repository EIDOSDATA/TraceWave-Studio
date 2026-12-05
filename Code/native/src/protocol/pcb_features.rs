//! @brief JSON-RPC와 MCP가 같은 PCB 편집 원본과 영수증을 사용한다.

use super::*;
use crate::project::pcb_features::{APPLY,GET,PREVIEW,RECEIPT};

pub(super) const READS: &[&str] = &[GET,PREVIEW,RECEIPT];

impl Session
{
    pub(super) fn pcb_features_request(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let input = &params["input"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Conflict("연결된 프로젝트의 PCB 편집 원본을 사용하십시오."));
        }
        if method == APPLY
        {
            let (key,epoch) = mutation_identity(params)?;
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":input}))?;
            return self.project_mut().public_pcb_features_apply(epoch,key,digest,input,now);
        }
        if !fields(params,&["contract_version","context","input"])
        {
            return Err(Error::Schema("PCB 편집 조회의 공개 요청 필드가 다릅니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 PCB 편집 API입니다."));
        }
        match method
        {
            GET => self.project().public_pcb_features_get(input),
            PREVIEW => self.project().public_pcb_features_preview(input),
            RECEIPT if fields(input,&["request_key","request_key_epoch"]) =>
            {
                let epoch = identity(&input["request_key_epoch"])?;
                let key = external_key(epoch,request_key(&input["request_key"])?)?;
                if let Authority::Workspace {workspace,..} = &self.authority
                {
                    let project = self.project().id();
                    if workspace.has_request(key) || workspace.receiver.projects()?.iter().any(|(_,_,other)|
                        other.project_id != project && other.requests.contains(&key))
                    {
                        return Err(Error::Conflict("다른 프로젝트 또는 작업 영역의 영수증입니다.").at_field("request_key"));
                    }
                }
                self.project().public_pcb_features_receipt(key,now)
            }
            _ => Err(Error::Schema("PCB 편집 영수증의 요청 필드가 다릅니다.")),
        }
    }
}
