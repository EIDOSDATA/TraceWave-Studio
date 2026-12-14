//! @brief 제한된 RF 검증 캠페인의 검토, 불변 기록과 공개 조회다.

mod assessment;
mod definition;
mod execution;

use super::*;
use definition::{PROFILE, Usage};

pub(crate) const READS: &[&str] = &["rf.validation.preview", "rf.validation.list", "rf.validation.get", "rf.validation.reports"];
pub(crate) const MUTATIONS: &[&str] = &["rf.validation.create", "rf.validation.advance", "rf.validation.cancel", "rf.validation.assess"];
pub(crate) const RF_VALIDATION_PROFILE: &str = PROFILE;
const MAX_CAMPAIGNS: usize = 16;
const MAX_REPORTS: usize = 16;
const MAX_RECORD_BYTES: usize = 256 * 1024;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Campaign
{
    pub(super) id: Uuid,
    pub(super) name: String,
    definition: Value,
    pub(super) snapshot: Value,
    created_at: i64,
    started_at: Option<i64>,
    cancelled: bool,
    usage: Usage,
    jobs: BTreeMap<String, BTreeMap<execution::Phase, Uuid>>,
    pub(super) reports: Vec<Value>,
}

pub(crate) struct RfValidationRequest<'a>
{
    pub epoch: Uuid,
    pub key: &'a str,
    pub digest: String,
    pub input: &'a Value,
}

impl Project
{
    /// @brief 원본의 단일 기록자를 통해 공개 조회와 고정 계획을 처리한다.
    pub(crate) fn rf_validation_read(&self, method: &str, input: &Value, engine: Option<&Path>, now: i64) -> Result<Value>
    {
        match method
        {
            "rf.validation.preview" if closed(input, &["expected_revision", "name"]) =>
            {
                let (preview, _) = self.rf_validation_preview(identity(&input["expected_revision"])?, name(&input["name"])?, engine, now)?;
                Ok(preview)
            }
            "rf.validation.list" if closed(input, &["offset", "limit"]) =>
            {
                let mut records: Vec<_> = self.state.rf_validations.values().collect();
                records.sort_by_key(|entry| std::cmp::Reverse((entry.created_at, entry.id)));
                let items = records.into_iter().map(|record|
                {
                    let state = record.lifecycle(self)?.0;
                    let state = if state == "plan" && !record.reports.is_empty() { "recorded" } else { state };
                    Ok(json!({"validation_id": record.id, "name": record.name, "created_at": record.created_at,
                        "state": state, "latest_report_id": record.reports.last().map(|report| &report["report_id"]),
                        "report_count": record.reports.len()}))
                }).collect::<Result<Vec<_>>>()?;
                page(items, input)
            }
            "rf.validation.get" if closed(input, &["validation_id", "report_id"]) =>
            {
                let record = self.rf_validation_record(&input["validation_id"])?;
                if input["report_id"].is_null()
                {
                    return record.current_view(self, now);
                }
                let id = identity(&input["report_id"])?;
                let item = record.reports.iter().find(|report| report["report_id"] == json!(id))
                    .ok_or(Error::Conflict("선택한 검증 기록에 해당 판정이 없습니다."))?;
                let mut value = verified_json(self, &item["artifact"])?;
                if value["validation_id"] != json!(record.id) || canonical_hash(&value)? != item["assessment_hash"]
                {
                    return Err(Error::Integrity("판정 보고서의 소유권 또는 내용 해시가 다릅니다."));
                }
                value["assessment_hash"] = item["assessment_hash"].clone();
                Ok(value)
            }
            "rf.validation.reports" if closed(input, &["validation_id", "offset", "limit"]) =>
            {
                let record = self.rf_validation_record(&input["validation_id"])?;
                let items = record.reports.iter().rev().map(|report| json!({
                    "report_id": report["report_id"], "created_at": report["created_at"],
                    "status": report["status"], "assessment_hash": report["assessment_hash"]
                })).collect();
                page(items, input)
            }
            _ => Err(Error::Schema("RF 검증 조회에 필요한 명시 입력을 확인하십시오.")),
        }
    }

