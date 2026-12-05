//! @brief 저장 개정과 현재 개정의 복구 차이를 안정 ID와 필드 경로로 표시한다.

use super::{clip, labels, records::display};
use crate::{Result, canonical::catalog_bytes, canonical_bytes};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ROWS: usize = 96;
const MAX_BYTES: usize = 128 * 1024;
const SECTIONS: &[(&str,&str)] = &[
    ("metadata","프로젝트"),("board","기판"),("geometry","형상"),("stackup","적층"),("ports","급전"),
    ("targets","목표"),("materials","재료"),("parameters","매개변수"),("nets","넷"),("frames","좌표계"),
    ("environment","외부 환경"),("extensions","확장 데이터"),("connections","연결"),
];
const FIELDS: &[(&str,&str)] = &[
    ("name","이름"),("description","설명"),("width","폭"),("height","높이"),("radius","반지름"),
    ("diameter","지름"),("thickness","두께"),("start","시작점"),("end","끝점"),("center","중심"),
    ("resistance","저항"),("reference_plane","기준면"),("layer_id","층"),("material_id","재료"),
    ("source_refs","출처"),("value_si","값 (SI)"),("display_unit","표시 단위"),("order","순서"),
    ("value","값"),("include_in_em","해석 포함"),("include_in_export","출력 포함"),
];

/// @brief 현재와 저장본이 동일하면 원본 접근이나 차이 표를 추가로 생성하지 않는다.
pub(super) fn details(saved: &Value, current: &Value) -> Result<Value>
{
    let mut table = Table::default();
    if saved != current
    {
        let mut names = labels(super::rows(&saved["geometry"]))?;
        names.extend(labels(super::rows(&current["geometry"]))?);
        for (key, caption) in SECTIONS.iter().copied().chain(other_sections(saved,current))
        {
            let (before, after) = (saved.get(key),current.get(key));
            if before != after
            {
                table.section(key, caption, before, after, &names)?;
            }
            if table.has_more
            {
                break;
            }
        }
    }
    Ok(json!({"rows":table.rows,"has_more":table.has_more}))
}

fn other_sections<'a>(saved: &'a Value, current: &'a Value) -> impl Iterator<Item=(&'a str,&'a str)>
{
    let mut seen = BTreeSet::new();
    saved.as_object().into_iter().flat_map(|fields| fields.keys())
        .chain(current.as_object().into_iter().flat_map(|fields| fields.keys()))
        .map(String::as_str)
        .filter(move |key| !matches!(*key,"schema_version" | "project_id" | "revision_id" | "parent_revision_ids")
            && !SECTIONS.iter().any(|(known,_)| known == key) && seen.insert(*key))
        .map(|key| (key,key))
}

#[derive(Default)]
struct Table
{
    rows: Vec<Value>,
    bytes: usize,
    has_more: bool,
}

impl Table
{
    fn section(&mut self, key: &str, caption: &str, before: Option<&Value>, after: Option<&Value>,
        names: &BTreeMap<String,String>) -> Result<()>
    {
        if key == "metadata"
        {
            let (old, new) = (before.unwrap_or(&Value::Null),after.unwrap_or(&Value::Null));
            for field in ["name","description"]
            {
                self.fields(caption,new["name"].as_str().unwrap_or(""),old.get(field),new.get(field),&mut vec![field])?;
            }
            return Ok(());
        }
        if let (Some(before),Some(after)) = (before,after)
        {
            if key == "parameters"
            {
                let old = before.as_object().into_iter().flatten().map(|(key,value)| (key.as_str(),value));
                let new = after.as_object().into_iter().flatten().map(|(key,value)| (key.as_str(),value));
                return self.items(caption,old.collect(),new.collect(),names);
            }
            if let (Some(old),Some(new)) = (indexed(before),indexed(after))
            {
                let old_ids: BTreeSet<_> = old.iter().map(|(id,_)| *id).collect();
                let new_ids: BTreeSet<_> = new.iter().map(|(id,_)| *id).collect();
                let old_order: Vec<_> = old.iter().map(|(id,_)| *id).filter(|id| new_ids.contains(id)).collect();
                let new_order: Vec<_> = new.iter().map(|(id,_)| *id).filter(|id| old_ids.contains(id)).collect();
                if old_order != new_order
                {
                    self.push(caption,"","목록 순서",value(Some(&json!(old_order)),&[])?,value(Some(&json!(new_order)),&[])?)?;
                }
                return self.items(caption,old,new,names);
            }
        }
        let label = after.or(before).and_then(|row| row["name"].as_str()).unwrap_or("");
        self.fields(caption,label,before,after,&mut Vec::new())
    }

