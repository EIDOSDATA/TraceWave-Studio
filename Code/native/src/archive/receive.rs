//! @brief 작업 영역으로 전송한 보존 ZIP을 검토하고 원본 프로젝트를 원자 게시한다.

use super::*;
use crate::project::{MAX_RECEIPTS, RETENTION_SECONDS, ProjectLocation, RequestEpoch, check_cached_request,
    external_key, lock, project_location, write_atomic_state};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::io::{ErrorKind, Seek, SeekFrom};

pub(crate) const ARCHIVE_RECEIVE_PROFILE: &str = "rfad.archive-receive/0.1";
pub(crate) const ARCHIVE_RECEIVE_MAX: u64 = MAX_ZIP;
pub(crate) const ARCHIVE_RECEIVE_METHODS: &[&str] = &[
    "archive.receive.begin", "archive.receive.chunk", "archive.receive.review", "archive.receive.drop",
    "archive.receive.status", "archive.receive.reserve", "archive.receive.apply",
];
const RECEIVE_TTL: i64 = 600;
const STATE_NAME: &str = "receive.json";
const MAX_RESTORES: usize = 32;

#[derive(Clone, Deserialize, Serialize)]
struct Upload
{
    upload_id: Uuid,
    archive_sha256: String,
    bytes: u64,
    received: u64,
    expires_at: i64,
}

