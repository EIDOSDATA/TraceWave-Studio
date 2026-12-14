//! @brief 도착한 편집 사본 안에서만 후보 채택 응답과 해당 개정 및 출처를 대조한다.

use super::{DesktopProjectHeader, Error, Path, Result, State, Uuid, Value, json};
use crate::archive::valid_digest;
use crate::canonical_hash;
use crate::project::network_import::{sweep_quantity_value, sweep_value_text};
use crate::project::{NativeCommand, ReceiptRecord, SelectionReceipt, selection_archive_commands};

#[cfg(test)]
mod tests;

/// @brief 출처의 정규 UUID만 읽고 오류에 보존된 원문을 싣지 않는다.
fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Integrity("후보 채택 기록의 식별자가 올바르지 않습니다."))
}

/// @brief 사본을 게시할 때 함께 저장한 편집 한 건과 요청 해시를 연결한다.
fn registered_edit<'a>(state: &'a State, selection: &SelectionReceipt, revision: Uuid) -> Result<&'a ReceiptRecord>
{
    let mut entries = state.receipts.iter().filter(|(_, edit)| edit.receipt.new_revision == revision);
    let (key, edit) = entries.next().ok_or(Error::Integrity("후보 채택 개정에 해당하는 편집이 없습니다."))?;
    let command = edit.command_id;
    if entries.next().is_some() || state.receipts.values().filter(|entry| entry.command_id == command).count() != 1
        || !matches!(&edit.native_command, Some(NativeCommand::SweepSelection { .. }))
        || edit.history_action.is_some() || edit.public.is_some()
        || *key != Uuid::new_v5(&command, b"sweep-selection-edit")
        || state.project_id != Uuid::new_v5(&command, b"sweep-selection-project")
        || revision != Uuid::new_v5(&command, b"sweep-selection-adopted")
        || edit.receipt.project_id != state.project_id || !valid_digest(&edit.request_hash)
        || edit.request_hash != selection.delivery.digest
        || selection.delivery.response["revision_hash"] != edit.receipt.revision_hash
    {
        return Err(Error::Integrity("후보 채택 응답과 사본에 등록된 편집의 소유자 또는 해시가 다릅니다."));
    }
    Ok(edit)
}

/// @brief 채택 시점의 원본 최신 개정과 연구의 기준 개정은 다를 수 있다. 연구 기록과 스냅샷에 함께 남은 값만 반환한다.
fn source_revision(record: &Value, response: &Value, command: Uuid, source: Uuid) -> Result<Uuid>
{
    let revision = identity(&record["source_revision_id"])?;
    let mut unsealed = record.clone();
    let hash = unsealed.as_object_mut().and_then(|fields| fields.remove("record_hash"))
        .ok_or(Error::Integrity("후보 채택 출처의 기록 해시가 없습니다."))?;
    if hash != canonical_hash(&unsealed)? || record["id"] != json!(command)
        || record["scope"] != "editing_copy_only" || record["source_project_id"] != json!(source)
        || record["snapshot"]["project_id"] != json!(source) || record["snapshot"]["revision_id"] != json!(revision)
        || record["study_id"] != response["study_id"] || record["index"] != response["index"]
        || record["source_pin"] != response["source_pin"] || crate::protocol::result_pin_input(&record["source_pin"]).is_err()
    {
        return Err(Error::Integrity("후보 채택 출처의 봉인 기록과 응답이 다릅니다."));
    }
    Ok(revision)
}

/// @brief 재사용한 계산은 선택 순번보다 앞설 수 있으며 미기록은 선택 순번으로 채우지 않는다.
fn calculated_ordinal(record: &Value, index: u64) -> Result<Option<u64>>
{
    let value = &record["calculated_ordinal"];
    if value.is_null()
    {
        return Ok(None);
    }
    let ordinal = value.as_u64().filter(|number| *number <= index && *number < 128)
        .ok_or(Error::Integrity("후보 채택 출처의 실제 계산 순번이 올바르지 않습니다."))?;
    Ok(Some(ordinal))
}

