//! @brief 현재 개정의 2D 표시와 유한 페이지를 동일한 공개 계약으로 반환한다.

use super::{Project, canvas_scene, pcb_import};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(crate) const CANVAS_PROFILE: &str = "rfad.canvas/0.1";
pub(crate) const CANVAS_PAGE_PROFILE: &str = "rfad.edit-view-pages/0.1";
pub(crate) const EDIT_VIEW_TRANSPORT: &str = "rfad.edit-view-transport/0.1";
pub(crate) const EDIT_VIEW_BYTES: usize = 384 * 1024;
pub(crate) const PAGE_ROWS: usize = 512;
const ROWS: [&str; 3] = ["shapes", "omissions", "pcb_features"];

impl Project
{
    /// @brief 같은 저장 개정의 편집 투영을 읽고 공개 전송 한도를 적용한다.
    pub(crate) fn public_canvas(&self, expected: Uuid, extended: bool, offset: Option<usize>) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict(match offset
            {
                Some(_) => "편집 표시의 기준 개정이 현재 개정과 다릅니다.",
                None => "2D 조회의 기준 개정이 현재 개정과 다릅니다.",
            }));
        }
        let document = self.read_revision(expected)?;
        let scene = public_scene(&document)?;
        if let Some(offset) = offset
        {
            return edit_page(scene, offset, &ROWS, &["profile", "project_id", "revision_id", "unit", "angle_unit"]);
        }
        let limit = if extended { EDIT_VIEW_BYTES } else { canvas_scene::MAX_CANVAS_BYTES };
        if canonical_bytes(&scene)?.len() + separator_spaces(&scene) > limit
        {
            return Err(Error::Resource("2D 표시 DTO가 해당 전송 크기 상한을 초과했습니다."));
        }
        Ok(scene)
    }
}

/// @brief 미리보기와 공개 조회가 같은 PCB 형상 및 스케치 이동 표시를 공유한다.
pub(super) fn public_scene(document: &Value) -> Result<Value>
{
    let mut scene = canvas_scene::canvas_scene(document)?;
    pcb_import::attach_scene_features(document,&mut scene);
    mark_translation_groups(document,&mut scene);
    Ok(scene)
}

/// @brief 기존 단일 응답에 적용했던 JSON 구분자 공백까지 계산한다.
pub(super) fn separator_spaces(value: &Value) -> usize
{
    match value
    {
        Value::Array(rows) => rows.len().saturating_sub(1) + rows.iter().map(separator_spaces).sum::<usize>(),
        Value::Object(rows) => rows.len() + rows.len().saturating_sub(1) + rows.values().map(separator_spaces).sum::<usize>(),
        _ => 0,
    }
}

/// @brief 편집의 각 행 목록을 순서대로 잘라 필요한 페이지 필드만 내보낸다.
pub(super) fn edit_page(mut view: Value, offset: usize, row_keys: &[&str], repeated_fields: &[&str]) -> Result<Value>
{
    let view = view.as_object_mut().expect("편집 페이지의 공개 객체가 필요합니다.");
    let rows: Vec<_> = row_keys.iter().copied().filter_map(|name|
    {
        view.remove(name).and_then(|value| match value
        {
            Value::Array(rows) => Some((name, rows)),
            _ => None,
        })
    }).collect();
    let total = rows.iter().map(|(_, rows)| rows.len()).sum::<usize>();
    if offset > total || (offset == total && offset != 0)
    {
        return Err(Error::Schema("편집 표시 페이지의 시작 위치가 유효하지 않습니다."));
    }
    if offset != 0
    {
        view.retain(|key, _| repeated_fields.contains(&key.as_str()));
    }
    let mut end = total.min(offset + PAGE_ROWS);
    loop
    {
        let mut result = view.clone();
        let mut base = 0;
        for (name, items) in &rows
        {
            let first = offset.saturating_sub(base).min(items.len());
            let stop = end.saturating_sub(base).min(items.len());
            result.insert((*name).to_owned(), json!(&items[first..stop]));
            base += items.len();
        }
        result.insert("page".to_owned(), json!({"profile": CANVAS_PAGE_PROFILE, "offset": offset,
            "next": (end < total).then_some(end), "total": total}));
        let result = Value::Object(result);
        if canonical_bytes(&result)?.len() <= EDIT_VIEW_BYTES
        {
            return Ok(result);
        }
        if end <= offset + 1
        {
            return Err(Error::Resource("편집 표시 페이지가 전송 한도를 초과했습니다."));
        }
        end = offset + (end - offset) / 2;
    }
}

