//! @brief 보존 ZIP에서 복원한 원문의 재접수는 당시 측정 기록에 포함된 첨부 설명을 사용한다.

use super::*;
use crate::canonical_bytes;
use crate::project::measurement_history::registry_entry;
use crate::project::measurement_record::RECORD_LIMIT;

/// @brief 원래 게시 명령·생성 개정·봉인된 기록의 대조를 통과한 첨부 설명만 반환한다.
pub(super) fn descriptor(root: &Path, owner: &str, header: &DesktopProjectHeader, state: &State, id: Uuid) -> Result<Value>
{
    let mut found = None;
    let identity = json!(id);
    let published = crate::archive::original_measurement_publications(root, header.project_id)?;
    for (record_id, (revision, artifact, collection)) in published
    {
        if collection != "records"
        {
            continue;
        }
        if state.quarantined_revisions.contains(&revision)
        {
            return Err(Error::Integrity("격리한 측정 개정에서 첨부를 확인할 수 없습니다."));
        }
        let document = header.read_document(root, revision)?;
        let entry = registry_entry(&document, collection, record_id)?.filter(|entry| entry["artifact"] == artifact)
            .ok_or(Error::Integrity("복원한 측정 명령과 생성 개정의 원문 참조가 다릅니다."))?;
        let folder = format!("{owner}/measurement/{record_id}");
        let bytes = match source(root, &folder, "record.json", &artifact, RECORD_LIMIT)
        {
            Ok(bytes) => bytes,
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let stored = crate::protocol::unique_json(&bytes)
            .map_err(|_| Error::Integrity("복원한 측정 원문의 JSON 형식이 올바르지 않습니다."))?;
        if canonical_bytes(&stored)? != bytes
        {
            return Err(Error::Integrity("복원된 측정 기록이 정규 원문과 다릅니다."));
        }
        let record = &stored["record"];
        if stored["schema"] != "rfad.measurement-document/0.1" || record["schema"] != "rfad.measurement-record/0.1"
            || !stored["input"].is_object() || !record["extra"].is_object()
            || !matches!(record["data_class"].as_str(), Some("measurement" | "synthetic_fixture" | "unknown"))
            || ["id", "name", "previous_record_id"].iter().any(|key| record[*key] != entry[*key])
        {
            return Err(Error::Integrity("복원된 측정 기록과 생성 개정의 색인이 다릅니다."));
        }
        let items = record["attachments"].as_array().filter(|items| items.len() <= 16)
            .ok_or(Error::Integrity("복원한 측정 첨부의 목록이 올바르지 않습니다."))?;
        for item in items.iter().filter(|item| item["id"] == identity)
        {
            if found.as_ref().is_some_and(|previous| previous != item)
            {
                return Err(Error::Integrity("복원된 기록에서 같은 첨부의 등록 설명이 다릅니다."));
            }
            found = Some(item.clone());
        }
    }
    found.ok_or(Error::Integrity("측정 첨부의 등록 설명이 없습니다."))
}
