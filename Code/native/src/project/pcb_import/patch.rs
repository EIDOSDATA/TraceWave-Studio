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

/// @brief 저장한 PCB 레코드 변경을 다시 읽을 때 당시 존재 상태와 실제 역방향을 검증한다.
pub(in crate::project) fn apply(before: &Value, value: &Value) -> Result<Value>
{
    let operation = value["operation"].as_str().ok_or(Error::Integrity("PCB 변경 원문의 작업이 없습니다."))?;
    let reason = value["reason"].as_str().ok_or(Error::Integrity("PCB 변경 원문의 사유가 없습니다."))?;
    let changes = value["changes"].as_array().filter(|changes| (1..=MAX_CHANGES).contains(&changes.len()))
        .ok_or(Error::Resource("PCB 변경 원본의 보존 개수 상한을 초과했습니다."))?;
    let containers = &value["container_presence"];
    if containers["expected"] != presence(before)
    {
        return Err(Error::Integrity("PCB 변경의 원래 컨테이너 존재 상태가 다릅니다."));
    }
    let mut after = before.clone();
    for copy in changes
    {
        let name = copy["collection"].as_str().filter(|path| COLLECTIONS.contains(path))
            .ok_or(Error::Schema("PCB 변경 원문의 목록이 다릅니다."))?;
        let id: Uuid = serde_json::from_value(copy["id"].clone())?;
        let original = indexed(before,name)?;
        let current = original.get(&id);
        if copy["expected"] != json!({"present":current.is_some(),"value":current})
        {
            return Err(Error::Integrity("PCB 변경에 연결한 예상 원문이 다릅니다."));
        }
        let records = if let Some((parent,list)) = name.split_once('.')
        {
            if parent == "pcb" && after.get("pcb").is_none()
            {
                after["pcb"] = empty_pcb();
            }
            else if parent == "board" && after["board"].get("cutouts").is_none()
            {
                after["board"]["cutouts"] = json!([]);
            }
            &mut after[parent][list]
        }
        else
        {
            &mut after[name]
        };
        let records = records.as_array_mut().ok_or(Error::Schema("PCB 변경의 원래 목록이 없습니다."))?;
        records.retain(|row| row["id"] != copy["id"]);
        if copy["replacement"]["present"] == true
        {
            if copy["replacement"]["value"]["id"] != copy["id"]
            {
                return Err(Error::Integrity("PCB 교체 원문과 변경 식별자가 다릅니다."));
            }
            records.push(copy["replacement"]["value"].clone());
        }
        records.sort_by(|first,second| first["id"].as_str().cmp(&second["id"].as_str()));
    }
    let target = &containers["replacement"];
    if target["pcb"] == false
    {
        after.as_object_mut().expect("확인한 PCB 프로젝트 객체").remove("pcb");
    }
    if target["board_cutouts"] == false && let Some(board) = after["board"].as_object_mut()
    {
        board.remove("cutouts");
    }
    if build(before,&after,operation,reason)?.payload != *value
    {
        return Err(Error::Integrity("보존한 PCB 변경을 같은 정규 레코드로 재현할 수 없습니다."));
    }
    after["schema_version"] = json!("rfad.project/0.6");
    Ok(after)
}
