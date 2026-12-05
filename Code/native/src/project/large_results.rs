//! @brief 소유 프로젝트에 외부 대용량 결과를 등록하고 제한된 읽기와 이관을 제공한다.

use super::{Job, JobRequest, Operation, Project, canonical_bytes};
use crate::{Error,Result,physical_setup::identity};
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
use std::path::{Path,PathBuf};
use uuid::Uuid;

mod fields;
mod hdf;
mod links;
mod package;
mod source;
mod traces;
mod worker;

pub(super) use worker::LargeTask;

pub(crate) const PROFILE: &str = "rfad.large-result-library/0.1";
pub(crate) const REGISTER: &str = "result.large.register";
pub(crate) const TRANSFER: &str = "result.large.transfer";
pub(crate) const MUTATIONS: &[&str] = &[REGISTER,TRANSFER];
pub(crate) const READS: &[&str] = &["result.large.list","result.large.runtime","result.large.field",
    "result.large.slice","result.large.curves"];
const MAX_FIELD_BYTES: u64 = 1056 * 1024 * 1024;
const MAX_TRACE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PROJECT_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_RECORDS: usize = 16;
const MAX_RESPONSE: usize = 256 * 1024;
const MAX_INDEX: u64 = 128 * 1024;

#[derive(Clone,Copy,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum Kind
{
    Field,
    Traces,
}

impl Kind
{
    fn parse(value: &Value) -> Result<Self>
    {
        match value.as_str()
        {
            Some("field") => Ok(Self::Field),
            Some("traces") => Ok(Self::Traces),
            _ => Err(Error::Schema("대용량 결과 유형은 필드 또는 복소 곡선이어야 합니다.")),
        }
    }

    fn limit(self) -> u64
    {
        match self
        {
            Self::Field => MAX_FIELD_BYTES,
            Self::Traces => MAX_TRACE_BYTES,
        }
    }
}

/// @brief 접수 당시의 파일 길이와 원래 개정·수신 토큰을 작업에 보존한다.
#[derive(Clone,Deserialize,Serialize)]
pub(crate) struct Intake
{
    token: Uuid,
    kind: Option<Kind>,
    name: String,
    source_name: String,
    revision_id: Uuid,
    bytes: u64,
    remaining: u64,
}

#[derive(Clone,Deserialize,Serialize)]
pub(super) struct Record
{
    id: Uuid,
    token: Uuid,
    kind: Kind,
    name: String,
    source_name: String,
    revision_id: Uuid,
    artifact: Value,
    seal: Value,
    details: Value,
    origin: Option<Value>,
}

impl Record
{
    fn summary(&self) -> Value
    {
        let mut value = json!({"id":self.id,"kind":self.kind,"name":self.name,"source_name":self.source_name,
            "revision_id":self.revision_id,"artifact":self.artifact,"details":self.details,
            "conditions":{"manufacturing":null,"measurement":null,"physics_validated":false}});
        if let Some(origin) = &self.origin
        {
            value["origin"] = origin.clone();
        }
        value
    }
}

impl Project
{
    /// @brief 같은 영수증의 재전송을 우선 처리하고 새 원문은 소유 프로젝트의 수신 토큰에서만 찾는다.
    pub(crate) fn admit_large_result(&mut self, method: &str, input: &Value, epoch: Uuid, key: &str,
        digest: String, now: i64) -> Result<Value>
    {
        if let Some(accepted) = self.replay_job(epoch,key,&digest,now)?
        {
            return Ok(accepted);
        }
        if self.has_large_work()
        {
            return Err(Error::Conflict("이 프로젝트에 등록 또는 이관 중인 대용량 결과가 있습니다."));
        }
        let (operation,expected) = match method
        {
            REGISTER if exact(input,&["revision_id","token","kind","name","source_name"]) =>
            {
                let revision_id = identity(&input["revision_id"])?;
                let token = identity(&input["token"])?;
                let kind = if input["kind"] == "package" {None} else {Some(Kind::parse(&input["kind"])?)};
                let result_name = name(&input["name"])?.to_owned();
                let source_name = name(&input["source_name"])?.to_owned();
                if revision_id != self.head()
                {
                    return Err(Error::Conflict("등록하기 전에 프로젝트 개정이 바뀌었습니다."));
                }
                if self.state.large_results.contains_key(&token)
                {
                    return Err(Error::Conflict("이미 등록한 결과 수신 토큰입니다."));
                }
                if self.state.large_results.len() >= MAX_RECORDS
                {
                    return Err(Error::Resource("대용량 결과 목록의 등록 상한 16개에 도달했습니다."));
                }
                let (_,bytes) = source::regular_file(&self.large_inbox(token)?)?;
                let used: u64 = self.state.large_results.values().filter_map(|row| row.artifact["bytes"].as_u64()).sum();
                let remaining = MAX_PROJECT_BYTES.saturating_sub(used);
                let limit = kind.map_or(MAX_FIELD_BYTES+package::MAX_OVERHEAD,|kind| kind.limit().min(remaining));
                if !(8..=limit).contains(&bytes)
                {
                    return Err(Error::Resource("대용량 결과의 파일 또는 프로젝트 용량 상한을 초과했습니다."));
                }
                (Operation::LargeRegister {intake:Intake {token,kind,name:result_name,source_name,revision_id,bytes,remaining}},Some(revision_id))
            }
            TRANSFER if exact(input,&["id"]) =>
            {
                let id = identity(&input["id"])?;
                self.large_record(id)?;
                (Operation::LargeTransfer {id},None)
            }
            _ => return Err(Error::Schema("대용량 결과 등록 또는 이관의 명시 입력을 확인하십시오.")),
        };
        self.admit_job(JobRequest {epoch,key:key.to_owned(),digest,expected,operation},now)
    }