impl Upload
{
    fn progress(&self) -> Value
    {
        json!({"profile":ARCHIVE_RECEIVE_PROFILE,"upload_id":self.upload_id,"archive_sha256":self.archive_sha256,
            "bytes":self.bytes,"received":self.received,"chunk_bytes":ARCHIVE_CHUNK_BYTES})
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Receipt
{
    digest: String,
    expires_at: i64,
    response: Value,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct ReceiverState
{
    upload: Option<Upload>,
    epoch: Option<RequestEpoch>,
    restores: BTreeMap<String, Value>,
    receipts: BTreeMap<Uuid, Receipt>,
}

/// @brief 작업 영역의 한 수신과 대상 프로젝트 등록을 다루는 단일 기록자다.
pub(crate) struct Receiver
{
    workspace: PathBuf,
    storage: PathBuf,
    state: ReceiverState,
    _lock: fs::File,
}

/// @brief 검토한 수신을 예약하거나 활성화할 공개 변경 요청이다.
pub(crate) struct ReceiveRequest<'a>
{
    pub upload_id: Uuid,
    pub archive_sha256: &'a str,
    pub review_hash: &'a str,
    pub epoch: Uuid,
    pub key: &'a str,
    pub digest: String,
    pub apply: bool,
}

impl Receiver
{
    pub fn open(workspace: &Path) -> Result<Self>
    {
        match fs::create_dir(workspace)
        {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
        let workspace = workspace.canonicalize()?;
        let storage = owned_folder(&workspace, ".tracewave-receiver", true)?;
        let lock = lock(&storage)?;
        let state = match read_limited(&storage.join(STATE_NAME), 24 * MIB)
        {
            Ok(raw) => serde_json::from_slice(&raw)?,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => ReceiverState::default(),
            Err(error) => return Err(error),
        };
        let receiver = Self {workspace, storage, state, _lock:lock};
        if let Some(upload) = &receiver.state.upload
        {
            if !valid_digest(&upload.archive_sha256) || !(1..=MAX_ZIP).contains(&upload.bytes)
                || upload.received > upload.bytes
                || (upload.received != upload.bytes && upload.received % ARCHIVE_CHUNK_BYTES != 0)
            {
                return Err(Error::Integrity("수신 상태에서 보존 ZIP의 크기 또는 해시를 확인할 수 없습니다."));
            }
        }
        Ok(receiver)
    }

    pub fn issue_epoch(&mut self, now: i64) -> Result<RequestEpoch>
    {
        if let Some(epoch) = self.state.epoch.filter(|epoch| epoch.expires_at > now)
        {
            return Ok(epoch);
        }
        let mut state = self.state.clone();
        let epoch = RequestEpoch { id:Uuid::new_v4(), expires_at:now + RETENTION_SECONDS };
        state.epoch = Some(epoch);
        self.persist(state)?;
        Ok(epoch)
    }

    pub fn epoch(&self, now: i64) -> Option<RequestEpoch>
    {
        self.state.epoch.filter(|epoch| epoch.expires_at > now)
    }

    pub fn has_request(&self, key: Uuid) -> bool
    {
        self.state.receipts.contains_key(&key)
    }

    pub fn storage(&self) -> &Path
    {
        &self.storage
    }

    /// @brief 읽기만 하는 접수 확인에서 기존 작업 영역 저장 위치를 찾는다.
    pub(crate) fn existing_storage(workspace: &Path) -> Result<PathBuf>
    {
        owned_folder(workspace,".tracewave-receiver",false)
    }

    pub fn project_folder(&self) -> Result<PathBuf>
    {
        owned_folder(&self.workspace, "projects", true)
    }

    pub fn has_reserved_path(&self, label: &str) -> bool
    {
        let normalized: String = label.nfc().case_fold().collect();
        self.state.restores.values().any(|row| row["path"].as_str()
            .is_some_and(|path| path.nfc().case_fold().collect::<String>() == normalized))
    }

    /// @brief 예약 중인 경로와 임의 외부 경로를 제외한 작업 영역의 프로젝트를 확인한다.
    pub fn projects(&self) -> Result<Vec<(String, PathBuf, ProjectLocation)>>
    {
        let folder = match owned_folder(&self.workspace, "projects", false)
        {
            Ok(folder) => folder,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut projects = Vec::new();
        let mut owners = BTreeSet::new();
        for entry in fs::read_dir(folder)?
        {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else
            {
                continue;
            };
            let label = format!("projects/{name}");
            if !entry.file_type()?.is_dir() || validate_path(&label).is_err() || label.chars().count() > 256
                || self.state.restores.values().any(|row| row["path"] == label && row["status"] == "reserved")
            {
                continue;
            }
            let path = entry.path();
            if path.canonicalize()? != path
            {
                continue;
            }
            if let Some(location) = project_location(&path)?
            {
                if !owners.insert(location.project_id)
                {
                    return Err(Error::Conflict("작업 영역에 같은 프로젝트 ID가 여러 경로에 있습니다."));
                }
                projects.push((label, path, location));
            }
        }
        Ok(projects)
    }

    pub fn begin(&mut self, bytes: u64, digest: &str, now: i64) -> Result<Value>
    {
        let mut state = self.state.clone();
        let expired = state.upload.as_ref().filter(|upload| upload.expires_at <= now).map(|upload| upload.upload_id);
        if expired.is_some()
        {
            state.upload = None;
        }
        let upload = state.upload.get_or_insert_with(|| Upload {
            upload_id:Uuid::new_v4(), bytes, archive_sha256:digest.to_owned(), received:0, expires_at:now + RECEIVE_TTL,
        });
        if upload.bytes != bytes || upload.archive_sha256 != digest
        {
            return Err(Error::Conflict("다른 ZIP 전송이 열려 있습니다."));
        }
        upload.expires_at = now + RECEIVE_TTL;
        let result = upload.progress();
        self.persist(state)?;
        if let Some(id) = expired
        {
            self.remove_payload(id)?;
        }
        Ok(result)
    }

    pub fn chunk(&mut self, id: Uuid, offset: u64, encoded: &str, now: i64) -> Result<Value>
    {
        let raw = STANDARD.decode(encoded).map_err(|_| Error::Schema("정규 base64 복원 청크가 필요합니다."))?;
        if STANDARD.encode(&raw) != encoded
        {
            return Err(Error::Schema("정규 base64 복원 청크가 필요합니다."));
        }
        let mut upload = self.current(id, now)?;
        if offset >= upload.bytes || offset > upload.received || raw.len() as u64 != (upload.bytes - offset).min(ARCHIVE_CHUNK_BYTES)
        {
            return Err(Error::Conflict("복원 청크의 위치 또는 길이가 선언 값과 다릅니다."));
        }
        let path = self.payload_path(id);
        require_regular_or_absent(&path)?;
        let mut file = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        let previous = file.metadata()?.len();
        if previous < upload.received || previous > (upload.received + ARCHIVE_CHUNK_BYTES).min(upload.bytes)
        {
            return Err(Error::Integrity("봉인한 청크와 수신 상태의 크기가 다릅니다."));
        }
        file.seek(SeekFrom::Start(offset))?;
        let available = (previous - offset).min(raw.len() as u64) as usize;
        let mut existing = vec![0; available];
        file.read_exact(&mut existing)?;
        if existing != raw[..available]
        {
            return Err(Error::Integrity("기록한 청크의 원래 바이트와 다릅니다."));
        }
        if offset == upload.received
        {
            file.write_all(&raw[available..])?;
            file.sync_all()?;
            upload.received += raw.len() as u64;
        }
        let result = upload.progress();
        let mut state = self.state.clone();
        state.upload = Some(upload);
        self.persist(state)?;
        Ok(result)
    }

    pub fn review(&mut self, upload_id: Uuid, now: i64) -> Result<Value>
    {
        let upload = self.current(upload_id, now)?;
        let package = self.verified(&upload, None)?;
        let mut details = self.details(&package)?;
        self.check_destination(&package)?;
        details["upload_id"] = json!(upload_id);
        let mut state = self.state.clone();
        state.upload = Some(upload);
        self.persist(state)?;
        Ok(details)
    }

    pub fn drop_upload(&mut self, upload_id: Uuid, now: i64) -> Result<Value>
    {
        self.current(upload_id, now)?;
        let mut state = self.state.clone();
        state.upload = None;
        self.persist(state)?;
        self.remove_payload(upload_id)?;
        Ok(json!({"profile":ARCHIVE_RECEIVE_PROFILE,"dropped":true,"upload_id":upload_id}))
    }

    pub fn status(&self, digest: &str) -> Value
    {
        let result = self.state.restores.get(digest);
        let status = result.and_then(|row| row["status"].as_str()).unwrap_or("not_registered");
        json!({"profile":ARCHIVE_RECEIVE_PROFILE,"archive_sha256":digest,"authoritative":true,"status":status,"result":result})
    }

    pub fn restore(&mut self, request: ReceiveRequest<'_>, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch, request.key)?;
        if let Some(record) = self.state.receipts.get(&key)
        {
            check_cached_request(record.expires_at, &record.digest, &request.digest, now)?;
            return Ok(record.response.clone());
        }
        if !self.state.epoch.is_some_and(|epoch| epoch.id == request.epoch && epoch.expires_at > now)
        {
            return Err(Error::IdempotencyExpired("복원 요청의 발급 epoch가 만료됐습니다."));
        }
        if self.state.receipts.len() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("복원 영수증 보존 상한에 도달했습니다."));
        }
        let upload = self.current(request.upload_id, now)?;
        let mut package = self.verified(&upload, Some(request.archive_sha256))?;
        let mut result = self.details(&package)?;
        if result["review_hash"] != request.review_hash
        {
            return Err(Error::Conflict("검토할 때와 같은 ZIP 및 목적지 작업 영역이 필요합니다."));
        }
        let prior = self.check_destination(&package)?;
        if request.apply && prior.is_none()
        {
            return Err(Error::Conflict("같은 검토 해시로 복원을 먼저 예약해야 합니다."));
        }
        let mut state = self.state.clone();
        if prior.is_some_and(|row| row["status"] == "restored")
        {
            result = prior.expect("복원 영수증을 확인했습니다.").clone();
        }
        else if request.apply
        {
            let folder = owned_folder(&self.workspace, "projects", true)?;
            let leaf = package.manifest.project_path.strip_prefix("projects/").expect("원래 프로젝트 경로를 검증했습니다.");
            let candidate = folder.join(leaf);
            match fs::symlink_metadata(&candidate)
            {
                Ok(_) => self.check_recovered(&candidate, &package)?,
                Err(error) if error.kind() == ErrorKind::NotFound =>
                {
                    let target = destination_path(&candidate)?;
                    set_restore_target(&mut package.summary, &target)?;
                    publish_verified_project(package, &target)?;
                }
                Err(error) => return Err(error.into()),
            }
            result["status"] = json!("restored");
        }
        else
        {
            result["status"] = json!("reserved");
            result["omitted_preview"] = json!([]);
        }
        state.upload = Some(upload);
        state.restores.insert(request.archive_sha256.to_owned(), result.clone());
        state.receipts.insert(key, Receipt {digest:request.digest, expires_at:now + RETENTION_SECONDS, response:result.clone()});
        self.persist(state)?;
        Ok(result)
    }

    fn check_recovered(&self, path: &Path, package: &Verified) -> Result<()>
    {
        if !fs::symlink_metadata(path)?.file_type().is_dir()
        {
            return Err(Error::Conflict("복원 경로를 이미 다른 파일이 사용 중입니다."));
        }
        let raw = match read_limited(&path.join("archive/review.json"), 256 * 1024)
        {
            Ok(raw) => raw,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound =>
                return Err(Error::Conflict("이미 있는 프로젝트에 같은 ZIP의 복원 기록이 없습니다.")),
            Err(error) => return Err(error),
        };
        let verified = canonical_object(&raw)?;
        if ["archive_sha256", "project_id", "revision_id", "saved_revision"].into_iter()
            .any(|key| verified[key] != package.summary[key])
        {
            return Err(Error::Conflict("이미 있는 프로젝트는 같은 ZIP 복원으로 게시한 원본이 아닙니다."));
        }
        let project = Project::open(path)?;
        for (id, reference) in &package.index.project.revisions
        {
            let revision = project.revision(*id)?;
            if revision.sha256 != reference.sha256 || revision.bytes != reference.bytes
            {
                return Err(Error::Integrity("이미 게시한 개정의 SHA-256이 검토 원본과 다릅니다."));
            }
            project.read_revision(*id)?;
        }
        for reference in &package.manifest.files
        {
            if let Some(uri) = reference.uri.strip_prefix("workspace/")
            {
                project.read_artifact_reference(&json!({"uri":uri,"bytes":reference.bytes,"sha256":reference.sha256}), MAX_ZIP)?;
            }
        }
        Ok(())
    }

    fn check_destination(&self, package: &Verified) -> Result<Option<&Value>>
    {
        let digest = package.summary["archive_sha256"].as_str().ok_or(Error::Integrity("복원 ZIP 해시가 없습니다."))?;
        if let Some(row) = self.state.restores.get(digest)
        {
            return Ok(Some(row));
        }
        let normalized: String = package.manifest.project_path.nfc().case_fold().collect();
        if self.state.restores.values().any(|row| row["project_id"] == json!(package.manifest.project_id)
            || row["path"].as_str().is_some_and(|value| value.nfc().case_fold().collect::<String>() == normalized))
        {
            return Err(Error::Conflict("같은 프로젝트 ID 또는 경로에 다른 복원 기록이 있습니다."));
        }
        if self.state.restores.len() >= MAX_RESTORES
        {
            return Err(Error::Resource("복원 기록의 보존 상한에 도달했습니다."));
        }
        let folder = match owned_folder(&self.workspace, "projects", false)
        {
            Ok(folder) => folder,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        for entry in fs::read_dir(folder)?
        {
            let entry = entry?;
            let name = entry.file_name();
            let relative = format!("projects/{}", name.to_string_lossy());
            if relative.nfc().case_fold().collect::<String>() == normalized
            {
                return Err(Error::Conflict("복원할 프로젝트의 경로가 이미 존재합니다."));
            }
            if entry.file_type()?.is_dir() && entry.path().canonicalize()? == entry.path()
                && project_location(&entry.path())?.is_some_and(|location| location.project_id == package.manifest.project_id)
            {
                return Err(Error::Conflict("같은 프로젝트 ID가 작업 영역에 이미 존재합니다."));
            }
        }
        Ok(None)
    }

    fn details(&self, package: &Verified) -> Result<Value>
    {
        let path = workspace_name(&self.workspace)?;
        let manifest = &package.manifest;
        let digest = &package.summary["archive_sha256"];
        let review = canonical_hash(&json!([digest,path,manifest.project_path]))?;
        Ok(json!({"profile":PROFILE,"target_workspace":path,"project_id":manifest.project_id,"path":manifest.project_path,
            "revision_id":manifest.revision_id,"saved_revision":package.saved,"content_hash":manifest.content_hash,
            "archive_sha256":digest,"review_hash":review,"files":package.summary["file_count"],"commands":package.index.commands.len(),
            "snapshots":package.index.snapshots.len(),"missing_count":package.index.omitted.len(),
            "unavailable_parent_count":package.index.unavailable_parents.len(),"scope":package.index.scope,
            "omitted_preview":package.index.omitted.iter().take(16).collect::<Vec<_>>(),
        }))
    }

    fn verified(&self, upload: &Upload, supplied: Option<&str>) -> Result<Verified>
    {
        if upload.received != upload.bytes
        {
            return Err(Error::Conflict("선언한 ZIP의 전체 청크를 먼저 보내십시오."));
        }
        let path = self.payload_path(upload.upload_id);
        require_regular_or_absent(&path)?;
        let raw = read_limited(&path, upload.bytes)?;
        if raw.len() as u64 != upload.bytes || supplied.is_some_and(|digest| digest != upload.archive_sha256)
            || sha256(&raw) != upload.archive_sha256
        {
            return Err(Error::Integrity("받은 ZIP의 실제 크기 또는 SHA-256이 다릅니다."));
        }
        verified_archive_bytes(raw)
    }

    fn current(&self, upload_id: Uuid, now: i64) -> Result<Upload>
    {
        let mut upload = self.state.upload.as_ref()
            .filter(|upload| upload.upload_id == upload_id && upload.expires_at > now).cloned()
            .ok_or(Error::Conflict("선택한 ZIP의 전송 기록이 없거나 만료됐습니다."))?;
        upload.expires_at = now + RECEIVE_TTL;
        Ok(upload)
    }

    fn persist(&mut self, state: ReceiverState) -> Result<()>
    {
        write_atomic_state(&self.storage, STATE_NAME, &state)?;
        self.state = state;
        Ok(())
    }

    fn payload_path(&self, id: Uuid) -> PathBuf
    {
        self.storage.join(format!("upload-{id}.bin"))
    }

    fn remove_payload(&self, id: Uuid) -> Result<()>
    {
        match fs::remove_file(self.payload_path(id))
        {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

fn owned_folder(root: &Path, name: &str, create: bool) -> Result<PathBuf>
{
    let path = root.join(name);
    if create
    {
        match fs::create_dir(&path)
        {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
    }
    if !fs::symlink_metadata(&path)?.file_type().is_dir() || path.canonicalize()? != path
    {
        return Err(Error::Conflict("수신 대상의 관리 폴더가 원래 작업 영역의 직접 하위 폴더여야 합니다."));
    }
    Ok(path)
}

fn require_regular_or_absent(path: &Path) -> Result<()>
{
    match fs::symlink_metadata(path)
    {
        Ok(metadata) if metadata.file_type().is_file() => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        _ => Err(Error::Conflict("전송 파일에 일반 파일만 사용할 수 있습니다.")),
    }
}

fn workspace_name(path: &Path) -> Result<String>
{
    let path = path.to_str().ok_or(Error::Schema("목적지 작업 영역은 UTF-8 경로가 필요합니다."))?;
    #[cfg(windows)]
    {
        if let Some(path) = path.strip_prefix(r"\\?\UNC\")
        {
            return Ok(format!(r"\\{path}"));
        }
        return Ok(path.strip_prefix(r"\\?\").unwrap_or(path).to_owned());
    }
    #[cfg(not(windows))]
    Ok(path.to_owned())
}
