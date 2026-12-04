//! @brief 데스크톱 접수의 원래 요청 키와 새 편집 사본 열기를 작업 영역에 보존한다.

use super::*;
use crate::archive::Receiver;
use crate::workspace::Workspace;
use std::io::ErrorKind;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingSelection
{
    source: Uuid,
    epoch: Uuid,
    key: String,
    input: Value,
}

impl Project
{
    /// @brief 등록한 작업 영역에 속하면 편집 사본 게시를 검토할 수 있다.
    pub fn sweep_selection_workspace_available(&self) -> bool
    {
        self.selection_workspace_root().is_ok()
    }

    /// @brief 같은 입력으로 재검토한 뒤 데스크톱 복구 요청을 먼저 기록하고 사본을 게시한다.
    pub fn publish_sweep_selection(&self, input: &Value, review: &str) -> Result<Value>
    {
        let mut workspace = self.selection_workspace()?;
        let storage = workspace.receiver.storage();
        if self.read_pending_selection(storage)?.is_some()
        {
            return Err(Error::Conflict("이 프로젝트에 보존한 후보 채택 접수를 먼저 확인하십시오."));
        }
        let current = self.preview_sweep_selection(input)?;
        if current["can_apply"] != true || current["review_hash"].as_str() != Some(review)
        {
            return Err(Error::Conflict("확인한 후보 또는 경로와 현재 검토가 다릅니다."));
        }
        let mut input = input.clone();
        input["review_hash"] = json!(review);
        input["command_id"] = json!(Uuid::new_v4());
        validate_selection(&input,true)?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = workspace.receiver.issue_epoch(now)?.id;
        let pending = PendingSelection {source:self.id(),epoch,key:format!("gpui-sweep-{}",Uuid::new_v4()),input};
        write_atomic_state(workspace.receiver.storage(),&self.selection_file_name(),&pending)?;
        self.publish_pending_selection(&workspace,&pending,now)
    }

    /// @brief 미확정 요청을 보존한 동일 키와 해시로 다시 제출한다.
    pub fn retry_sweep_selection(&self) -> Result<Value>
    {
        let workspace = self.selection_workspace()?;
        let pending = self.read_pending_selection(workspace.receiver.storage())?
            .ok_or(Error::Conflict("재조회할 후보 채택 요청이 없습니다."))?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let receipt = workspace.sweep_selection_receipt(self.id(),pending.epoch,&pending.key,now)?;
        match receipt["status"].as_str()
        {
            Some("found") => Ok(receipt["response"].clone()),
            Some("unresolved") => self.publish_pending_selection(&workspace,&pending,now),
            _ => Err(Error::IdempotencyExpired("보존한 채택 요청의 접수 기간이 지났습니다.")),
        }
    }

