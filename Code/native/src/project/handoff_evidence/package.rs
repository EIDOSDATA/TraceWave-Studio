//! @brief 봉인 설계와 선택한 원문으로 읽기 전용 인계의 파일 목록을 계산한다.

mod codec;
mod desktop;
mod report;

use super::*;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

pub use desktop::{DesktopPackageKind, PreparedPackageCopy};

pub(crate) const HANDOFF_PROFILE: &str = "rfad.project-handoff/0.1";
pub(crate) const PACKAGE_PREVIEW: &str = "package.preview";
pub(crate) const PACKAGE_BUILD: &str = "package.build";
pub(crate) const PACKAGE_LIST: &str = "package.list";
pub(crate) const PACKAGE_READ: &str = "package.read";
pub(crate) const PACKAGE_RECEIPT: &str = "package.receipt";
const MANIFEST: &str = "manifest.json";
const MAX_FILES: usize = 512;
const MAX_PACKAGE: u64 = 8 * 1024 * 1024;
const MAX_REFERENCE: u64 = 64 * 1024 * 1024;
const LIMITATIONS: &[&str] = &[
    "고정 설계 스냅샷과 선택 파일의 인계 사본입니다. 전체 프로젝트 이력과 자동 재개 상태는 포함하지 않습니다.",
    "목록에 등록된 근거와 묶음에 실제 포함한 파일은 파일 사본 열과 manifest에서 확인할 수 있습니다.",
    "물성, 제작, 환경과 측정의 미정값은 원래 설계에 보존합니다. 물리 정확도 합격은 미확립입니다.",
];

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Inclusion
{
    DesignAndReport,
    IncludeSelectedFiles,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request
{
    snapshot: SnapshotRef,
    records: Vec<Selection>,
    inclusion: Inclusion,
    rights_confirmed: bool,
}

#[derive(Serialize, Eq, PartialEq)]
struct Reference
{
    uri: String,
    bytes: u64,
    sha256: String,
}

#[derive(Default)]
struct Members
{
    files: BTreeMap<String,Reference>,
    contents: BTreeMap<String,Vec<u8>>,
    solver_runs: BTreeMap<String,Uuid>,
    rf_reports: BTreeMap<String, rf_reports::Binding>,
}

impl Members
{
    fn include(&mut self, reference: &Value, owner: &str) -> Result<String>
    {
        let relative = reference["uri"].as_str().filter(|path| path.strip_prefix(owner).is_some_and(|tail| tail.starts_with('/')))
            .ok_or(Error::Integrity("인계 원문의 경로가 선택 프로젝트에 속하지 않습니다."))?;
        let uri = format!("workspace/{relative}");
        let bytes = reference["bytes"].as_u64().filter(|count| *count <= MAX_REFERENCE)
            .ok_or(Error::Integrity("인계 원문에 정규 바이트 수가 필요합니다."))?;
        let digest = reference["sha256"].as_str().filter(|value| crate::archive::valid_digest(value))
            .ok_or(Error::Integrity("인계 원문에 정규 SHA-256이 필요합니다."))?;
        self.add(Reference {uri:uri.clone(),bytes,sha256:digest.to_owned()})?;
        Ok(uri)
    }

    fn inline(&mut self, name: &str, raw: Vec<u8>) -> Result<()>
    {
        self.add(Reference {uri:name.to_owned(),bytes:raw.len() as u64,sha256:sha256(&raw)})?;
        self.contents.insert(name.to_owned(),raw);
        Ok(())
    }

    fn add(&mut self, reference: Reference) -> Result<()>
    {
        crate::archive::validate_path(&reference.uri)?;
        if let Some(previous) = self.files.get(&reference.uri)
        {
            if previous != &reference
            {
                return Err(Error::Integrity("같은 인계 경로에 서로 다른 원문 해시가 있습니다."));
            }
        }
        else
        {
            self.files.insert(reference.uri.clone(),reference);
        }
        Ok(())
    }

    fn validate_names(&self) -> Result<()>
    {
        if self.files.len() > MAX_FILES
        {
            return Err(Error::Resource("인계 파일은 최대 512개입니다."));
        }
        let mut names = BTreeSet::new();
        for name in std::iter::once(MANIFEST).chain(self.files.keys().map(String::as_str))
        {
            if !names.insert(name.nfc().case_fold().collect::<String>())
            {
                return Err(Error::Conflict("인계에 정규화한 이름이 같은 파일이 있습니다."));
            }
        }
        if names.iter().any(|name| name.match_indices('/').any(|(end,_)| names.contains(&name[..end])))
        {
            return Err(Error::Conflict("인계에 파일과 폴더가 같은 경로가 있습니다."));
        }
        Ok(())
    }
}

struct Prepared
{
    preview: Value,
    plan: Vec<u8>,
    members: Members,
    snapshot: Value,
}

impl Project
{
    /// @brief 보고서와 원문 사본을 발행하기 전에 고정 목록·바이트 수·검토 해시를 계산한다.
    pub(crate) fn handoff_package_preview(&self, input: &Value) -> Result<Value>
    {
        Ok(self.prepare_handoff_package(input)?.preview)
    }

    /// @brief 같은 검토를 다시 구성해 정규 인계 파일과 접수 영수증을 원자적으로 공개한다.
    pub(crate) fn publish_handoff_package(&mut self, epoch: Uuid, key: &str, digest: String, input: &Value,
        review: &str, now: i64) -> Result<Value>
    {
        let key = external_key(epoch,key)?;
        if let Some(record) = self.state.archive_receipts.get(&key)
        {
            check_cached_request(record.expires_at,&record.digest,&digest,now)?;
            return Ok(record.response.clone());
        }
        self.reject_other_response_key(key,&digest,now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("다른 편집 또는 작업의 요청 키입니다."));
        }
        self.check_epoch(epoch,now)?;
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("인계 발행 영수증 보존 상한에 도달했습니다."));
        }
        let candidate = self.prepare_handoff_package(input)?;
        if candidate.preview["review_hash"] != review
        {
            return Err(Error::Conflict("인계 검토 이후 원본 또는 포함 범위가 바뀌었습니다."));
        }
        let identity = Publication::handoff_id(self.id(),review);
        let publication = if let Some(saved) = self.state.publications.get(&identity)
        {
            if saved.profile != HANDOFF_PROFILE
            {
                return Err(Error::Integrity("인계 파일 식별자의 발행 형식이 다릅니다."));
            }
            saved.verified_range(self,0,0)?;
            saved.clone()
        }
        else
        {
            if self.state.publications.len() >= crate::archive::MAX_PUBLICATIONS
            {
                return Err(Error::Resource("인계 및 프로젝트 보존 ZIP은 최대 32개입니다."));
            }
            let raw = codec::pack(self,&candidate)?;
            Publication::publish_handoff(self,&candidate.snapshot,review,&raw)?
        };
        let response = serde_json::to_value(&publication)?;
        let mut state = self.state.clone();
        state.publications.insert(identity,publication);
        state.archive_receipts.insert(key,ResponseReceipt {digest,expires_at:now+RETENTION_SECONDS,response:response.clone()});
        self.publish_state(state)?;
        Ok(response)
    }

    fn prepare_handoff_package(&self, input: &Value) -> Result<Prepared>
    {
        let request: Request = serde_json::from_value(input.clone())?;
        let include = matches!(request.inclusion,Inclusion::IncludeSelectedFiles);
        if include && !request.rights_confirmed
        {
            return Err(Error::Conflict("선택 원문을 인계하려면 자료 공유 권한을 확인하십시오."));
        }
        if request.records.len() > MAX_SELECTION
        {
            return Err(Error::Resource("인계 근거 선택은 최대 64개입니다."));
        }
        if include && request.records.is_empty()
        {
            return Err(Error::Schema("인계에 포함할 근거를 명시 선택하십시오."));
        }
        let mut selected = BTreeSet::new();
        for item in &request.records
        {
            if !selected.insert((item.kind,identity(&item.id)?))
            {
                return Err(Error::Schema("같은 인계 근거를 한 번 선택하십시오."));
            }
        }
        let (snapshot,document) = self.handoff_source(&request.snapshot)?;
        let index = self.handoff_index(&snapshot,&document)?;
        let available = index.iter().map(|item| (item.kind,item.id)).collect::<BTreeSet<_>>();
        if !selected.is_subset(&available)
        {
            return Err(Error::Conflict("선택한 스냅샷에서 찾을 수 없는 인계 근거가 있습니다."));
        }
        let owner = self.api_path()?;
        crate::archive::validate_path(&owner)?;
        if owner.strip_prefix("projects/").is_none_or(|name| name.is_empty() || name.contains('/'))
        {
            return Err(Error::Integrity("인계의 프로젝트 상대 경로가 다릅니다."));
        }
        let mut members = Members::default();
        let snapshot_path = members.include(&snapshot["artifact"],&owner)?;
        members.inline(&snapshot_path,canonical_bytes(&document)?)?;
        let mut items = Vec::with_capacity(index.len());
        for item in &index
        {
            let copy = include && selected.contains(&(item.kind,item.id));
            let copy_state = cover(item,copy,&owner,&mut members)?;
            let mut dto = serde_json::to_value(item)?;
            dto["copy_state"] = json!(copy_state);
            dto["selected_for_copy"] = json!(copy);
            items.push(dto);
        }
        let included = members.files.len();
        let details = report::solver_details(self,&index)?;
        let graph = report::plot(&details);
        let mut report = summary(&snapshot,&document,&items);
        report["limitations"] = json!(LIMITATIONS);
        report["inclusion"] = input["inclusion"].clone();
        report["rights_confirmed"] = json!(request.rights_confirmed);
        report["solver_details"] = json!(details);
        members.inline("report.json",canonical_bytes(&report)?)?;
        members.inline("report.md",report::markdown(self, &report, &details, graph.is_some())?)?;
        members.inline("project-index.json",canonical_bytes(&json!({"schema":"rfad.handoff-index/0.1","snapshot":snapshot,
            "project_path":owner,"view_only":true,"active_restore_supported":false}))?)?;
        if let Some(graph) = graph
        {
            members.inline(report::GRAPH_FILE,graph)?;
        }
        members.validate_names()?;
        let files = members.files.values().collect::<Vec<_>>();
        let plan = json!({"schema":HANDOFF_PROFILE,"project_id":document["project_id"],"project_path":owner,
            "snapshot_id":snapshot["snapshot_id"],"revision_id":document["revision_id"],"content_hash":snapshot["content_hash"],
            "files":files,"limitations":LIMITATIONS});
        let raw_plan = canonical_bytes(&plan)?;
        let plan_bytes = raw_plan.len() as u64;
        let name_overhead = |name: &str| 76+2*name.len() as u64;
        let size = 22+name_overhead(MANIFEST)+plan_bytes+files.iter().map(|file| name_overhead(&file.uri)+file.bytes).sum::<u64>();
        if plan_bytes > 256 * 1024 || size > MAX_PACKAGE
        {
            return Err(Error::Resource("인계 발행은 ZIP 8 MiB까지 지원합니다. 원문 선택을 줄이십시오."));
        }
        let review = canonical_hash(&json!({"input":input,"manifest":plan}))?;
        let preview = bounded(json!({"profile":HANDOFF_PROFILE,"project_id":document["project_id"],"snapshot_id":snapshot["snapshot_id"],
            "revision_id":document["revision_id"],"content_hash":snapshot["content_hash"],"review_hash":review,"files":files,
            "estimated_bytes":size,"limitations":LIMITATIONS,"read_only_handoff":true,"evidence_count":items.len(),
            "included_count":included,"preview_records":&items[..items.len().min(MAX_PAGE)]}))?;
        Ok(Prepared {preview,plan:raw_plan,members,snapshot})
    }
}