    /// @brief 검토가 snapshot 파일을 게시하지 않으며 현재 개정과 실행기 식별자를 고정한다.
    fn rf_validation_preview(&self, expected: Uuid, name: &str, engine: Option<&Path>, now: i64) -> Result<(Value, Value)>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("검토 후 프로젝트 개정이 바뀌었습니다."));
        }
        let source = self.read_revision(expected)?;
        let snapshot = self.snapshot_reference(expected, &source, Uuid::new_v4(), name, now)?;
        let definition = definition::workflow(&source, &snapshot, name, engine)?;
        let review_hash = canonical_hash(&definition)?;
        Ok((bounded(json!({"profile": PROFILE, "review_hash": review_hash, "definition": definition,
            "execution_available": engine.is_some(), "manufacturing": null, "measurement": null}))?, snapshot))
    }

    /// @brief 재전송 영수증과 캠페인 상태를 같은 작업 기록에 게시한다.
    pub(crate) fn rf_validation_mutate(&mut self, method: &str, request: RfValidationRequest<'_>,
        engine: Option<&Path>, other_slot_busy: bool, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch, request.key)?;
        if method == "rf.validation.advance"
        {
            let input = request.input;
            let mut value = match self.replay_job(request.epoch, request.key, &request.digest, now)?
            {
                Some(ack) => ack,
                None => self.advance_rf_validation(request, engine, other_slot_busy, now)?,
            };
            for field in ["validation_id", "case_id", "phase"]
            {
                value[field] = input[field].clone();
            }
            return Ok(value);
        }
        if let Some(record) = self.state.rf_validation_receipts.get(&key)
        {
            check_cached_request(record.expires_at, &record.digest, &request.digest, now)?;
            return Ok(record.response.clone());
        }
        self.reject_other_response_key(key, &request.digest, now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(request.epoch, now)?;
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("RF 검증 영수증의 보존 상한을 초과했습니다."));
        }
        let mut state = self.state.clone();
        let input = request.input;
        let response = match method
        {
            "rf.validation.create" if closed(input, &["expected_revision", "name", "review_hash"]) =>
            {
                self.create_rf_campaign(&mut state, input, engine, now)?
            }
            "rf.validation.cancel" if closed(input, &["validation_id"]) =>
            {
                let id = self.rf_validation_record(&input["validation_id"])?.id;
                self.cancel_rf_campaign(&mut state, id, now)?
            }
            "rf.validation.assess" if closed(input, &["validation_id"]) =>
            {
                let id = self.rf_validation_record(&input["validation_id"])?.id;
                self.assess_rf_campaign(state.rf_validations.get_mut(&id)
                    .ok_or(Error::Integrity("판정할 캠페인이 필요합니다."))?, now)?
            }
            _ => return Err(Error::Schema("RF 검증 요청에 필요한 명시 입력을 확인하십시오.")),
        };
        state.rf_validation_receipts.insert(key, ResponseReceipt {digest: request.digest,
            expires_at: now + RETENTION_SECONDS, response: response.clone()});
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 검토한 해시와 동일한 고정 캠페인만 스냅샷 및 정의와 함께 봉인한다.
    fn create_rf_campaign(&self, state: &mut State, input: &Value, engine: Option<&Path>, now: i64) -> Result<Value>
    {
        let expected = identity(&input["expected_revision"])?;
        let title = name(&input["name"])?;
        let reviewed = input["review_hash"].as_str().filter(|hash| hash.len() == 64
            && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
            .ok_or(Error::Schema("검토 해시에는 소문자 SHA-256이 필요합니다."))?;
        let (preview, snapshot) = self.rf_validation_preview(expected, title, engine, now)?;
        if preview["review_hash"] != reviewed
        {
            return Err(Error::Conflict("원본, 검증 조건 또는 실행 환경이 검토 이후 바뀌었습니다."));
        }
        if state.rf_validations.len() >= MAX_CAMPAIGNS
        {
            return Err(Error::Resource("검증 캠페인 보존 상한 16개에 도달했습니다."));
        }
        let id = Uuid::new_v4();
        let mut definition = preview["definition"].clone();
        definition["validation_id"] = json!(id);
        definition["snapshot"] = snapshot.clone();
        definition["review_hash"] = json!(reviewed);
        let bytes = canonical_bytes(&bounded(definition)?)?;
        let source = self.read_revision(expected)?;
        let initial = bytes.len() as u64 + canonical_bytes(&source)?.len() as u64;
        let folder = format!("{}/rf-validations/{id}", self.api_path()?);
        self.owned_subfolder(&folder)?;
        let reference = self.seal_solver_file(&folder, "definition.json", &bytes)?;
        self.seal_snapshot(&snapshot, &source)?;
        let record = Campaign {id, name: title.to_owned(), definition: reference.clone(), snapshot: snapshot.clone(),
            created_at: now, started_at: None, cancelled: false, jobs: BTreeMap::new(), reports: Vec::new(),
            usage: Usage {disk_bytes: initial, ..Usage::default()}};
        state.rf_validations.insert(id, record);
        Ok(json!({"validation_id": id, "state": "plan", "plan_hash": reference["sha256"], "snapshot": snapshot}))
    }

    /// @brief 조회와 변경의 식별자를 현재 프로젝트의 보존 기록으로 한정한다.
    fn rf_validation_record(&self, value: &Value) -> Result<&Campaign>
    {
        self.state.rf_validations.get(&identity(value)?)
            .ok_or(Error::Conflict("현재 프로젝트의 검증 기록을 찾을 수 없습니다."))
    }
}