    fn items(&mut self, caption: &str, before: Vec<(&str,&Value)>, after: Vec<(&str,&Value)>,
        names: &BTreeMap<String,String>) -> Result<()>
    {
        let old: BTreeMap<_,_> = before.iter().copied().collect();
        let new: BTreeMap<_,_> = after.iter().copied().collect();
        let mut seen = BTreeSet::new();
        for (id,_) in before.into_iter().chain(after)
        {
            if self.has_more
            {
                break;
            }
            if seen.insert(id)
            {
                let (before,after) = (old.get(id).copied(),new.get(id).copied());
                let label = names.get(id).map(String::as_str)
                    .or_else(|| after.or(before).and_then(|row| row["name"].as_str())).unwrap_or(id);
                self.fields(caption,label,before,after,&mut Vec::new())?;
            }
        }
        Ok(())
    }

    /// @brief 양쪽에 있는 객체의 바뀐 필드만 재귀적으로 확인하며 추가와 삭제는 한 행으로 유지한다.
    fn fields<'a>(&mut self, section: &str, name: &str, before: Option<&'a Value>, after: Option<&'a Value>,
        path: &mut Vec<&'a str>) -> Result<()>
    {
        if before == after || self.has_more
        {
            return Ok(());
        }
        if let (Some(before), Some(after)) = (before.and_then(Value::as_object), after.and_then(Value::as_object))
        {
            let quantity_fields = ["value_si","display_unit","dimension","status","source_refs"];
            let quantity = [before,after].into_iter().all(|fields| {
                fields.len() == quantity_fields.len() && quantity_fields.iter().all(|key| fields.contains_key(*key))
            });
            let display_fields = ["value_si","display_unit","dimension"];
            if quantity && display_fields.iter().any(|key| before[*key] != after[*key])
            {
                path.push("value");
                self.push(section,name,&field_path(path),display(&Value::Object(before.clone())),display(&Value::Object(after.clone())))?;
                path.pop();
            }
            for field in before.keys().chain(after.keys().filter(|key| !before.contains_key(*key)))
            {
                if self.has_more
                {
                    break;
                }
                if !quantity || !display_fields.contains(&field.as_str())
                {
                    path.push(field);
                    self.fields(section,name,before.get(field),after.get(field),path)?;
                    path.pop();
                }
            }
            return Ok(());
        }
        let label = if path.is_empty()
        {
            match (before,after)
            {
                (None,_) => "추가".to_owned(),
                (_,None) => "삭제".to_owned(),
                _ => "값".to_owned(),
            }
        }
        else
        {
            field_path(path)
        };
        self.push(section,name,&label,value(before,path)?,value(after,path)?)
    }

    fn push(&mut self, section: &str, label: &str, field: &str, before: String, after: String) -> Result<()>
    {
        let row = json!([section,label,field,before,after]);
        let bytes = canonical_bytes(&row)?.len()+1;
        if self.rows.len() == MAX_ROWS || self.bytes+bytes > MAX_BYTES
        {
            self.has_more = true;
        }
        else
        {
            self.rows.push(row);
            self.bytes += bytes;
        }
        Ok(())
    }
}

fn indexed(value: &Value) -> Option<Vec<(&str,&Value)>>
{
    value.as_array()?.iter().map(|row| Some((row["id"].as_str()?,row))).collect()
}

fn field_path(path: &[&str]) -> String
{
    path.iter().map(|field| FIELDS.iter().find_map(|(key,caption)| (key == field).then_some(*caption))
        .unwrap_or(field)).collect::<Vec<_>>().join(" / ")
}

fn value(raw: Option<&Value>, path: &[&str]) -> Result<String>
{
    let text = match raw
    {
        None => return Ok("항목 없음".to_owned()),
        Some(Value::Null) => return Ok("미정".to_owned()),
        Some(Value::String(text)) if text.is_empty() => return Ok("빈 값".to_owned()),
        Some(Value::String(text)) => text.clone(),
        Some(value) => String::from_utf8(catalog_bytes(value)?).expect("공개 JSON은 UTF-8로 기록합니다."),
    };
    Ok(clip(&text,if path == ["description"] {4096} else {640}))
}
