//! @brief ZIP 안에서 설치 조건이 있는 개정과 명령이 같은 변경을 나타내는지 검증한다.

use super::*;

/// @brief 조건 명령이 없는 최초 개정도 시나리오 참조와 입력 단위를 검사한다.
pub(super) fn hash(document: &Value) -> Result<Option<String>>
{
    let Some(extension) = document["extensions"].get(conditions::EXTENSION) else
    {
        return Ok(None);
    };
    crate::physical_setup::model(document)?;
    canonical_hash(extension).map(Some)
}

/// @brief 명령 유형을 바꿔도 설치 조건의 변경을 빠뜨리지 않도록 봉인한 두 개정을 검사한다.
pub(super) fn verify_commands(archive: &mut Archive, index: &Index, revisions: &BTreeMap<Uuid, RevisionMeta>) -> Result<()>
{
    let mut checked = BTreeSet::new();
    let mut load = |id: Uuid| -> Result<Value>
    {
        let path = format!("workspace/{}", index.project.revisions[&id].uri);
        canonical_object(&member_bytes(archive, &path, 24 * MIB)?)
    };
    for (command_id, entry) in &index.commands
    {
        let old: Uuid = serde_json::from_value(entry["old_revision"].clone())?;
        let new: Uuid = serde_json::from_value(entry["new_revision"].clone())?;
        let changed = revisions[&old].installation_hash != revisions[&new].installation_hash;
        let forward = entry["command"]["type"] == conditions::archive::COMMAND;
        let inverse = entry["inverse_command"]["type"] == conditions::archive::COMMAND;
        if changed != forward || changed != inverse
        {
            return Err(Error::Integrity("설치 조건의 변경과 보존 명령 유형이 다릅니다."));
        }
        if changed
        {
            if revisions[&new].parents != [old] || !checked.insert(new)
            {
                return Err(Error::Integrity("설치 조건의 상위 개정이 다르거나 보존 명령이 중복됐습니다."));
            }
            conditions::archive::verify(&load(old)?, &load(new)?, *command_id, entry)?;
        }
    }
    Ok(())
}
