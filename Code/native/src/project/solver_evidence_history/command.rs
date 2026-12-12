//! @brief 도체 변경을 만든 명령과 취소·다시 실행의 원래 명령을 개정별로 연결한다.

use super::{CommandLink, Direction, NativeCommand};
use crate::project::{ReceiptRecord, template};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

impl CommandLink<'_>
{
    /// @brief 보존한 명령과 현재 영수증에서 같은 방식으로 명령 ID를 읽는다.
    fn id(&self) -> Uuid
    {
        match self
        {
            Self::Original {id, ..} => *id,
            Self::Live(record) => record.command_id,
        }
    }

    /// @brief 취소는 역명령을, 원래 편집과 다시 실행은 정방향 명령을 따른다.
    fn kind(&self, inverse: bool) -> Value
    {
        match self
        {
            Self::Original {record, ..} =>
            {
                let key = if inverse
                {
                    "inverse_command"
                }
                else
                {
                    "command"
                };
                operation_kind(&record[key])
            }
            Self::Live(record) => native_kind(record, inverse),
        }
    }
}

/// @brief 대상 명령 ID가 없던 저장본도 대상 개정에서 유일하게 확인한 명령만 표시한다.
pub(super) fn fields(
    link: Option<&CommandLink<'_>>,
    by_revision: &BTreeMap<Uuid, CommandLink<'_>>,
) -> Result<(Value, Value, Value)>
{
    let Some(link) = link else
    {
        return Ok((Value::Null, Value::Null, Value::Null));
    };
    let id = json!(link.id());
    let record = match link
    {
        CommandLink::Original {record, ..} =>
        {
            return Ok((id, link.kind(false), record["history_action"].clone()));
        }
        CommandLink::Live(record) => record,
    };
    let Some(action) = &record.history_action else
    {
        return Ok((id, link.kind(false), Value::Null));
    };
    let target = by_revision.get(&action.target_revision);
    if let Some(declared) = action.target_command
    {
        let conflict = match target
        {
            Some(target) => target.id() != declared,
            None => by_revision.values().any(|known| known.id() == declared),
        };
        if conflict
        {
            return Err(Error::Integrity("취소 또는 다시 실행의 대상 개정과 원래 명령이 다릅니다."));
        }
    }
    let target_id = target.map(CommandLink::id).or(action.target_command);
    let inverse = matches!(action.direction, Direction::Undo);
    let kind = target.map_or(Value::Null, |target| target.kind(inverse));
    Ok((id, kind, json!({"direction":action.direction, "target_command_id":target_id})))
}

/// @brief PCB 편집 재생 기록에서는 내부의 실제 편집 종류를 반환한다.
fn operation_kind(command: &Value) -> Value
{
    if command["type"] == "pcb.features.replay"
    {
        return command["payload"]["command"]["type"].clone();
    }
    command["type"].clone()
}

/// @brief 직접 도체 이동과 원본 명령이 있는 편집의 작업 종류를 구분한다.
fn native_kind(record: &ReceiptRecord, inverse: bool) -> Value
{
    match &record.native_command
    {
        Some(NativeCommand::Design {forward, inverse:back, ..}
            | NativeCommand::Parameter {forward, inverse:back, ..}
            | NativeCommand::PcbFeatures {forward, inverse:back, ..}
            | NativeCommand::Precision {forward, inverse:back, ..}
            | NativeCommand::TargetEditor {forward, inverse:back, ..}) =>
        {
            if inverse
            {
                operation_kind(back)
            }
            else
            {
                operation_kind(forward)
            }
        }
        Some(NativeCommand::Template {..}) => json!(template::ARCHIVE_COMMAND),
        Some(NativeCommand::PcbImport {..}) => json!("pcb.features.replace"),
        Some(NativeCommand::PcbSelection) => json!("pcb_stackup.apply"),
        None => json!("geometry.set"),
        _ => Value::Null,
    }
}
