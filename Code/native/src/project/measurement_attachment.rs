//! @brief 측정 첨부 원문을 별도 불변 자료와 접수 영수증으로 보관한다.

use super::measurement_history::MEASUREMENT_PROFILE;
use super::network_import::SelectedNetworkFile;
use super::*;
use base64::{DecodeError, Engine, engine::general_purpose::STANDARD};

pub(crate) const MAX_MEASUREMENT_ATTACHMENT_BYTES: usize = 512 * 1024;
const MAX_ATTACHMENTS: usize = 16;
const MAX_TOTAL: u64 = 8 * 1024 * 1024;

/// @brief 파일 선택 시 읽은 첨부 원문과 표시할 MIME을 함께 보관한다.
pub struct SelectedMeasurementAttachment
{
    file: SelectedNetworkFile,
    media_type: &'static str,
}

impl SelectedMeasurementAttachment
{
    pub fn open(path: PathBuf) -> Result<Self>
    {
        let extension = path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase);
        let media_type = match extension.as_deref()
        {
            Some("pdf") => "application/pdf",
            Some("json") => "application/json",
            Some("csv") => "text/csv",
            Some("txt" | "log") => "text/plain",
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            _ => "application/octet-stream",
        };
        let file = SelectedNetworkFile::open_with_limit(path, MAX_MEASUREMENT_ATTACHMENT_BYTES)?;
        if file.bytes().is_empty()
        {
            return Err(Error::Resource("비어 있는 측정 첨부 원문을 등록할 수 없습니다."));
        }
        Ok(Self {file,media_type})
    }

    pub fn description(&self) -> (&str, &'static str, usize, &str)
    {
        let (bytes, digest) = self.file.source();
        (self.file.name(),self.media_type,bytes,digest)
    }
}

impl Project
{
    /// @brief 화면에서 검토한 첨부를 같은 기준 개정과 바이트에서만 등록한다.
    pub fn register_measurement_attachment_file(&mut self, file: &SelectedMeasurementAttachment, role: &str,
        expected: Uuid, command: Uuid) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("첨부를 검토한 기준 개정이 바뀌었습니다."));
        }
        file.file.check_original("선택한 첨부가 바뀌었습니다. 원문을 다시 선택하십시오.")?;
        let (name,media_type,_,digest) = file.description();
        let input = json!({"name":name,"role":role,"media_type":media_type,
            "content_base64":STANDARD.encode(file.file.bytes()),"sha256":digest});
        validate_attachment_input(&input)?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?;
        let output = self.add_measurement_attachment(epoch.id, &command.to_string(), &input, now)?;
        Ok(json!({"id":output["id"],"name":output["name"],"role":output["role"],"media_type":output["media_type"],
            "artifact":output["artifact"]}))
    }

    /// @brief 원문 파일을 먼저 봉인하고 등록 및 요청 영수증을 하나의 상태로 게시한다.
    pub(crate) fn add_measurement_attachment(&mut self, epoch: Uuid, key: &str, input: &Value, now: i64) -> Result<Value>
    {
        let digest = attachment_digest(input)?;
        let request = external_key(epoch, key)?;
        if let Some(receipt) = self.state.measurement_receipts.get(&request)
        {
            check_cached_request(receipt.expires_at, &receipt.digest, &digest, now)?;
            return Ok(receipt.response.clone());
        }
        self.reject_other_response_key(request, &digest, now)?;
        if self.state.receipts.contains_key(&request) || self.state.jobs.contains_key(&request)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(epoch, now)?;
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("측정 첨부 영수증의 보존 상한에 도달했습니다."));
        }
        validate_attachment_input(input)?;
        let raw = decode_attachment(&input["content_base64"])?;
        let checksum = sha256(&raw);
        if input["sha256"] != checksum
        {
            return Err(Error::Integrity("첨부 원문의 선언 hash와 실제 바이트가 다릅니다."));
        }
        let id = attachment_id(self.id(), input, &checksum)?;
        let uri = format!("{}/measurement-attachments/{id}/source.bin", self.api_path()?);
        let descriptor = json!({"id":id,"name":input["name"],"role":input["role"],"media_type":input["media_type"],
            "artifact":{"uri":uri,"bytes":raw.len(),"sha256":checksum}});
        let archive = self.measurement_publications()?;
        let known = self.measurement_attachments(&archive, None)?;
        let mut state = self.state.clone();
        if let Some(previous) = known.get(&id)
        {
            if *previous != descriptor || self.measurement_artifact(&previous["artifact"], MAX_MEASUREMENT_ATTACHMENT_BYTES as u64)? != raw
            {
                return Err(Error::Integrity("등록한 첨부 원문과 요청의 바이트 또는 설명이 다릅니다."));
            }
        }
        else
        {
            let total: u64 = known.values().filter_map(|entry| entry["artifact"]["bytes"].as_u64()).sum();
            if known.len() >= MAX_ATTACHMENTS || total + raw.len() as u64 > MAX_TOTAL
            {
                return Err(Error::Resource("측정 첨부는 프로젝트당 16개와 합계 8 MiB 이내입니다."));
            }
            self.seal_project_source(&uri, &raw)?;
            state.measurement_attachments.insert(id, descriptor.clone());
        }
        let mut response = descriptor;
        response["project_id"] = json!(self.id());
        response["attachment_id"] = json!(id);
        state.measurement_receipts.insert(request, ResponseReceipt {digest,expires_at:now + RETENTION_SECONDS,response:response.clone()});
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 접수한 원래 응답과 만료 또는 미확인 상태를 조용한 재등록 없이 조회한다.
    pub(crate) fn measurement_receipt(&self, epoch: Uuid, key: &str, now: i64) -> Result<Value>
    {
        let key = external_key(epoch, key)?;
        let applied = self.state.receipts.get(&key);
        if applied.is_some_and(|item| !matches!(item.native_command, Some(NativeCommand::Measurement {..})))
            || self.state.jobs.contains_key(&key) || self.state.cancellations.contains_key(&key)
            || self.state.study_receipts.contains_key(&key) || self.state.archive_receipts.contains_key(&key)
            || self.state.pcb_import_receipts.contains_key(&key) || self.state.rf_validation_receipts.contains_key(&key)
        {
            return Err(Error::Conflict("다른 기능에서 발급한 영수증입니다."));
        }
        let (status, response) = match (self.state.measurement_receipts.get(&key), applied)
        {
            (Some(receipt), _) if receipt.expires_at > now => ("found", Some(receipt.response.clone())),
            (Some(_), _) => ("expired", None),
            (None, Some(record)) =>
            {
                if record.public.as_ref().is_some_and(|receipt| receipt.expires_at > now)
                {
                    ("found", Some(super::measurement_review::measurement_response(record)?))
                }
                else
                {
                    ("expired", None)
                }
            }
            (None, None) => ("unresolved", None),
        };
        Ok(json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),"authoritative":true,"status":status,
            "response":response,"may_resubmit":false}))
    }
}

