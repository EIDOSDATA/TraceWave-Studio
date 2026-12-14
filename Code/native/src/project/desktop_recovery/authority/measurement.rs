//! @brief 첨부 접수와 구별하도록 명령이 실제로 추가한 측정 색인만 편집 영수증에 연결한다.

use crate::archive::valid_digest;
use crate::project::measurement_history::registry_entry;
use crate::{Error, Result};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 원본 파일을 열지 않고 부모·접수 개정과 명령에서 확인한 등록 정보만 반환한다.
pub(super) fn applied(before: &Value, after: &Value, metadata: &Value, changed: &[Uuid], scopes: &[String]) -> Result<Value>
{
    let (collection, network) = match metadata["operation"].as_str()
    {
        Some("record") => ("records", false),
        Some("import_record") => ("records", true),
        Some("align") => ("alignments", true),
        Some("compare_record") => ("comparisons", false),
        _ => return Err(Error::Integrity("측정 적용 명령의 작업 종류가 다릅니다.")),
    };
    if !scopes.iter().any(|scope| scope == "measurement") || scopes.iter().any(|scope| scope == "network") != network
    {
        return Err(Error::Integrity("측정 적용 종류와 접수한 변경 범위가 다릅니다."));
    }
    let id = serde_json::from_value(metadata["record_id"].clone())
        .map_err(|_| Error::Integrity("측정 적용 명령의 기록 ID가 올바르지 않습니다."))?;
    let row = registry_entry(after, collection, id)?
        .ok_or(Error::Integrity("접수 개정에 해당 측정 기록이 없습니다."))?;
    let artifact = &row["artifact"];
    if !changed.contains(&id) || registry_entry(before, collection, id)?.is_some()
        || artifact != &metadata["record_artifact"] || !artifact["sha256"].as_str().is_some_and(valid_digest)
        || !artifact["bytes"].as_u64().is_some_and(|size| size > 0)
    {
        return Err(Error::Integrity("측정 적용 영수증과 개정에 등록된 기록이 다릅니다."));
    }
    Ok(json!({"operation":metadata["operation"], "id":id, "sha256":artifact["sha256"]}))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 적용 전부터 있던 항목과 다른 색인·원문을 새 측정 적용으로 오인하지 않는다.
    #[test]
    fn measurement_edit_requires_one_new_registered_record() -> Result<()>
    {
        let id = Uuid::new_v4();
        let artifact = json!({"uri":"보존 위치", "bytes":12, "sha256":"3".repeat(64)});
        let before = json!({"extensions": {}});
        let mut after = json!({"extensions":{"rfad.measurement":{
            "schema":"rfad.measurement-registry/0.1", "records":[], "alignments":[], "comparisons":[]
        }}});
        let mut metadata = json!({"record_id":id,"record_artifact":artifact});
        for (operation, collection) in [
            ("record", "records"), ("import_record", "records"), ("align", "alignments"), ("compare_record", "comparisons"),
        ]
        {
            metadata["operation"] = json!(operation);
            let measurement_only = vec!["measurement".to_owned()];
            let with_network = vec!["measurement".to_owned(), "network".to_owned()];
            let (scopes, wrong) = if matches!(operation, "import_record" | "align")
            {
                (&with_network, &measurement_only)
            }
            else
            {
                (&measurement_only, &with_network)
            };
            let row = json!({"id":id,"artifact":artifact});
            after["extensions"]["rfad.measurement"][collection] = json!([row]);
            let result = applied(&before, &after, &metadata, &[id], scopes)?;
            assert_eq!(result["id"], json!(id));
            assert_eq!(result["operation"], operation);
            assert!(result.get("uri").is_none());
            assert!(applied(&before, &after, &metadata, &[id], wrong).is_err());
            assert!(applied(&after, &after, &metadata, &[id], scopes).is_err());
            assert!(applied(&before, &after, &metadata, &[], scopes).is_err());
            let mut different = metadata.clone();
            different["record_artifact"]["sha256"] = json!("4".repeat(64));
            assert!(applied(&before, &after, &different, &[id], scopes).is_err());
            after["extensions"]["rfad.measurement"][collection] = json!([row, row]);
            assert!(applied(&before, &after, &metadata, &[id], scopes).is_err());
            after["extensions"]["rfad.measurement"][collection] = json!([]);
            assert!(applied(&before, &after, &metadata, &[id], scopes).is_err());
        }
        Ok(())
    }
}
