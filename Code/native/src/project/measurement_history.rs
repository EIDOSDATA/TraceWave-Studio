//! @brief 측정 정렬과 비교 보고서를 최초 생성 개정의 봉인 파일에서 읽는다.

#[cfg(test)]
mod tests;

use super::*;

pub(crate) const MEASUREMENT_PROFILE: &str = "rfad.measurement-workspace/0.1";
pub(super) const REGISTRY: &str = "rfad.measurement";
pub(super) const RESPONSE_LIMIT: usize = 256 * 1024;
const ALIGNMENT_FIELDS: &[&str] = &["draft_time_utc", "input", "normalized_specification", "dataset_id",
    "dataset", "execution", "host_source", "original_record", "uncertainty_propagation"];
const COMPARISON_FIELDS: &[&str] = &["draft_time_utc", "input", "source_revision", "executions", "host_source"];

#[derive(Clone, Copy)]
enum Collection
{
    Alignments,
    Comparisons,
}

impl Collection
{
    fn key(self) -> &'static str
    {
        match self
        {
            Self::Alignments => "alignments",
            Self::Comparisons => "comparisons",
        }
    }

    fn storage(self) -> (&'static str, u64)
    {
        match self
        {
            Self::Alignments => ("rfad.measurement-alignment-record/0.1", 256 * 1024),
            Self::Comparisons => ("rfad.measurement-comparison-record/0.1", 1024 * 1024),
        }
    }

    fn summary_keys(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Alignments => ALIGNMENT_FIELDS,
            Self::Comparisons => COMPARISON_FIELDS,
        }
    }
}

impl Project
{
    /// @brief 명시 개정의 색인과 원래 게시 명령을 검증한 뒤 봉인된 보고서만 읽는다.
    pub fn read_measurement_history(&self, revision: Uuid, id: Uuid, digest: &str, input: &Value) -> Result<Value>
    {
        let offset = input["offset"].as_u64().and_then(|value| usize::try_from(value).ok())
            .ok_or(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."))?;
        let limit = input["limit"].as_u64().filter(|value| (1..=201).contains(value))
            .ok_or(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."))? as usize;
        let collection = match input["collection"].as_str()
        {
            Some("alignments") => Collection::Alignments,
            Some("comparisons") => Collection::Comparisons,
            _ => return Err(Error::Schema("지원하지 않는 측정 이력 조회입니다.")),
        };
        let section = input["section"].as_str().filter(|value| matches!(*value, "summary" | "points" | "conditions" | "lineage"))
            .ok_or(Error::Schema("지원하지 않는 측정 이력 조회입니다."))?;
        let (schema, maximum) = collection.storage();
        let (original, entry) = self.measurement_entry(revision, id, digest, collection.key())?;
        let report = self.measurement_artifact_json(&entry["artifact"], maximum)?;
        if report["schema"] != schema || report["id"] != entry["id"] || report["name"] != entry["name"]
        {
            return Err(Error::Integrity("측정 이력의 내용과 색인이 다릅니다."));
        }
        let result = json!({"profile":MEASUREMENT_PROFILE,"project_id":self.id(),
            "record_ref":{"id":id,"sha256":digest,"revision_id":original},"collection":collection.key(),
            "section":section,"name":report["name"],"physics_validated":false});
        let result = if section == "summary"
        {
            summary(result, &report, collection, original)?
        }
        else
        {
            history_page(result, &report, collection, section, offset, limit)?
        };
        if canonical_bytes(&result)?.len() > RESPONSE_LIMIT
        {
            return Err(Error::Resource("측정 응답이 256 KiB를 초과했습니다. 작은 페이지로 조회하십시오."));
        }
        Ok(result)
    }

    /// @brief 요청 개정과 원래 게시 개정에서 같은 등록 파일의 참조를 확인한다.
    pub(super) fn measurement_entry(&self, revision: Uuid, id: Uuid, digest: &str, collection: &str) -> Result<(Uuid, Value)>
    {
        let document = self.measurement_revision(revision)?;
        let missing = if collection == "records"
        {
            Error::MissingArtifact("선택한 개정에 측정 기록이 없습니다.")
        }
        else
        {
            Error::Integrity("선택한 측정 이력의 개정 또는 hash가 다릅니다.")
        };
        let entry = registry_entry(&document, collection, id)?.ok_or(missing)?;
        if entry["artifact"]["sha256"].as_str() != Some(digest)
        {
            return Err(Error::Integrity("측정 기록의 고정 hash가 다릅니다."));
        }
        let (_, original, _) = super::measurement_context::published_entry(&self.measurement_publications()?, entry, collection)?;
        let initial = self.measurement_revision(original)?;
        if registry_entry(&initial, collection, id)? != Some(entry)
        {
            return Err(Error::Integrity("측정 기록의 생성 개정에 같은 원문 참조가 없습니다."));
        }
        Ok((original, entry.clone()))
    }

    /// @brief 소유 프로젝트의 저장 경계에서 형식과 해시가 일치하는 원문만 읽는다.
    pub(super) fn measurement_artifact(&self, reference: &Value, maximum: u64) -> Result<Vec<u8>>
    {
        let prefix = format!("{}/", self.api_path()?);
        if reference["uri"].as_str().is_none_or(|uri| !uri.starts_with(&prefix))
        {
            return Err(Error::Integrity("측정 원문이 현재 프로젝트 저장 영역에 속하지 않습니다."));
        }
        self.read_artifact_reference(reference, maximum).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound => Error::MissingArtifact("봉인한 측정 원문이 없습니다."),
            error => error,
        })
    }