/// @brief 두 개정과 대조한 수량만 채택 화면의 단위로 맞춘다. 원래 이름과 값은 변경하지 않는다.
fn value_labels(before: &Value, record: &Value) -> Result<Vec<Value>>
{
    let rows = record["values"].as_array().ok_or(Error::Integrity("채택 수량의 목록이 없습니다."))?;
    let mut values = Vec::with_capacity(rows.len());
    for row in rows
    {
        let id = identity(&row["id"])?;
        let label = before["parameters"][id.to_string()]["name"].as_str().filter(|name| !name.trim().is_empty())
            .ok_or(Error::Integrity("채택 수량의 이름이 없습니다."))?;
        let after = &row["after"];
        let dimension = after["dimension"].as_str().ok_or(Error::Integrity("채택 수량의 차원이 없습니다."))?;
        let unit = after["display_unit"].as_str().ok_or(Error::Integrity("채택 수량의 표시 단위가 없습니다."))?;
        let mut display = sweep_quantity_value(&row["before"], dimension)
            .map_err(|_| Error::Integrity("채택 전 수량의 단위 또는 출처가 올바르지 않습니다."))?;
        if !after["value_si"].is_number()
        {
            return Err(Error::Integrity("채택된 수량에 유효한 값이 없습니다."));
        }
        display["display_unit"] = json!(unit);
        let before_text = if display["value_si"].is_null()
        {
            "미정".to_owned()
        }
        else
        {
            format!("{} {unit}", sweep_value_text(&display)?)
        };
        let after_text = format!("{} {unit}", sweep_value_text(after)?);
        values.push(json!({"label": label, "before_display": before_text, "after_display": after_text}));
    }
    Ok(values)
}

/// @brief 원본 경로를 열거나 새 사본을 게시하지 않고 요청에 해당하는 사본의 등록 사실만 확인한다.
pub(super) fn report(path: &Path, header: &DesktopProjectHeader, state: &State, key: Uuid) -> Result<Value>
{
    let selection = state.selection_receipts.get(&key)
        .ok_or(Error::Integrity("후보 채택 응답이 등록되지 않았습니다."))?;
    let response = &selection.delivery.response;
    let source = selection.source_project;
    let revision = identity(&response["revision_id"])?;
    let study = identity(&response["study_id"])?;
    let index = response["index"].as_u64().filter(|index| *index < 128)
        .ok_or(Error::Integrity("후보 채택 순번이 올바르지 않습니다."))?;
    if state.selection_receipts.len() != 1 || source == header.project_id || response["source_project_id"] != json!(source)
        || response["new_project_id"] != json!(header.project_id) || response["scope"] != "editing_copy_only"
        || identity(&response["source_revision_id"]).is_err()
    {
        return Err(Error::Integrity("원본과 편집 사본을 구분할 수 없는 후보 채택 응답입니다."));
    }
    let edit = registered_edit(state, selection, revision)?;
    let command = edit.command_id;
    let input = Uuid::new_v5(&command, b"sweep-selection-baseline");
    if [input, revision].iter().any(|id| state.quarantined_revisions.contains(id))
    {
        return Err(Error::Integrity("격리된 사본 개정을 후보 채택 근거로 사용할 수 없습니다."));
    }
    let before = header.read_document(path, input)?;
    let after = header.read_document(path, revision)?;
    if before["parent_revision_ids"] != json!([]) || after["parent_revision_ids"] != json!([input])
        || !before["extensions"].is_object() || !after["extensions"].is_object()
        || canonical_hash(&after)? != edit.receipt.revision_hash
    {
        return Err(Error::Integrity("편집 사본의 기준 개정과 채택 개정 또는 정규 해시가 다릅니다."));
    }
    let (forward, _) = selection_archive_commands(&before, &after)
        .map_err(|_| Error::Integrity("보존된 채택 수량과 두 개정의 설계가 일치하지 않습니다."))?;
    let changes = forward["payload"]["parameters"].as_array()
        .ok_or(Error::Integrity("후보 채택 수량의 변경 기록이 없습니다."))?;
    if changes.len() != edit.receipt.changed_ids.len()
        || changes.iter().zip(&edit.receipt.changed_ids).any(|(row, id)| row["id"] != json!(id))
    {
        return Err(Error::Integrity("후보 채택 수량과 편집 영수증의 변경 대상이 다릅니다."));
    }
    let record = after["extensions"]["rfad.sweep-selection"]["records"].as_array().and_then(|rows| rows.last())
        .ok_or(Error::Integrity("편집 사본의 후보 채택 출처가 없습니다."))?;
    let original = source_revision(record, response, command, source)?;
    let ordinal = calculated_ordinal(record, index)?;
    let values = value_labels(&before, record)?;
    Ok(json!({
        "kind": "selection", "id": command, "input": input, "revision": revision, "canonical": edit.receipt.revision_hash,
        "source_project": source, "source_revision": original, "study": study, "index": index,
        "calculated_ordinal": ordinal, "changes": changes.len(), "values": values, "record_hash": record["record_hash"],
    }))
}
