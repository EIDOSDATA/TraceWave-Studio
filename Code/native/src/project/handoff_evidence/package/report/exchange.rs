//! @brief 인계 표에서 같은 파일의 발행과 재검수 작업을 구별한다.

use super::{Job, Project, Uuid, Value};
use crate::project::export_registry::operation;
use std::collections::BTreeMap;

/// @brief 요청 식별자와 별개인 완료 작업 식별자로 같은 프로젝트 안에서만 원본을 찾는다.
pub(super) struct Outputs<'a>(BTreeMap<Uuid, &'a Job>);

impl<'a> Outputs<'a>
{
    /// @brief 표시 이름을 계산할 때마다 전체 작업을 순회하지 않도록 한번만 색인한다.
    pub(super) fn new(project: &'a Project) -> Self
    {
        Self(project.state.jobs.values().filter(|job| job.state() == "completed").map(|job| (job.id, job)).collect())
    }

    /// @brief 재검수의 출처를 확인할 수 없는 경우 다른 발행의 이름을 가져오지 않는다.
    pub(super) fn label(&self, row: &Value) -> Option<String>
    {
        if row["kind"] != "output"
        {
            return None;
        }
        let id = Uuid::parse_str(row["id"].as_str()?).ok()?;
        let job = *self.0.get(&id)?;
        let (method, format, profile, original) = operation(job)?;
        let result = result_of(job)?;
        if method == "export.verify"
        {
            let unknown = format!("재검수 · 작업 {id} · 원본 미확인");
            let Some(source) = original.and_then(|key| self.0.get(&key).copied()) else
            {
                return Some(unknown);
            };
            let Some(("export.build", kind, producer, None)) = operation(source) else
            {
                return Some(unknown);
            };
            let Some(origin) = result_of(source) else
            {
                return Some(unknown);
            };
            if producer != profile || result["original_job_id"] != serde_json::json!(source.id) || !linked(origin, result)
            {
                return Some(unknown);
            }
            let name = output_name(kind, origin);
            return Some(format!("{name} 재검수 · 작업 {id} · 원 발행 {}", source.id));
        }
        if method == "export.build"
        {
            return Some(format!("{} 발행 · 작업 {id}", output_name(format, result)));
        }
        None
    }
}

/// @brief 최종 완료 사건에 남은 작업 결과만 읽는다.
fn result_of(job: &Job) -> Option<&Value>
{
    job.events.last()?.get("operation_result")
}

/// @brief 다른 프로젝트나 다른 개정의 동명 파일을 원본으로 표시하지 않는다.
fn linked(origin: &Value, result: &Value) -> bool
{
    let Some(hash) = result["source_manifest_sha256"].as_str().filter(|value| crate::archive::valid_digest(value)) else
    {
        return false;
    };
    origin["snapshot"].is_object() && origin["snapshot"] == result["snapshot"]
        && origin["artifacts"].as_array().is_some_and(|items|
        {
            items.iter().any(|file| file["role"] == "manifest" && file["sha256"] == hash)
        })
}

/// @brief 포맷과 실제 출력의 파일명만 사용하며 저장 폴더와 검수 보고서 경로는 노출하지 않는다.
fn output_name(format: &str, result: &Value) -> String
{
    let kind = format.to_ascii_uppercase();
    let file = result["artifacts"].as_array().into_iter().flatten().find(|item|
    {
        matches!(item["role"].as_str(), Some("drawing" | "step" | "pcb_geometry" | "job"))
    });
    let name = file.and_then(|item| item["uri"].as_str()).and_then(|uri| uri.rsplit('/').next());
    match name
    {
        Some(value) if !value.is_empty() => format!("{kind} · {value}"),
        _ => kind,
    }
}

#[cfg(test)]
mod tests
{
    use super::linked;
    use serde_json::json;

    /// @brief 파일 이름이 같더라도 스냅샷이나 원 발행 해시가 다르면 연결하지 않는다.
    #[test]
    fn original_snapshot_and_manifest_are_both_required()
    {
        let digest = "a".repeat(64);
        let origin = json!({"snapshot":{"snapshot_id":"a"}, "artifacts":[{"role":"manifest","sha256":digest}]});
        let mut result = json!({"snapshot":origin["snapshot"],"source_manifest_sha256":digest});
        assert!(linked(&origin, &result));
        result["snapshot"]["snapshot_id"] = json!("b");
        assert!(!linked(&origin, &result));
        result["snapshot"] = origin["snapshot"].clone();
        result["source_manifest_sha256"] = json!("b".repeat(64));
        assert!(!linked(&origin, &result));
    }
}
