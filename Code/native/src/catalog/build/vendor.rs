//! @brief 제조사 원시 적층과 페이지·감사 자료를 물리층 변환 없이 보존한다.

use super::{encoded, encoded_hash, stable_id};
use super::source::{Package, text};
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const NATIVE_ROOT: &str = "data/fabricator_native_metadata/";
const MAX_NATIVE: u64 = 8 * 1024 * 1024;
const REVIEW: &[&str] = &["requires_review","not_a_verified_physical_stackup"];

struct Writer<'a>
{
    database: &'a Connection,
    input: &'a mut Package,
    files: BTreeMap<String,Value>,
    templates: usize,
    components: usize,
    evidence: usize,
    links: usize,
}

struct Template<'a>
{
    publisher: &'a str,
    source_id: &'a str,
    key: &'a str,
    label: &'a str,
    kind: &'a str,
    location: (&'a str,&'a str),
    source: &'a Value,
    flags: &'a [&'a str],
}

struct Identity<'a>
{
    template: String,
    stackup: Option<String>,
    publisher: &'a str,
    source_id: &'a str,
}

impl<'a> Writer<'a>
{
    fn read(&mut self, filename: &str) -> Result<(String,Value)>
    {
        if filename.contains(['/','\\']) || !filename.ends_with(".json")
        {
            return Err(Error::Schema("원시 적층 메타데이터 파일명이 허용된 형식이 아닙니다."));
        }
        let path = format!("{NATIVE_ROOT}{filename}");
        let file = self.input.file(&path)?;
        if file.bytes > MAX_NATIVE
        {
            return Err(Error::Resource("원시 적층 JSON 파일이 8 MiB 상한을 초과했습니다."));
        }
        self.files.insert(path.clone(),json!({"source_sha256":file.sha256,"stored_as":[]}));
        let value = self.input.json(&path,MAX_NATIVE)?;
        Ok((path,value))
    }

    fn coverage(&mut self, file: &str, destination: &str, count: usize)
    {
        self.files.get_mut(file).expect("읽은 원시 적층 파일이 필요합니다.")["stored_as"].as_array_mut()
            .expect("원본의 저장 범위 목록이 필요합니다.").push(json!({"destination":destination,"records":count}));
    }

    fn template<'b>(&mut self, input: Template<'b>) -> Result<Identity<'b>>
    {
        let Template {publisher,source_id,key,label,kind,location:(file,pointer),source,flags} = input;
        let template = stable_id("native_template",&[json!(publisher),json!(source_id),json!(key)])?;
        let candidate = stable_id("stackup",&[json!(publisher),json!(label)])?;
        let stackup: Option<String> = self.database.query_row(
            "SELECT stackup_id FROM stackups WHERE stackup_id=? AND publisher=? AND source_stackup_id=?",
            params![candidate,publisher,label],|row| row.get(0)).optional()?;
        let (raw,hash) = encoded_hash(source)?;
        let digest = text(&self.files[file]["source_sha256"])?;
        self.database.prepare_cached("INSERT INTO native_templates             (template_id,stackup_id,publisher,template_key,kind,source_id,source_path,source_pointer,            source_sha256,raw_json,raw_sha256,flags_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![template,stackup,publisher,key,kind,source_id,file,pointer,digest,raw,hash,
                encoded(&json!(REVIEW.iter().chain(flags).collect::<BTreeSet<_>>()))?])?;
        if let Some(stackup) = &stackup
        {
            self.database.prepare_cached("INSERT INTO native_stackup_links VALUES (?,?,?,?)")?
                .execute(params![template,stackup,"same_published_label",
                    "같은 공개 적층 라벨의 자료 연결입니다. 구성행과 실제 물리층의 동등성을 승인하지 않습니다."])?;
            self.database.prepare_cached("UPDATE stackups SET native_available=1 WHERE stackup_id=?")?.execute([stackup])?;
            self.links += 1;
        }
        self.templates += 1;
        Ok(Identity {template,stackup,publisher,source_id})
    }

    fn component(&mut self, template: &Identity<'_>, order: usize, kind: &str, location: (&str,&str), source: &Value,
        flags: &[&str]) -> Result<()>
    {
        let (file,pointer) = location;
        let id = stable_id("native_component",&[json!(template.template),json!(order)])?;
        let (raw,hash) = encoded_hash(source)?;
        let digest = text(&self.files[file]["source_sha256"])?;
        let flags: BTreeSet<_> = REVIEW.iter().copied().chain(["native_component_not_physical_layer"])
            .chain(flags.iter().copied()).collect();
        self.database.prepare_cached("INSERT INTO native_components             (component_id,template_id,stackup_id,publisher,source_id,source_path,source_pointer,            source_sha256,component_order,kind,raw_json,raw_sha256,flags_json) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![id,template.template,template.stackup,template.publisher,template.source_id,
                file,pointer,digest,order,kind,raw,hash,encoded(&json!(flags))?])?;
        self.components += 1;
        Ok(())
    }

    fn evidence(&mut self, kind: &str, file: &str, value: &Value) -> Result<()>
    {
        let pointer = "";
        let (raw,hash) = encoded_hash(value)?;
        let id = stable_id("native_evidence",&[json!(file),json!(pointer),json!(kind)])?;
        let digest = text(&self.files[file]["source_sha256"])?;
        self.database.prepare_cached("INSERT INTO native_evidence VALUES (?,?,?,?,?,?,?)")?
            .execute(params![id,kind,file,pointer,raw,hash,digest])?;
        self.evidence += 1;
        Ok(())
    }

    fn result(self, publishers: Value) -> Value
    {
        json!({"templates":self.templates,"components":self.components,"evidence":self.evidence,"links":self.links,
            "publishers":publishers,"source_files":self.files,"readiness":"not_assessed","physical_layers_created":0})
    }
}