    pub(super) fn measurement_artifact_json(&self, reference: &Value, maximum: u64) -> Result<Value>
    {
        let bytes = self.measurement_artifact(reference, maximum)?;
        let value = crate::protocol::unique_json(&bytes).map_err(|_| Error::Integrity("봉인한 측정 JSON을 읽을 수 없습니다."))?;
        if canonical_bytes(&value)? != bytes
        {
            return Err(Error::Integrity("봉인한 측정 자료의 정규 바이트가 다릅니다."));
        }
        Ok(value)
    }

    pub(super) fn measurement_revision(&self, id: Uuid) -> Result<Value>
    {
        self.revision(id).map_err(|_| Error::MissingArtifact("보존된 결과 개정을 찾을 수 없습니다."))?;
        self.read_revision(id).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound =>
                Error::MissingArtifact("보존된 결과 개정 파일을 찾을 수 없습니다."),
            error => error,
        })
    }
}

pub(super) fn registry_entry<'a>(document: &'a Value, collection: &str, id: Uuid) -> Result<Option<&'a Value>>
{
    let rows = registry_rows(document, collection)?;
    let key = id.to_string();
    let mut matches = rows.iter().filter(|entry| entry["id"] == key);
    let entry = matches.next();
    if matches.next().is_some()
    {
        return Err(Error::Integrity("측정 이력의 색인 ID가 중복됩니다."));
    }
    Ok(entry)
}

pub(super) fn registry_rows<'a>(document: &'a Value, collection: &str) -> Result<&'a [Value]>
{
    let Some(registry) = document["extensions"].get(REGISTRY) else
    {
        return Ok(&[]);
    };
    if registry["schema"] != "rfad.measurement-registry/0.1"
    {
        return Err(Error::Version("지원하지 않는 측정 색인 버전입니다."));
    }
    registry[collection].as_array().filter(|rows| rows.len() <= 32)
        .map(Vec::as_slice).ok_or(Error::Integrity("측정 이력 색인의 형식이 다릅니다."))
}