/// @brief 최초 등록과 보존 원문 대조에서 같은 공개 요청의 정규 해시를 계산한다.
pub(super) fn attachment_digest(input: &Value) -> Result<String>
{
    canonical_hash(&json!({"method":"measurement.attachment.add","input":input}))
}

/// @brief 이름·역할·형식과 원문 해시에 소유 프로젝트를 결합해 등록 식별자를 계산한다.
pub(super) fn attachment_id(project: Uuid, input: &Value, checksum: &str) -> Result<Uuid>
{
    let identity = canonical_hash(&json!({"name":input["name"],"role":input["role"],"media_type":input["media_type"],"sha256":checksum}))?;
    Ok(Uuid::new_v5(&project, format!("measurement-attachment:{identity}").as_bytes()))
}

/// @brief 등록하거나 대조할 첨부의 설명에 같은 문자와 역할 제한을 적용한다.
pub(super) fn validate_attachment_input(input: &Value) -> Result<()>
{
    if !input["name"].as_str().is_some_and(|name| (1..=256).contains(&name.chars().count())
        && name == name.trim() && !name.chars().any(char::is_control))
    {
        return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다."));
    }
    if !matches!(input["role"].as_str(), Some("calibration" | "specimen" | "environment" | "processing" | "other"))
        || !input["media_type"].as_str().is_some_and(valid_media_type)
    {
        return Err(Error::Schema("첨부 원문의 역할 또는 명시 media type이 유효하지 않습니다."));
    }
    Ok(())
}

pub(super) fn valid_media_type(value: &str) -> bool
{
    value.split_once('/').is_some_and(|(kind, subtype)| [kind, subtype].into_iter().all(|part|
        !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-'))))
}

fn decode_attachment(input: &Value) -> Result<Vec<u8>>
{
    let encoded = input.as_str().filter(|input| (1..=MAX_MEASUREMENT_ATTACHMENT_BYTES.div_ceil(3) * 4).contains(&input.len()))
        .ok_or(Error::Resource("측정 첨부 원문은 파일당 512 KiB 이하입니다."))?;
    let raw = STANDARD.decode(encoded).map_err(|error| match error
    {
        DecodeError::InvalidLastSymbol { .. } => Error::Resource("첨부 원문이 유한 정규 base64 계약과 다릅니다."),
        _ => Error::Schema("첨부 원문의 base64를 읽을 수 없습니다."),
    })?;
    if raw.is_empty() || raw.len() > MAX_MEASUREMENT_ATTACHMENT_BYTES || STANDARD.encode(&raw) != encoded
    {
        return Err(Error::Resource("첨부 원문이 유한 정규 base64 계약과 다릅니다."));
    }
    Ok(raw)
}