    /// @brief 최초 요청 또는 접수 응답을 화면 재연결에서 원래 값으로 복원한다.
    pub fn recover_sweep_selection(&self) -> Result<Option<Value>>
    {
        let Ok(root) = self.selection_workspace_root() else
        {
            return Ok(None);
        };
        let storage = match Receiver::existing_storage(root)
        {
            Ok(storage) => storage,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if self.read_pending_selection(&storage)?.is_none()
        {
            return Ok(None);
        }
        let workspace = self.selection_workspace()?;
        let Some(pending) = self.read_pending_selection(workspace.receiver.storage())? else
        {
            return Ok(None);
        };
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let receipt = workspace.sweep_selection_receipt(self.id(),pending.epoch,&pending.key,now)?;
        Ok(Some(json!({"input":pending.input,"receipt":receipt})))
    }

    /// @brief 접수가 확인된 사본의 등록 경로와 소유 프로젝트를 검증한다.
    pub fn sweep_selection_copy_location(&self) -> Result<(PathBuf,Uuid)>
    {
        let workspace = self.selection_workspace()?;
        let pending = self.read_pending_selection(workspace.receiver.storage())?
            .ok_or(Error::Conflict("열 수 있는 채택 사본 요청이 없습니다."))?;
        let receipt = workspace.sweep_selection_receipt(self.id(),pending.epoch,&pending.key,OffsetDateTime::now_utc().unix_timestamp())?;
        if receipt["status"] != "found"
        {
            return Err(Error::Conflict("사본을 열기 전에 채택 접수를 확인하십시오."));
        }
        let reply = &receipt["response"];
        let expected: Uuid = serde_json::from_value(reply["new_project_id"].clone())?;
        let (_,path,_) = workspace.receiver.projects()?.into_iter().find(|(label,_,location)| {
            reply["path"] == label.as_str() && location.project_id == expected
        }).ok_or(Error::Conflict("접수 영수증의 사본이 등록된 경로에 없습니다."))?;
        Ok((path,expected))
    }

    /// @brief 게시 영수증을 명시적으로 닫거나 사본을 성공적으로 연 뒤 데스크톱의 요청 기록을 회수한다.
    pub fn acknowledge_sweep_selection(&self) -> Result<()>
    {
        let workspace = self.selection_workspace()?;
        let storage = workspace.receiver.storage();
        let Some(pending) = self.read_pending_selection(storage)? else
        {
            return Ok(());
        };
        let receipt = workspace.sweep_selection_receipt(self.id(),pending.epoch,&pending.key,OffsetDateTime::now_utc().unix_timestamp())?;
        if receipt["status"] != "found"
        {
            return Err(Error::Conflict("접수가 확인된 이후 채택 복구 요청을 닫을 수 있습니다."));
        }
        fs::remove_file(storage.join(self.selection_file_name()))?;
        Ok(())
    }

    fn selection_workspace_root(&self) -> Result<&Path>
    {
        self.root.parent().filter(|root| root.file_name().and_then(|name| name.to_str()) == Some("projects"))
            .and_then(Path::parent).ok_or(Error::Unsupported("편집 사본을 게시하려면 작업 영역의 projects 폴더에서 원본을 열어야 합니다."))
    }

    fn selection_workspace(&self) -> Result<Workspace>
    {
        let workspace = Workspace::open(self.selection_workspace_root()?)?;
        if !workspace.receiver.projects()?.iter().any(|(_,path,owner)| path == &self.root && owner.project_id == self.id())
        {
            return Err(Error::Conflict("현재 열린 원본이 작업 영역의 등록 프로젝트와 다릅니다."));
        }
        Ok(workspace)
    }

    fn selection_file_name(&self) -> String
    {
        format!("sweep-selection-{}.json",self.id())
    }

    fn read_pending_selection(&self, storage: &Path) -> Result<Option<PendingSelection>>
    {
        let path = storage.join(self.selection_file_name());
        match fs::symlink_metadata(&path)
        {
            Ok(meta) if meta.file_type().is_file() => (),
            Ok(_) => return Err(Error::Integrity("후보 채택 요청의 복구 파일이 일반 파일이 아닙니다.")),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let pending: PendingSelection = serde_json::from_slice(&read_limited(&path,64*1024)?)?;
        if pending.source != self.id() || !pending.key.strip_prefix("gpui-sweep-").is_some_and(|part| Uuid::parse_str(part).is_ok())
        {
            return Err(Error::Integrity("복구에 보존한 후보 채택 요청 키 또는 소유자가 다릅니다."));
        }
        validate_selection(&pending.input,true)?;
        Ok(Some(pending))
    }

    fn publish_pending_selection(&self, workspace: &Workspace, pending: &PendingSelection, now: i64) -> Result<Value>
    {
        let digest = canonical_hash(&json!({"method":"sweep.selection.apply","context":{"project_id":self.id()},"input":pending.input}))?;
        workspace.apply_sweep_selection(self,&pending.input,pending.epoch,&pending.key,digest,now)
    }
}