impl Campaign
{
    /// @brief 작업표가 원본 파일을 열지 않고 접수 키와 소유 캠페인을 연결할 수 있게 한다.
    pub(super) fn job_keys(&self) -> impl Iterator<Item = Uuid> + '_
    {
        self.jobs.values().flat_map(BTreeMap::values).copied()
    }

    /// @brief 접수한 작업이 캠페인의 예산을 사용했는지 확인한다.
    pub(super) fn owns_job(&self, key: Uuid) -> bool
    {
        self.job_keys().any(|job| job == key)
    }
}

/// @brief 현재 공개 입력에 필요한 필드 이름과 개수를 검사한다.
fn closed(value: &Value, expected: &[&str]) -> bool
{
    value.as_object().is_some_and(|row| row.len() == expected.len() && expected.iter().all(|key| row.contains_key(*key)))
}

/// @brief 기존 검증 이름의 유니코드 글자 수와 제어 문자 경계를 보존한다.
fn name(value: &Value) -> Result<&str>
{
    value.as_str().filter(|name| !name.trim().is_empty() && name.chars().count() <= 80 && !name.chars().any(|ch| ch < ' '))
        .ok_or(Error::Schema("검증 이름은 제어 문자가 없는 1~80자여야 합니다."))
}

/// @brief 입력한 UUID가 정규 문자열인지 확인한다.
fn identity(value: &Value) -> Result<Uuid>
{
    let id: Uuid = serde_json::from_value(value.clone())?;
    if value != &json!(id)
    {
        return Err(Error::Schema("정규 UUID 식별자가 필요합니다."));
    }
    Ok(id)
}

/// @brief 제한된 페이지에서 전체 개수와 다음 시작 위치를 제공한다.
fn page(items: Vec<Value>, input: &Value) -> Result<Value>
{
    let bounds = || Error::Schema("검증 목록은 0 이상의 시작 순번과 1~25개 페이지가 필요합니다.");
    let offset = input["offset"].as_u64().and_then(|value| usize::try_from(value).ok()).ok_or_else(bounds)?;
    let limit = input["limit"].as_u64().filter(|limit| (1..=25).contains(limit)).ok_or_else(bounds)? as usize;
    if offset > items.len()
    {
        return Err(Error::Schema("검증 목록의 시작 순번이 범위를 벗어났습니다."));
    }
    let end = (offset + limit).min(items.len());
    bounded(json!({"profile": PROFILE, "offset": offset, "total": items.len(), "items": &items[offset..end],
        "next_offset": (end < items.len()).then_some(end)}))
}

/// @brief 참조의 해시와 크기를 확인한 정규 JSON만 조회한다.
pub(super) fn verified_json(project: &Project, reference: &Value) -> Result<Value>
{
    let bytes = project.read_artifact_reference(reference, MAX_RECORD_BYTES as u64)?;
    let value = serde_json::from_slice(&bytes)?;
    if canonical_bytes(&value)? != bytes
    {
        return Err(Error::Integrity("검증 기록의 저장 JSON이 정규 바이트와 다릅니다."));
    }
    Ok(value)
}

/// @brief RC10과 동일하게 보존·전송할 DTO를 256 KiB 이내로 제한한다.
fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_RECORD_BYTES
    {
        return Err(Error::Resource("검증 기록이 256 KiB 상한을 초과했습니다."));
    }
    Ok(value)
}
