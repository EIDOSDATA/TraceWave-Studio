//! @brief 저장한 급전의 채택 기록과 현재 저장값을 같은 개정에서 대조한다.

use super::{Error, Project, Result, Uuid, Value, rows, uuid};

pub(super) struct Source
{
    pub(super) port: Uuid,
    pub(super) saved: Uuid,
    pub(super) evidence: Result<Vec<Change>>,
}

pub(super) struct Change
{
    pub(super) adopted: Value,
    pub(super) saved: Value,
}

impl Source
{
    /// @brief PCB 채택이 없는 설계는 추가 원문을 조회하지 않는다.
    pub(super) fn read(project: &Project, port: Uuid, saved: Uuid, report: &Value) -> Self
    {
        let evidence = if rows(&report["adoption_evidence"]).is_empty()
        {
            Ok(Vec::new())
        }
        else if saved != project.saved_revision()
        {
            Err(Error::Conflict("표시한 급전의 저장 개정이 변경되었습니다."))
        }
        else
        {
            project.read_revision(saved).and_then(|document| changes(&document, report))
        };
        Self { port, saved, evidence }
    }
}

/// @brief 전체 이름이나 배열 위치 대신 선택 ID와 급전 ID, 필드 경로, 사유까지 대조한다.
pub(super) fn changes(document: &Value, report: &Value) -> Result<Vec<Change>>
{
    let id = uuid(&report["id"]).ok_or(Error::Integrity("채택한 급전 식별자가 없습니다."))?;
    let port = rows(&document["ports"]).iter().find(|item| uuid(&item["id"]) == Some(id))
        .ok_or(Error::Integrity("저장 원문에서 해당 급전을 찾지 못했습니다."))?;
    let source = &document["extensions"]["rfad.pcb-selection"];
    let mut result = Vec::new();
    for entry in rows(&report["adoption_evidence"])
    {
        let selection = uuid(&entry["selection_id"]).ok_or(Error::Integrity("급전 채택 ID가 없습니다."))?;
        let field = entry["field"].as_str().ok_or(Error::Integrity("급전 채택 필드가 없습니다."))?;
        let mut decisions = std::iter::once(source).chain(rows(&source["history"]))
            .filter(|record| uuid(&record["id"]) == Some(selection))
            .flat_map(|record| rows(&record["decisions"]))
            .filter(|decision|
            {
                let target = &decision["target"];
                target["collection"] == "ports" && uuid(&target["id"]) == Some(id) && target["field"] == field
                    && decision["reason"] == entry["reason"] && decision["basis"] == entry["basis"]
                    && decision["evidence_id"] == entry["evidence_id"] && decision["source_pointer"] == entry["pointer"]
            });
        let item = decisions.next().ok_or(Error::Integrity("표시한 채택 근거와 원문이 일치하지 않습니다."))?;
        if decisions.next().is_some()
        {
            return Err(Error::Integrity("같은 채택 기록에 급전 필드가 중복되었습니다."));
        }
        let raw = item["value_json"].as_str().ok_or(Error::Integrity("채택 당시 값이 없습니다."))?;
        let adopted = serde_json::from_str(raw).map_err(|_| Error::Integrity("채택 당시 값의 형식이 다릅니다."))?;
        let saved = field.split('.').try_fold(port, |value, key| value.get(key)).cloned().unwrap_or(Value::Null);
        result.push(Change { adopted, saved });
    }
    Ok(result)
}