fn object(value: &Value) -> Result<&Map<String,Value>>
{
    value.as_object().ok_or(Error::Schema("원시 적층 객체가 필요합니다."))
}

fn array(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("원시 적층 배열이 필요합니다."))
}

fn integer(value: &Value) -> Result<usize>
{
    value.as_u64().and_then(|value| usize::try_from(value).ok()).ok_or(Error::Schema("음수가 아닌 원문 순번이 필요합니다."))
}

fn jlc_filename(value: &Value) -> Result<&str>
{
    let relative = text(value)?;
    let invalid = || Error::Schema("허용되지 않은 JLC API 응답 경로입니다.");
    let filename = relative.strip_prefix("raw/FAB/JLC_public_API/").ok_or_else(invalid)?;
    let stem = filename.strip_suffix(".json").ok_or_else(invalid)?;
    let (board,page) = stem.split_once("_page_").ok_or_else(invalid)?;
    if !matches!(board,"board_type_1" | "board_type_3") || page.len() != 3 || !page.bytes().all(|digit| digit.is_ascii_digit())
    {
        return Err(invalid());
    }
    Ok(filename)
}

/// @brief JLC 명명 및 사용자 정의 템플릿과 감사된 응답 순서를 그대로 기록한다.
fn jlc(writer: &mut Writer<'_>) -> Result<Value>
{
    let (audit_file,audit) = writer.read("fab_jlc_stackup_audit.json")?;
    let mut pages = BTreeMap::<_,BTreeMap<_,_>>::new();
    let mut identities = BTreeSet::new();
    for row in array(&audit)?
    {
        object(row)?;
        let filename = jlc_filename(&row["response_path"])?;
        let order = integer(&row["template_json_index"])?;
        let id = text(&row["public_template_id"])?;
        if !identities.insert(id) || pages.entry(filename).or_default().insert(order,row).is_some()
        {
            return Err(Error::Conflict("JLC 원문 템플릿 식별자가 중복됩니다."));
        }
        if !row["public_ui_named_template"].is_boolean()
        {
            return Err(Error::Schema("JLC 명명 템플릿 구분은 명시적 참거짓 값이어야 합니다."));
        }
    }
    writer.evidence("jlc_stackup_audit",&audit_file,&audit)?;
    writer.coverage(&audit_file,"native_evidence:complete_document",1);
    let (mut total,mut named_count,mut components,mut core_rows) = (0,0,0,0);
    for (filename,positions) in pages
    {
        let (file,response) = writer.read(filename)?;
        object(&response)?;
        object(&response["body"])?;
        let templates = array(&response["body"]["list"])?;
        if positions.keys().copied().ne(0..templates.len())
        {
            return Err(Error::Conflict("JLC 감사 자료와 응답의 템플릿 순번이 일치하지 않습니다."));
        }
        let mut envelope = response.clone();
        envelope["body"].as_object_mut().expect("검증한 JLC 응답 body가 필요합니다.").remove("list");
        writer.evidence("jlc_page_envelope_without_templates",&file,&envelope)?;
        writer.coverage(&file,"native_evidence:root_and_body_except_body.list",1);
        let mut page_components = 0;
        for (index,source) in templates.iter().enumerate()
        {
            object(source)?;
            let pointer = format!("/body/list/{index}");
            let audit = positions[&index];
            let key = text(&source["impedanceDefaultTemplateAccessId"])?;
            if audit["public_template_id"] != key
            {
                return Err(Error::Conflict("JLC 감사 자료와 API의 템플릿 ID가 다릅니다."));
            }
            let named = audit["public_ui_named_template"] == true;
            let (kind,flags): (&str,&[&str]) = if named {("jlc_named_template",&[])} else {
                ("jlc_user_defined_template",&["user_defined_template_not_public_fixed_stackup"])
            };
            let reference = writer.template(Template {publisher:"JLCPCB",source_id:text(&audit["source_id"])?,
                key,label:text(&audit["stackup_id"])?,kind,location:(&file,&pointer),source,flags})?;
            let rows = array(&source["basicDataList"])?;
            for (order,row) in rows.iter().enumerate()
            {
                object(row)?;
                let mut component_flags = flags.to_vec();
                if row["material"] == "Core"
                {
                    component_flags.push("core_row_may_include_top_and_bottom_copper");
                    core_rows += 1;
                }
                let pointer = format!("{pointer}/basicDataList/{order}");
                writer.component(&reference,order,"jlc_api_component",(&file,&pointer),row,&component_flags)?;
            }
            named_count += usize::from(named);
            total += 1;
            page_components += rows.len();
        }
        components += page_components;
        writer.coverage(&file,"native_templates:/body/list/*",templates.len());
        writer.coverage(&file,"native_components:/body/list/*/basicDataList/*",page_components);
    }
    Ok(json!({"templates":total,"named_templates":named_count,"user_defined_templates":total-named_count,
        "components":components,"core_rows_with_conductor_fields":core_rows}))
}

/// @brief PCBWay 압착 후 묶음 합계와 개별 원문 구성행을 같은 출처로 묶는다.
fn pcbway(writer: &mut Writer<'_>) -> Result<Value>
{
    let (file,values) = writer.read("fab_pcbway_stackups.json")?;
    let templates = array(&values)?;
    let (mut components,mut shared) = (0,0);
    for (index,source) in templates.iter().enumerate()
    {
        object(source)?;
        let pointer = format!("/{index}");
        let key = text(&source["stackup_id"])?;
        let rows = array(&source["rows"])?;
        let groups = object(&source["post_lamination_groups"])?;
        let reference = writer.template(Template {publisher:"PCBWay",source_id:text(&source["source_id"])?,
            key,label:key,kind:"pcbway_published_template",location:(&file,&pointer),source,
            flags:&["lamination_group_totals_must_not_be_summed_per_row"]})?;
        for (order,row) in rows.iter().enumerate()
        {
            array(row)?;
            let flags: &[&str] = if let Some(group) = groups.get(&order.to_string())
            {
                object(group)?;
                let start = integer(&group["start"])?;
                let size = integer(&group["rows"])?;
                if size == 0 || order < start || start.checked_add(size).is_none_or(|end| end <= order || end > rows.len())
                {
                    return Err(Error::Schema("PCBWay 압착 합계의 적용 행 범위가 유효하지 않습니다."));
                }
                if size > 1
                {
                    shared += 1;
                    &["shared_post_lamination_group_total_not_layer_thickness"]
                }
                else
                {
                    &[]
                }
            }
            else
            {
                &[]
            };
            let pointer = format!("{pointer}/rows/{order}");
            writer.component(&reference,order,"pcbway_html_row",(&file,&pointer),row,flags)?;
        }
        components += rows.len();
    }
    writer.coverage(&file,"native_templates:/*",templates.len());
    writer.coverage(&file,"native_components:/*/rows/*",components);
    Ok(json!({"templates":templates.len(),"components":components,"shared_post_lamination_group_rows":shared}))
}

fn cross_layer(fields: &Map<String,Value>) -> bool
{
    fields.keys().any(|key| key.as_bytes().first().is_some_and(u8::is_ascii_digit))
}

/// @brief Wurth 원시 필드의 층 접두 중첩을 표시하고 원본 구성행의 출처를 유지한다.
fn wurth(writer: &mut Writer<'_>) -> Result<Value>
{
    let (file,values) = writer.read("fab_we_raw_fields.json")?;
    let rows = array(&values)?;
    let mut grouped = BTreeMap::<_,Vec<_>>::new();
    for (index,row) in rows.iter().enumerate()
    {
        object(row)?;
        let key = (text(&row["source_id"])?,text(&row["stackup_id"])?);
        grouped.entry(key).or_default().push((index,row));
    }
    let (audit_file,audit) = writer.read("fab_we_audit.json")?;
    let audit = array(&audit)?;
    let (mut components,mut field_count,mut cross_count) = (0,0,0);
    for (index,item) in audit.iter().enumerate()
    {
        object(item)?;
        let source_id = text(&item["source_id"])?;
        let filename = text(&item["file"])?;
        let entries = grouped.remove(&(source_id,filename))
            .ok_or(Error::Conflict("Wurth 감사 자료와 구성행의 출처별 파일이 일치하지 않습니다."))?;
        let label = filename.strip_suffix(".stackup").unwrap_or(filename);
        let mut template_flags = vec!["native_fields_require_layer_and_region_review"];
        for (_,row) in &entries
        {
            if cross_layer(object(&row["raw_fields"])?)
            {
                template_flags.push("prefix_cross_layer_fields_present");
                break;
            }
        }
        let pointer = format!("/{index}");
        let reference = writer.template(Template {publisher:"Wurth Elektronik",source_id,key:filename,label,
            kind:"we_altium_native_file",location:(&audit_file,&pointer),source:item,flags:&template_flags})?;
        let mut orders = BTreeSet::new();
        for (index,row) in entries
        {
            let order = integer(&row["layer_index"])?;
            if !orders.insert(order)
            {
                return Err(Error::Conflict("같은 Wurth 원문 파일에 구성행 순번이 중복됩니다."));
            }
            let fields = object(&row["raw_fields"])?;
            let mut flags = vec!["raw_fields_not_validated_layer_properties"];
            if cross_layer(fields)
            {
                flags.push("prefix_cross_layer_fields_present");
                cross_count += 1;
            }
            writer.component(&reference,order,"we_raw_field_record",(&file,&format!("/{index}")),row,&flags)?;
            components += 1;
            field_count += fields.len();
        }
    }
    if !grouped.is_empty()
    {
        return Err(Error::Conflict("Wurth 구성행 중 감사 자료와 연결되지 않은 파일이 있습니다."));
    }
    writer.coverage(&audit_file,"native_templates:/*",audit.len());
    writer.coverage(&file,"native_components:/*",rows.len());
    Ok(json!({"templates":audit.len(),"components":components,"raw_fields":field_count,"prefix_cross_layer_rows":cross_count}))
}

/// @brief 선언된 모든 제조 원문을 저장한 뒤 각 원본의 적용 범위를 반환한다.
pub(super) fn import(database: &Connection, input: &mut Package) -> Result<Value>
{
    let declared: BTreeSet<_> = input.files.keys().map(|file| file.replace('\\',"/"))
        .filter(|name| name.starts_with(NATIVE_ROOT)).collect();
    let mut writer = Writer {database,input,files:BTreeMap::new(),templates:0,components:0,evidence:0,links:0};
    if declared.is_empty()
    {
        if writer.input.root.join(NATIVE_ROOT).exists()
        {
            return Err(Error::Conflict("원시 적층 폴더의 파일이 패키지 명세에 없습니다."));
        }
        return Ok(writer.result(json!({})));
    }
    let publishers = json!({"JLCPCB":jlc(&mut writer)?,"PCBWay":pcbway(&mut writer)?,"Wurth Elektronik":wurth(&mut writer)?});
    for (filename,kind) in [("fab_jlc_material_definitions.json","jlc_material_definitions"),
        ("fab_nonpositive_thickness_audit.json","nonpositive_thickness_audit")]
    {
        let (file,value) = writer.read(filename)?;
        writer.evidence(kind,&file,&value)?;
        writer.coverage(&file,"native_evidence:complete_document",1);
    }
    if writer.files.keys().ne(declared.iter())
    {
        return Err(Error::Conflict("명세에 있는 원시 적층 파일이 모두 보존되지 않았습니다."));
    }
    Ok(writer.result(publishers))
}
