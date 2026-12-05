//! @brief PCB 가져오기 전후의 고정 레코드를 공개 편집 및 역명령으로 비교한다.

use super::*;

const MAX_PATCH_BYTES: usize = 256*1024;
const MAX_CHANGES: usize = 256;
const PCB_KEYS: &[&str] = &["apertures","artwork_layers","footprints","holes","imports","keepouts"];
const COLLECTIONS: &[&str] = &[
    "board.cutouts","connections","geometry","pcb.apertures","pcb.artwork_layers",
    "pcb.footprints","pcb.holes","pcb.imports","pcb.keepouts","ports","stackup",
];

pub(in crate::project) struct Patch
{
    pub payload: Value,
    pub changed_ids: Vec<Uuid>,
}

/// @brief 기존 문서에 PCB 목록이 없었던 경우를 비어 있는 조회와 구분한다.
pub(in crate::project) fn empty_pcb() -> Value
{
    let mut result = json!({"schema":"rfad.pcb/0.1"});
    for key in PCB_KEYS
    {
        result[*key] = json!([]);
    }
    result
}

/// @brief 하나의 개정에서 실제 달라진 레코드와 당시 컨테이너 상태를 해시로 묶는다.
pub(in crate::project) fn build(before: &Value, after: &Value, operation: &str, reason: &str) -> Result<Patch>
{
    let mut changes = Vec::new();
    let mut changed_ids = BTreeSet::new();
    for collection in COLLECTIONS
    {
        let old = indexed(before,collection)?;
        let new = indexed(after,collection)?;
        let ids: BTreeSet<_> = old.keys().chain(new.keys()).copied().collect();
        for id in ids
        {
            let previous = old.get(&id).copied();
            let candidate = new.get(&id).copied();
            if previous == candidate
            {
                continue;
            }
            if changes.len() == MAX_CHANGES
            {
                return Err(Error::Resource("PCB 변경 레코드가 256개 상한을 초과했습니다."));
            }
            changes.push(json!({"collection":collection,"id":id,"expected":{"present":previous.is_some(),"value":previous},
                "replacement":{"present":candidate.is_some(),"value":candidate}}));
            changed_ids.insert(id);
        }
    }
    if changes.is_empty()
    {
        return Err(Error::Unsupported("편집 모델로 대응한 원본 객체가 없습니다."));
    }
    let mut payload = json!({"schema":"rfad.pcb-command/0.1","operation":operation,"reason":reason,
        "container_presence":{"expected":presence(before),"replacement":presence(after)},"changes":changes});
    let hash = canonical_hash(&payload)?;
    payload["provenance"] = json!({"patch_hash":hash});
    if canonical_bytes(&payload)?.len() > MAX_PATCH_BYTES
    {
        return Err(Error::Resource("PCB 변경 명령의 256 KiB 상한을 초과했습니다."));
    }
    Ok(Patch {payload,changed_ids:changed_ids.into_iter().collect()})
}

fn presence(document: &Value) -> Value
{
    json!({"pcb":document.get("pcb").is_some(),"board_cutouts":document["board"].get("cutouts").is_some()})
}

fn indexed<'a>(document: &'a Value, path: &str) -> Result<BTreeMap<Uuid,&'a Value>>
{
    let value = if let Some((section,key)) = path.split_once('.')
    {
        document[section].get(key)
    }
    else
    {
        document.get(path)
    };
    let mut rows = BTreeMap::new();
    if let Some(value) = value
    {
        let records = value.as_array().ok_or(Error::Schema("PCB 교체 레코드는 목록이어야 합니다."))?;
        for record in records
        {
            let id = record["id"].as_str().and_then(|id| Uuid::parse_str(id).ok())
                .ok_or(Error::Schema("PCB 교체 레코드의 UUID가 필요합니다."))?;
            if rows.insert(id,record).is_some()
            {
                return Err(Error::Conflict("PCB 교체 목록에 같은 객체 UUID가 두 개 있습니다."));
            }
        }
    }
    Ok(rows)
}
