//! @brief 보존할 CAM 원문에 공용 속성, 숫자와 보고서 한도를 적용한다.

use super::model::FILE_LIMIT;
use super::reader::decode_escapes;
use super::CAM_FORMAT;
use crate::canonical::sha256;
use crate::{Error, Result, canonical_hash};
use serde_json::{Value, json};
use std::collections::BTreeMap;

mod gerber;
mod job;
mod xnc;

#[cfg(test)]
mod tests;

pub(in crate::project) const XNC_FORMAT: &str = "xnc";
pub(in crate::project) const GERBER_FORMAT: &str = "gerber_x2";

const MAX_OPERATIONS: usize = 65_536;
const MAX_ATTRIBUTE_FIELDS: usize = 32;
const MAX_ATTRIBUTE_CHARS: usize = 8192;

type Tags = BTreeMap<String,Vec<String>>;

#[derive(Clone,Copy)]
enum Unit
{
    Millimeter,
    Inch,
}

impl Unit
{
    fn scale(self) -> f64
    {
        match self
        {
            Self::Millimeter => 1.0,
            Self::Inch => 25.4,
        }
    }

    fn label(self) -> &'static str
    {
        match self
        {
            Self::Millimeter => "mm",
            Self::Inch => "inch",
        }
    }
}

#[derive(Default)]
struct Attributes
{
    file: Tags,
    aperture: Tags,
    object: Tags,
}

impl Attributes
{
    /// @brief TF·TA·TO 표시와 TD 초기화의 적용 대상을 원문처럼 구분한다.
    fn command(&mut self, command: &str) -> Result<()>
    {
        let (operation,data) = command.split_at_checked(2).ok_or(Error::Schema("CAM 속성 명령이 비어 있습니다."))?;
        if operation == "TD"
        {
            if data.is_empty()
            {
                self.aperture.clear();
                self.object.clear();
            }
            else
            {
                self.aperture.remove(data);
                self.object.remove(data);
            }
            return Ok(());
        }
        let target = match operation
        {
            "TF" => &mut self.file,
            "TA" => &mut self.aperture,
            "TO" => &mut self.object,
            _ => return Err(Error::Unsupported("지원하지 않는 CAM 속성 명령입니다.")),
        };
        let fields: Vec<_> = data.splitn(MAX_ATTRIBUTE_FIELDS+1,',').collect();
        let (key,values) = fields.split_first().ok_or(Error::Schema("CAM 속성 이름에 원문이 필요합니다."))?;
        if key.is_empty() || fields.len() > MAX_ATTRIBUTE_FIELDS
            || fields.iter().any(|value| value.chars().count() > MAX_ATTRIBUTE_CHARS)
        {
            return Err(Error::Resource("CAM 속성 값이 유한 상한을 벗어났습니다."));
        }
        let values = values.iter().map(|part| decode_escapes(part)).collect::<Result<Vec<_>>>()?;
        if operation == "TF" && matches!(*key, ".FileFunction" | ".FilePolarity")
            && let Some(previous) = target.get(*key)
            && !previous.iter().map(|value| value.trim()).eq(values.iter().map(|value| value.trim()))
        {
            return Err(Error::Conflict("같은 CAM 파일에 서로 다른 파일 역할 또는 이미지 극성이 선언됐습니다."));
        }
        target.insert((*key).to_owned(), values);
        Ok(())
    }
}

/// @brief XNC 문법과 공용 속성의 실제 소스를 읽기 결과의 엔진 해시로 묶는다.
pub(in crate::project) fn xnc_identity() -> Result<Value>
{
    cam_identity("rfad.native-xnc-parser/0.1",include_bytes!("input/xnc.rs"))
}

/// @brief Gerber 해석에 연결된 문법과 실제 속성 소스의 식별자를 고정한다.
pub(in crate::project) fn gerber_identity() -> Result<Value>
{
    cam_identity("rfad.native-gerber-parser/0.1",include_bytes!("input/gerber.rs"))
}

/// @brief Job과 실제 참조 Gerber·XNC에 적용한 세 parser를 하나의 식별자로 묶는다.
pub(in crate::project) fn job_identity() -> Result<Value>
{
    let mut identity = cam_identity("rfad.native-gerber-job-parser/0.1",include_bytes!("input/job.rs"))?;
    let components = json!({"job":identity["source_sha256"],"gerber":gerber_identity()?["source_sha256"],
        "xnc":xnc_identity()?["source_sha256"]});
    identity["source_sha256"] = json!(canonical_hash(&components)?);
    Ok(identity)
}

