//! @brief PCB 원문의 공개 전송과 권위 조회를 프로젝트 기록자에 연결한다.

use super::*;
use crate::project::{PCB_IMPORT_WORKSPACE_LIMIT, PcbTransfer};

const BEGIN: &str = "pcb.import.begin";
const CHUNK: &str = "pcb.import.chunk";
const ABANDON: &str = "pcb.import.abandon";
pub(super) const PARSE: &str = "pcb.import.parse";
const CONTEXT: &str = "pcb.import.context";
const GET: &str = "pcb.import.get";
const RECEIPT: &str = "pcb.import.receipt";
const PREVIEW: &str = "pcb.import.preview";
const APPLY: &str = "pcb.import.apply";
pub(super) const MUTATIONS: &[&str] = &[BEGIN,CHUNK,ABANDON,PARSE,APPLY];
pub(super) const READS: &[&str] = &[CONTEXT,GET,RECEIPT,PREVIEW];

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
            let digest = canonical_hash(&json!({"method":method,"context":context,"input":input}))?;
            if method == PARSE && fields(input,&["upload_id"])
            {
                let upload = identity(&input["upload_id"])?;
                return self.project_mut().admit_pcb_import_parse(epoch,key,digest,upload,now);
            }
            if method == APPLY
            {
                return self.project_mut().pcb_import_apply(epoch,key,digest,input,now);
            }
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
            PREVIEW => self.project().pcb_import_preview(input),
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

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 다른 프로젝트의 대기 중인 출력과 PCB 원문 읽기가 같은 작업 슬롯을 점유한다.
    #[test]
    fn workspace_import_and_export_share_the_durable_slot()
    {
        for (operation,method) in [
            (Operation::DrawingBuild {input:Value::Null},PARSE),
            (Operation::PcbImportParse {upload_id:Uuid::new_v4(),runtime:Value::Null},"export.build"),
        ]
        {
            let workspace = tempfile::tempdir().unwrap();
            let root = workspace.path().join("projects");
            std::fs::create_dir(&root).unwrap();
            let mut document: Value = serde_json::from_slice(include_bytes!("../../tests/fixtures/initial.json")).unwrap();
            let source = root.join("슬롯을 사용하는 원본");
            {
                let mut owner = Project::create(&source,&document).unwrap();
                let epoch = owner.issue_epoch(100).unwrap();
                owner.admit_job(JobRequest {epoch:epoch.id,key:"보존한 준비 작업".to_owned(),
                    digest:"기존 접수".to_owned(),expected:None,operation},101).unwrap();
            }
            let other = Uuid::new_v4();
            document["project_id"] = json!(other);
            Project::create(&root.join("다른 프로젝트"),&document).unwrap();
            let mut session = Session::new_workspace(workspace.path(),Transport::JsonRpc).unwrap();
            let capability = session.rpc(json!(1),"capabilities.get",&json!({
                "contract_version":VERSION,"context":{},"input":{},
            }),102);
            let result = session.rpc(json!(2),method,&json!({
                "contract_version":VERSION,"context":{"project_id":other},"input":{"upload_id":Uuid::new_v4()},
                "request_key":"새 접수","request_key_epoch":capability["result"]["idempotency_policy"]["request_key_epoch"],
            }),103);
            assert_eq!(result["error"]["data"]["domain_code"],"E_RESOURCE");
        }
    }
}