fn covers(owner: &str, item: &Value) -> bool
{
    item["uri"].as_str().is_some_and(|uri| uri.strip_prefix(owner).is_some_and(|tail| tail.starts_with('/')))
}

fn cover(item: &Evidence, copy: bool, owner: &str, members: &mut Members) -> Result<&'static str>
{
    let artifacts = rows_or_empty(&item.detail["artifacts"])?;
    if item.kind == Kind::Snapshot
    {
        return Ok("included");
    }
    if item.kind == Kind::Output && copy
    {
        if artifacts.is_empty()
        {
            return Ok("no_file_record");
        }
        if !artifacts.iter().all(|artifact| covers(owner,artifact))
        {
            return Ok("external_storage_reference_only");
        }
        for artifact in artifacts
        {
            members.include(artifact,owner)?;
        }
        return Ok("included");
    }
    if !copy || item.artifact.is_null()
    {
        return Ok(if item.artifact.is_null() && artifacts.is_empty() {"no_file_record"} else {"registered_reference_only"});
    }
    if !covers(owner,&item.artifact)
    {
        return Ok("external_storage_reference_only");
    }
    let key = members.include(&item.artifact,owner)?;
    if item.kind == Kind::SolverResult
    {
        members.solver_runs.insert(key,item.id);
    }
    else if item.kind == Kind::VerificationReport
    {
        members.rf_reports.insert(key, rf_reports::Binding::from_row(item));
    }
    if item.kind == Kind::Network
    {
        for field in ["original","normalized_hdf5"]
        {
            if !item.detail[field].is_null()
            {
                members.include(&item.detail[field],owner)?;
            }
        }
    }
    Ok("included")
}