fn translation_adjacency(document: &Value) -> BTreeMap<&str,BTreeSet<&str>>
{
    let mut adjacent: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for group in items(&document["extensions"]["rfad.sketch-constraints"]["groups"])
    {
        for relation in items(&group["constraints"]).chain(items(&group["protected"]))
        {
            if !matches!(relation["kind"].as_str(), Some("offset" | "coincident" | "midpoint" | "point_on_line" |
                "tangent" | "concentric" | "mirror_points"))
            {
                continue;
            }
            let refs: BTreeSet<_> = items(&relation["refs"]).filter_map(|reference| reference["id"].as_str()).collect();
            for &id in &refs
            {
                if refs.len() > 1
                {
                    adjacent.entry(id).or_default().extend(refs.iter().copied().filter(|other| *other != id));
                }
            }
        }
    }
    adjacent
}

fn component<'a>(adjacent: &BTreeMap<&'a str,BTreeSet<&'a str>>, seed: &'a str) -> BTreeSet<&'a str>
{
    let mut pending = vec![seed];
    let mut members = BTreeSet::new();
    while let Some(current) = pending.pop()
    {
        if members.insert(current) && let Some(links) = adjacent.get(current)
        {
            pending.extend(links.iter().copied());
        }
    }
    members
}

/// @brief 같은 보존 관계에 연결된 도체를 실제 편집에도 사용한다.
pub(super) fn translation_members<'a>(document: &'a Value, selected: &'a str) -> BTreeSet<&'a str>
{
    component(&translation_adjacency(document),selected)
}

/// @brief 입력한 스케치 관계의 연결 성분과 실제 직접 이동 차단 사유를 표시한다.
fn mark_translation_groups(document: &Value, scene: &mut Value)
{
    let adjacent = translation_adjacency(document);
    let mut component_by_id = BTreeMap::new();
    for &id in adjacent.keys()
    {
        if component_by_id.contains_key(id)
        {
            continue;
        }
        let members = component(&adjacent,id);
        let leader = *members.first().expect("연동 도체의 첫 식별자가 필요합니다.");
        let blocker = translation_block(document,&members,true);
        component_by_id.extend(members.into_iter().map(|member| (member, (leader, blocker))));
    }
    for shape in scene["shapes"].as_array_mut().expect("2D 도형 목록이 필요합니다.")
    {
        if let Some(&(leader, blocker)) = shape["id"].as_str().and_then(|id| component_by_id.get(id))
        {
            shape["translation_group"] = json!(leader);
            if let Some(reason) = blocker
            {
                shape["movable"] = json!(false);
                shape["translation_block"] = json!(reason);
            }
        }
    }
}

/// @brief 이동 원본의 리터럴과 급전·비아·그룹 밖 접속을 함께 검사한다.
pub(super) fn translation_block(document: &Value, members: &BTreeSet<&str>, require_movable: bool) -> Option<&'static str>
{
    let includes = |value: &Value| value.as_str().is_some_and(|id| members.contains(id));
    let geometry: BTreeMap<_,_> = items(&document["geometry"]).filter_map(|row| Some((row["id"].as_str()?,row))).collect();
    if require_movable && members.iter().any(|id| geometry.get(id).is_none_or(|item| !literal_coordinates(item)))
    {
        return Some("연결된 도체에 매개변수에 연결되었거나 미정인 좌표가 있습니다.");
    }
    if items(&document["ports"]).any(|port| includes(&port["positive_geometry_id"]) || includes(&port["reference_geometry_id"]))
    {
        return Some("연결된 도체가 급전 단자를 포함합니다. 급전 위치를 유지하려면 이 묶음을 이동할 수 없습니다.");
    }
    if geometry.values().any(|row| items(&row["pad_ids"]).any(includes))
    {
        return Some("연결된 도체가 비아에 연결된 패드를 포함합니다. 해당 접합을 유지해야 합니다.");
    }
    if items(&document["connections"]).filter(|row| row["kind"] == "connected").any(|row|
    {
        items(&row["object_ids"]).any(includes) && items(&row["object_ids"]).any(|item| !includes(item))
    })
    {
        return Some("연결된 도체에 묶음 밖의 접속 대상이 있습니다. 접속을 유지하려면 이 묶음을 이동할 수 없습니다.");
    }
    None
}

/// @brief 연결점을 옮길 수 있는 원본 리터럴 좌표인지 확인한다.
fn literal_coordinates(geometry: &Value) -> bool
{
    let literal = |point: &Value| point.as_array().is_some_and(|coords|
        coords.iter().all(|quantity| quantity.get("parameter_id").is_none() && quantity["value_si"].is_number()));
    match geometry["kind"].as_str()
    {
        Some("line_path") => literal(&geometry["start"]) && literal(&geometry["end"]),
        Some("arc_path" | "pad" | "via") => literal(&geometry["center"]),
        Some("planar_region") => items(&geometry["outer"]).chain(items(&geometry["holes"]).flat_map(items)).all(literal),
        _ => false,
    }
}

/// @brief 비어 있는 기존 컬렉션은 같은 순서의 빈 목록으로 처리한다.
fn items(value: &Value) -> impl Iterator<Item = &Value>
{
    value.as_array().into_iter().flatten()
}
