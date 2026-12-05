//! @brief 두 공개 연결 방식에서 같은 정밀 편집 기록자에 접속한다.

use super::*;
use crate::project::precision::{APPLY,GET,PREVIEW};
use crate::project::{sketch,smart};

pub(super) const READS: &[&str] = &[GET,PREVIEW];

impl Session
{
    pub(super) fn precision_request(&mut self, method: &str, params: &Value, now: i64) -> crate::Result<Value>
    {
        let context = &params["context"];
        let input = &params["input"];
        if !fields(context,&["project_id"]) || identity(&context["project_id"])? != self.project().id()
        {
            return Err(Error::Conflict("연결된 프로젝트의 정밀 편집 원본을 사용하십시오."));
        }
        if matches!(method, APPLY | sketch::APPLY | smart::APPLY)
        {
            let (key,epoch) = mutation_identity(params)?;
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":input}))?;
            let project = self.project_mut();
            return match method
            {
                sketch::APPLY => project.public_sketch_apply(epoch,key,digest,input,now),
                smart::APPLY => project.public_smart_apply(epoch,key,digest,input,now),
                _ => project.public_precision_apply(epoch,key,digest,input,now),
            };
        }
        if !fields(params,&["contract_version","context","input"])
        {
            return Err(Error::Schema("정밀 편집 조회의 공개 요청 필드가 다릅니다."));
        }
        if params["contract_version"] != VERSION
        {
            return Err(Error::Version("지원하지 않는 정밀 편집 API입니다."));
        }
        if sketch::READS.contains(&method)
        {
            return self.project().public_sketch_read(method,input);
        }
        if smart::READS.contains(&method)
        {
            return self.project().public_smart_read(method,input);
        }
        self.project().public_precision_read(method,input)
    }
}