    /// @brief 목록, 런타임, 곡선 또는 필드의 요청한 유한 부분만 반환한다.
    pub(crate) fn read_large_result(&self, method: &str, input: &Value) -> Result<Value>
    {
        match method
        {
            "result.large.runtime" if exact(input,&[]) => return Ok(json!({"profile":PROFILE,
                "h5py":null,"numpy":null,"reader":"hdf5-pure","reader_version":"0.47.0"})),
            "result.large.list" if exact(input,&[]) =>
            {
                let records: Vec<_> = self.state.large_results.values().map(Record::summary).collect();
                return bounded(json!({"profile":PROFILE,"records":records}));
            }
            _ => (),
        }
        let required = match method
        {
            "result.large.field" => &["id"][..],
            "result.large.slice" => &["id","selection"][..],
            "result.large.curves" => &["id","offset","mode","metric"][..],
            _ => return Err(Error::Schema("대용량 결과에 요청한 조회 종류가 없습니다.")),
        };
        if !exact(input,required)
        {
            return Err(Error::Schema("대용량 결과의 식별자와 선택 범위를 확인하십시오."));
        }
        let id = identity(&input["id"])?;
        let record = self.large_record(id)?;
        let (path,index) = self.large_source(record)?;
        let (file,length) = source::regular_file(&path)?;
        let hdf = hdf::Hdf::open(source::IndexedSource::new(file,length,index)?)?;
        let mut read = match (method,record.kind)
        {
            ("result.large.curves",Kind::Traces) => traces::Traces::read(&hdf,false)?.page(&hdf,input)?,
            ("result.large.field",Kind::Field) => fields::Field::read(&hdf)?.describe(&record.artifact),
            ("result.large.slice",Kind::Field) => fields::Field::read(&hdf)?.page(&hdf,&record.artifact,&input["selection"])?,
            _ => return Err(Error::Schema("선택한 결과 유형에서 지원하지 않는 조회입니다.")),
        };
        read["id"] = json!(id);
        bounded(read)
    }

    fn large_record(&self, id: Uuid) -> Result<&Record>
    {
        self.state.large_results.values().find(|row| row.id == id)
            .ok_or(Error::MissingArtifact("이 프로젝트에 등록된 대용량 결과가 없습니다."))
    }

    fn large_inbox(&self, token: Uuid) -> Result<PathBuf>
    {
        Ok(self.root.join(self.api_path()?).join("result-inbox").join(format!("{token}.h5")))
    }

    fn large_base(&self, id: Uuid) -> Result<String>
    {
        Ok(format!("{}/large-results/{id}",self.api_path()?))
    }

    fn large_source(&self, record: &Record) -> Result<(PathBuf,source::Index)>
    {
        let base = self.large_base(record.id)?;
        if record.artifact["uri"] != format!("{base}/source.h5") || record.seal["uri"] != format!("{base}/index.json")
        {
            return Err(Error::Integrity("등록 원문이 해당 프로젝트의 결과 저장 경로와 다릅니다."));
        }
        let raw = self.read_artifact_reference(&record.seal,MAX_INDEX)?;
        let index: source::Index = serde_json::from_slice(&raw).map_err(|_| Error::Integrity("대용량 결과의 블록 색인이 손상됐습니다."))?;
        if record.artifact["sha256"] != index.sha256 || record.artifact["bytes"] != index.bytes
            || canonical_bytes(&serde_json::to_value(&index)?)? != raw
        {
            return Err(Error::Integrity("블록 색인과 원문 전체의 봉인 해시가 다릅니다."));
        }
        Ok((self.root.join(base).join("source.h5"),index))
    }
}

fn exact(value: &Value, fields: &[&str]) -> bool
{
    value.as_object().is_some_and(|object| object.len() == fields.len() && fields.iter().all(|name| object.contains_key(*name)))
}

fn name(value: &Value) -> Result<&str>
{
    value.as_str().filter(|value| !value.trim().is_empty() && value.len() <= 512)
        .ok_or(Error::Schema("대용량 결과 이름과 원본 파일명을 512바이트 이내로 지정하십시오."))
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_RESPONSE
    {
        return Err(Error::Resource("대용량 결과의 조회 응답이 256 KiB를 초과했습니다."));
    }
    Ok(value)
}

fn reference(uri: String, bytes: u64, digest: &str) -> Value
{
    json!({"uri":uri,"bytes":bytes,"sha256":digest})
}