fn summary(mut payload: Value, report: &Value, collection: Collection, revision: Uuid) -> Result<Value>
{
    for &key in collection.summary_keys()
    {
        payload[key] = report.get(key).ok_or(Error::Integrity("봉인한 측정 이력의 요약 필드가 없습니다."))?.clone();
    }
    match collection
    {
        Collection::Alignments =>
        {
            payload["source"] = json!({"kind":"network","dataset_id":report["dataset_id"],"revision_id":revision,"snapshot_id":null});
        }
        Collection::Comparisons =>
        {
            let mut comparison = report["comparison"].as_object().ok_or(Error::Integrity("봉인한 비교 보고서가 없습니다."))?.clone();
            comparison.remove("points");
            comparison.remove("condition_differences");
            payload["comparison"] = Value::Object(comparison);
        }
    }
    Ok(payload)
}

fn history_page(mut payload: Value, report: &Value, collection: Collection, section: &str, offset: usize, limit: usize) -> Result<Value>
{
    let lineage;
    let rows: &[Value] = match (collection, section)
    {
        (Collection::Alignments, "lineage") =>
        {
            lineage = lineage_rows(report)?;
            &lineage
        }
        (Collection::Comparisons, "points") => report_array(&report["comparison"]["points"])?,
        (Collection::Comparisons, "conditions") => report_array(&report["comparison"]["condition_differences"])?,
        _ => return Err(Error::Unsupported("해당 측정 이력에는 요청한 부분이 없습니다.")),
    };
    if offset > rows.len()
    {
        return Err(Error::Schema("측정 이력의 시작 순번이 범위를 벗어났습니다."));
    }
    let limit = if section == "conditions" {limit.min(32)} else {limit};
    let end = (offset + limit).min(rows.len());
    payload["items"] = json!(&rows[offset..end]);
    payload["offset"] = json!(offset);
    payload["total"] = json!(rows.len());
    payload["next_offset"] = json!((end < rows.len()).then_some(end));
    Ok(payload)
}

/// @brief 이미 저장된 보간 순번과 가중치를 순서대로 표시한다.
fn lineage_rows(report: &Value) -> Result<Vec<Value>>
{
    let operations = report_array(&report["normalized_specification"]["operations"])?;
    let lineage = report_array(&report["lineage"])?;
    if operations.len() != lineage.len() || !(1..=3).contains(&operations.len())
    {
        return Err(Error::Integrity("측정 정렬 연산과 저장된 계보 수가 다릅니다."));
    }
    let mut rows = Vec::new();
    for (index, (operation, recorded)) in operations.iter().zip(lineage).enumerate()
    {
        let index = index + 1;
        match operation["kind"].as_str()
        {
            Some("linear_ri") =>
            {
                let axis = report_array(&operation["frequency_hz"])?;
                let samples = report_array(&recorded["samples"])?;
                if axis.len() != samples.len() || !(1..=1001).contains(&axis.len())
                {
                    return Err(Error::Integrity("측정 정렬의 저장 주파수와 보간 계보 수가 다릅니다."));
                }
                for (frequency, sample) in axis.iter().zip(samples)
                {
                    let [left, right, weight] = report_array(sample)? else
                    {
                        return Err(Error::Integrity("저장 보간 표본의 원본 순번과 가중치가 다릅니다."));
                    };
                    rows.push(json!({"operation":index,"frequency_hz":frequency,"source_indices":[left,right],"weight":weight,
                        "kind":if left == right {"정확 원문"} else {"선형 RI 보간"},
                        "reason":"보존된 원래 표본 순번과 오른쪽 표본 가중치입니다."}));
                }
            }
            Some("permute_ports") => rows.push(json!({"operation":index,"source_indices":operation["order"],"kind":"포트 순열",
                "reason":"같은 표본에서 양쪽 행렬 축과 포트 조건을 재배열했습니다."})),
            Some("renormalize") => rows.push(json!({"operation":index,"kind":"Z0 재정규화",
                "reason":"명시 기준 임피던스로 변환한 표본의 실제 입력은 원문과 적용 범위에 보존합니다."})),
            _ => return Err(Error::Integrity("보존한 측정 정렬 연산을 읽을 수 없습니다.")),
        }
    }
    Ok(rows)
}

fn report_array(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Integrity("봉인한 측정 보고서의 배열 형식이 다릅니다."))
}