fn cam_identity(profile: &str, entry: &[u8]) -> Result<Value>
{
    let source = json!({"entry":sha256(entry),
        "attributes":sha256(include_bytes!("input.rs")),"escapes":sha256(include_bytes!("reader.rs"))});
    Ok(json!({"profile_id":profile,"engine":"rust","entry_sha256":source["entry"],
        "source_sha256":canonical_hash(&source)?}))
}

/// @brief 원문 파일명과 XNC 읽기 결과를 고정 parser 보고서로 묶는다.
pub(in crate::project) fn read_xnc_package(name: &str, raw: &[u8], report_limit: usize) -> Result<Value>
{
    Ok(single_file_package(XNC_FORMAT,name,xnc::read(source_text(raw)?,report_limit)?))
}

/// @brief 단독 Gerber의 해석형 객체와 원래 속성을 소유 파일에 연결한다.
pub(in crate::project) fn read_gerber_package(name: &str, raw: &[u8], report_limit: usize) -> Result<Value>
{
    Ok(single_file_package(GERBER_FORMAT,name,read_gerber_data(raw,report_limit)?))
}

/// @brief 제조사 원문에서 단위·확장 명령을 정리한 경우에도 같은 Gerber 객체 해석을 이용한다.
pub(in crate::project) fn read_gerber_data(raw: &[u8], report_limit: usize) -> Result<Value>
{
    gerber::read(source_text(raw)?,report_limit)
}

/// @brief Job의 이름을 선언한 원문 전부와 결합하고 원래 읽기 순서로 보고서를 작성한다.
pub(in crate::project) fn read_job_package(files: &[(&str,&[u8])], report_limit: usize) -> Result<Value>
{
    Ok(file_package(CAM_FORMAT,job::read(files,report_limit)?))
}

fn single_file_package(format: &str, name: &str, data: Value) -> Value
{
    file_package(format,vec![json!({"path":name,"data":data})])
}

fn file_package(format: &str, records: Vec<Value>) -> Value
{
    let losses: Vec<_> = records.iter().flat_map(|record| {
        record["data"]["losses"].as_array().into_iter().flatten().map(|loss| {
            let mut loss = loss.clone();
            loss["path"] = record["path"].clone();
            loss
        })
    }).collect();
    json!({"schema":"rfad.pcb-parse/0.1","format":format,"records":records,
        "mapping":[],"losses":losses,"raw_preservation_required":true,"manufacturing_verified":false,"physics_verified":false})
}

fn source_text(raw: &[u8]) -> Result<&str>
{
    if raw.is_empty() || raw.len() > FILE_LIMIT
    {
        return Err(Error::Resource("CAM 원문 바이트 상한을 벗어났습니다."));
    }
    let text = std::str::from_utf8(raw).map_err(|_| Error::Schema("CAM 원문은 UTF-8이어야 합니다."))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text))
}

fn decimal(value: &str) -> Result<f64>
{
    let error = || Error::Schema("CAM decimal 문법이 유효하지 않습니다.");
    let raw = value.strip_prefix(['+','-']).unwrap_or(value);
    if !raw.bytes().any(|byte| byte.is_ascii_digit()) || !raw.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return Err(error());
    }
    let parsed = value.parse::<f64>().map_err(|_| error())?;
    if !parsed.is_finite() || parsed.abs() > 1e6
    {
        return Err(Error::Resource("CAM 수치가 유한 상한을 벗어났습니다."));
    }
    Ok(parsed)
}

fn attribute_loss(objects: &[Value], attribute: &str, code: &str, message: &str) -> Option<Value>
{
    let missing = objects.iter().filter(|item| item["attributes"][attribute].as_array().is_none_or(Vec::is_empty)).count();
    (missing > 0).then(|| json!({"code":code,"message":message,"affected_objects":missing,"raw_preserved":true}))
}

fn source_id_loss(objects: &[Value]) -> Option<Value>
{
    attribute_loss(objects,"TraceWaveId","cam_source_id_unspecified","원본 객체 ID 태그가 없는 항목은 파일 내 순서로 추적합니다.")
}
