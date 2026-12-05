//! @brief 자료의 공급사·제품·적층과 원본 관측을 SQLite에 별도로 기록한다.

use super::{encoded_hash, projection, sql_value, stable_id};
use super::source::{Package, text};
use crate::{Error, Result};
use rusqlite::{Connection, params, params_from_iter};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const INDEX: &str = "data/observations/index.json";
const SCHEMA: &str = "catalog/schema.json";
const SOURCES: &str = "catalog/sources.json";
const PRODUCTS: &str = "catalog/products.json";
const MAX_JSON: u64 = 128 * 1024 * 1024;
const POSITIVE: &[&str] = &["dk","frequency_ghz","df_frequency_ghz","thickness_mm"];
const NONNEGATIVE: &[&str] = &["dk_min","dk_max","dk_tolerance","df","df_min","df_max","df_tolerance","frequency_min_ghz",
    "frequency_max_ghz","thickness_min_mm","thickness_max_mm","thickness_tolerance_mm","resin_content_pct"];
const RANGES: &[(&str,&str)] = &[("dk_min","dk_max"),("df_min","df_max"),("frequency_min_ghz","frequency_max_ghz"),
    ("thickness_min_mm","thickness_max_mm")];
const OBSERVATION_COLUMNS: [&str; 24] = ["record_id","product_id","stackup_id","source_id","publisher","product",
    "dataset_role","material_form","value_type","frequency_ghz","df_frequency_ghz","frequency_min_ghz","frequency_max_ghz",
    "dk","dk_min","dk_max","df","df_min","df_max","thickness_mm","source_file","raw_json","raw_sha256","properties_json"];

/// @brief 전체 출처 JSON과 실제 로컬 자료 확인 여부를 별도로 삽입한다.
pub(super) fn sources(database: &Connection, source: &mut Package) -> Result<()>
{
    let collection = source.json(SOURCES,MAX_JSON)?;
    let sources = collection.as_array().ok_or(Error::Schema("출처 목록은 배열이어야 합니다."))?;
    let mut statement = database.prepare_cached("INSERT INTO sources         (source_id,publisher,title,url,local_path,local_available,raw_json,raw_sha256) VALUES (?,?,?,?,?,?,?,?)")?;
    for row in sources
    {
        let id = text(&row["source_id"])?;
        let relative = &row["local_path"];
        let available = projection::present(relative);
        if available
        {
            let entry = source.file(text(relative)?)?;
            if !row["sha256"].is_null() && row["sha256"] != "" && row["sha256"] != entry.sha256
                || !row["bytes"].is_null() && row["bytes"] != entry.bytes
            {
                return Err(Error::Integrity("출처의 보관 해시 또는 크기가 실제 원문과 다릅니다."));
            }
        }
        else if projection::present(&row["archived"])
        {
            return Err(Error::Schema("보관된 출처에 원문 경로가 없습니다."));
        }
        let field = |name| row.get(name).map_or(Ok(rusqlite::types::Value::Text(String::new())),sql_value);
        let (raw,hash) = encoded_hash(row)?;
        statement.execute(params![id,field("organization")?,field("title")?,field("url")?,
            sql_value(relative)?,i64::from(available),raw,hash])?;
    }
    Ok(())
}

struct Writer<'a>
{
    database: &'a Connection,
    products: BTreeSet<String>,
    summaries: BTreeMap<(String,String),Vec<Value>>,
    stacks: BTreeMap<String,Stack>,
    observation_statement: String,
}

struct Stack
{
    publisher: String,
    source_stackup_id: String,
    labels: BTreeSet<String>,
    layer_counts: Vec<Value>,
    thicknesses: Vec<Value>,
    source_ids: BTreeSet<String>,
}

impl<'a> Writer<'a>
{
    fn new(database: &'a Connection, source: &mut Package) -> Result<Self>
    {
        let mut summaries: BTreeMap<_,Vec<_>> = BTreeMap::new();
        if source.files.contains_key(PRODUCTS)
        {
            let index = source.json(PRODUCTS,MAX_JSON)?;
            for row in index.as_array().ok_or(Error::Schema("제품 표기 요약은 배열이어야 합니다."))?
            {
                let identity = (text(&row["organization"])?.to_owned(),text(&row["product"])?.to_owned());
                summaries.entry(identity).or_default().push(row.clone());
            }
        }
        let columns = OBSERVATION_COLUMNS.join(",");
        let placeholders = std::iter::repeat_n("?",OBSERVATION_COLUMNS.len()).collect::<Vec<_>>().join(",");
        Ok(Self {database,summaries,products:BTreeSet::new(),stacks:BTreeMap::new(),
            observation_statement:format!("INSERT INTO observations ({columns}) VALUES ({placeholders})")})
    }

    fn product(&mut self, record: &Value) -> Result<String>
    {
        let publisher = text(&record["manufacturer"])?;
        let product = text(&record["product"])?;
        let role = text(&record["dataset_role"])?;
        let laminate = &record["laminate_manufacturer"];
        let id = stable_id("product",&[json!(publisher),json!(product),json!(role),laminate.clone()])?;
        if self.products.insert(id.clone())
        {
            let summaries = self.summaries.get(&(publisher.to_owned(),product.to_owned()))
                .map(Vec::as_slice).unwrap_or_default();
            let value = json!({"publisher":publisher,"product":product,"dataset_role":role,"laminate_manufacturer":laminate,
                "identity_semantics":"published_product_label_group_not_verified_unique_material",
                "published_summaries":summaries});
            let (raw,hash) = encoded_hash(&value)?;
            self.database.prepare_cached("INSERT INTO products                 (product_id,publisher,product,dataset_role,laminate_manufacturer,raw_json,raw_sha256) VALUES (?,?,?,?,?,?,?)")?
                .execute(params![id,publisher,product,role,sql_value(laminate)?,raw,hash])?;
        }
        Ok(id)
    }

    fn stackup(&mut self, record: &Value) -> Result<Option<String>>
    {
        if !projection::present(&record["stackup_id"])
        {
            return Ok(None);
        }
        let publisher = text(&record["manufacturer"])?;
        let source_stackup_id = text(&record["stackup_id"])?;
        let id = stable_id("stackup",&[json!(publisher),json!(source_stackup_id)])?;
        let summary = match self.stacks.entry(id.clone())
        {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) =>
            {
                let value = json!({"publisher":publisher,"source_stackup_id":source_stackup_id});
                let (raw,hash) = encoded_hash(&value)?;
                self.database.prepare_cached("INSERT INTO stackups                     (stackup_id,publisher,source_stackup_id,label,raw_json,raw_sha256) VALUES (?,?,?,?,?,?)")?
                    .execute(params![id,publisher,source_stackup_id,source_stackup_id,raw,hash])?;
                entry.insert(Stack {publisher:publisher.to_owned(),source_stackup_id:source_stackup_id.to_owned(),
                    labels:BTreeSet::new(),layer_counts:Vec::new(),thicknesses:Vec::new(),source_ids:BTreeSet::new()})
            }
        };
        let display = ["stackup_display_name","stackup_name"].into_iter().map(|name| &record[name])
            .find(|value| projection::present(value)).map(text).transpose()?.unwrap_or(source_stackup_id);
        summary.labels.insert(display.to_owned());
        summary.source_ids.insert(text(&record["source_id"])?.to_owned());
        for field in ["copper_layer_count","board_layers"]
        {
            store_numeric(&mut summary.layer_counts,&record[field])?;
        }
        for field in ["nominal_board_thickness_mm","board_nominal_thickness_mm"]
        {
            store_numeric(&mut summary.thicknesses,&record[field])?;
        }
        Ok(Some(id))
    }

    fn write(&mut self, record: &Value) -> Result<()>
    {
        let product_id = self.product(record)?;
        let stackup_id = self.stackup(record)?;
        let (raw,hash) = encoded_hash(record)?;
        let properties = projection::properties(record)?;
        let values = OBSERVATION_COLUMNS.iter().map(|column| match *column
        {
            "publisher" => sql_value(&record["manufacturer"]),
            "product_id" => sql_value(&json!(product_id)),
            "stackup_id" => sql_value(&json!(stackup_id)),
            "raw_json" => Ok(rusqlite::types::Value::Text(raw.clone())),
            "raw_sha256" => Ok(rusqlite::types::Value::Text(hash.clone())),
            "properties_json" => Ok(rusqlite::types::Value::Text(properties.clone())),
            field => sql_value(&record[field]),
        }).collect::<Result<Vec<_>>>()?;
        self.database.prepare_cached(&self.observation_statement)?.execute(params_from_iter(values))?;
        let mut flags = self.database.prepare_cached("INSERT INTO observation_flags(record_id,flag) VALUES (?,?)")?;
        let id = text(&record["record_id"])?;
        for flag in projection::flags(record)
        {
            flags.execute(params![id,flag])?;
        }
        Ok(())
    }

    fn finish(self) -> Result<()>
    {
        let mut change = self.database.prepare_cached(
            "UPDATE stackups SET label=?,layer_count=?,nominal_thickness_mm=?,raw_json=?,raw_sha256=? WHERE stackup_id=?")?;
        for (id,mut stack) in self.stacks
        {
            let singleton = |values: &[Value]| match values
            {
                [one] => sql_value(one),
                _ => Ok(rusqlite::types::Value::Null),
            };
            let label = stack.labels.first().ok_or(Error::Integrity("적층에 공개 라벨이 없습니다."))?;
            let sort = |a: &Value,b: &Value| a.as_f64().unwrap_or_default().total_cmp(&b.as_f64().unwrap_or_default());
            stack.layer_counts.sort_by(sort);
            stack.thicknesses.sort_by(sort);
            let value = json!({"publisher":stack.publisher,"source_stackup_id":stack.source_stackup_id,"labels":stack.labels,
                "layer_counts":stack.layer_counts,"nominal_thicknesses_mm":stack.thicknesses,"source_ids":stack.source_ids,
                "identity_semantics":"published_stackup_label_group_not_verified_physical_stack"});
            let (raw,hash) = encoded_hash(&value)?;
            change.execute(params![label,singleton(&stack.layer_counts)?,singleton(&stack.thicknesses)?,raw,hash,id])?;
        }
        Ok(())
    }
}

fn store_numeric(values: &mut Vec<Value>, raw: &Value) -> Result<()>
{
    if raw.is_null()
    {
        return Ok(());
    }
    let number = raw.as_f64().ok_or(Error::Schema("적층 요약의 원본 수치가 유효하지 않습니다."))?;
    if !values.iter().any(|value| value.as_f64() == Some(number))
    {
        values.push(raw.clone());
    }
    Ok(())
}

fn number(record: &Value, field: &str) -> Result<Option<f64>>
{
    let value = &record[field];
    if value.is_null()
    {
        return Ok(None);
    }
    value.as_f64().map(Some).ok_or(Error::Schema("물성 수치는 명시적 숫자여야 합니다."))
}

fn value_type(value: &Value) -> &'static str
{
    match value
    {
        Value::String(_) => "str",
        Value::Number(number) if number.is_f64() => "float",
        Value::Number(_) => "int",
        Value::Bool(_) => "bool",
        Value::Object(_) => "dict",
        Value::Array(_) => "list",
        Value::Null => "",
    }
}

fn validate(record: &Value, definitions: &BTreeMap<&str,BTreeSet<&str>>, source: &mut Package) -> Result<()>
{
    for field in ["record_id","source_id","manufacturer","product","dataset_role"]
    {
        text(&record[field])?;
    }
    if !matches!(record["dataset_role"].as_str(),Some("material_published_parameter" | "fabricator_published_parameter"))
    {
        return Err(Error::Schema("지원하지 않는 공개 자료 역할입니다."));
    }
    let fields = record.as_object().ok_or(Error::Schema("관측 행은 JSON 객체여야 합니다."))?;
    for (field,value) in fields
    {
        let allowed = definitions.get(field.as_str()).ok_or(Error::Schema("관측에 선언되지 않은 필드가 있습니다."))?;
        if !value.is_null() && !allowed.contains(value_type(value))
        {
            return Err(Error::Schema("관측의 원래 타입이 스키마와 다릅니다."));
        }
    }
    for (fields,positive) in [(POSITIVE,true),(NONNEGATIVE,false)]
    {
        for field in fields
        {
            if number(record,field)?.is_some_and(|value| value < 0.0 || positive && value == 0.0)
            {
                return Err(Error::Schema("정규 물성 수치가 허용 범위를 벗어났습니다."));
            }
        }
    }
    for (field,upper) in [("df",1.0),("df_min",1.0),("df_max",1.0),("resin_content_pct",100.0)]
    {
        if number(record,field)?.is_some_and(|value| value > upper)
        {
            return Err(Error::Schema("정규 물성 수치가 상한을 초과했습니다."));
        }
    }
    for (low,high) in RANGES
    {
        if number(record,low)?.zip(number(record,high)?).is_some_and(|(low,high)| low > high)
        {
            return Err(Error::Schema("원문 수치 범위의 순서가 반대입니다."));
        }
    }
    for field in ["source_file","source_manifest_file"]
    {
        if projection::present(&record[field])
        {
            source.file(text(&record[field])?)?;
        }
    }
    Ok(())
}

fn definitions(value: &Value) -> Result<BTreeMap<&str,BTreeSet<&str>>>
{
    let mut definitions = BTreeMap::new();
    let fields = value["fields"].as_array().ok_or(Error::Schema("관측 스키마에는 필드 배열이 필요합니다."))?;
    for row in fields
    {
        let field = text(&row["field"])?;
        let types = row["observed_types"].as_str().ok_or(Error::Schema("관측 스키마의 타입 선언은 문자열이어야 합니다."))?;
        let types: BTreeSet<_> = types.split(',').collect();
        if types.iter().any(|name| !matches!(*name,"" | "str" | "int" | "float" | "bool" | "dict" | "list"))
        {
            return Err(Error::Schema("관측 스키마에 지원하지 않는 타입이 있습니다."));
        }
        if definitions.insert(field,types).is_some()
        {
            return Err(Error::Schema("관측 스키마에 중복 필드가 있습니다."));
        }
    }
    Ok(definitions)
}

/// @brief 원문을 한 행씩 써서 전체 열 집합, 관측 수와 정렬된 원문 digest를 대조한다.
pub(super) fn read(database: &Connection, source: &mut Package, index: &Value) -> Result<Value>
{
    let schema = source.json(SCHEMA,MAX_JSON)?;
    let definitions = definitions(&schema)?;
    let mut writer = Writer::new(database,source)?;
    let mut used = BTreeSet::new();
    let mut partitions = BTreeSet::new();
    let mut count = 0;
    for partition in index["partitions"].as_array().ok_or(Error::Schema("관측 인덱스에 분할 배열이 필요합니다."))?
    {
        let path = text(&partition["path"])?;
        if !partitions.insert(path)
        {
            return Err(Error::Schema("관측 분할 경로가 중복됩니다."));
        }
        count += source.records(partition,|record,source| {
            validate(&record,&definitions,source)?;
            used.extend(record.as_object().expect("검증한 관측 객체가 필요합니다.").keys().cloned());
            writer.write(&record)
        })?;
    }
    if index["record_count"].as_u64() != Some(count) || used.iter().map(String::as_str).ne(definitions.keys().copied())
    {
        return Err(Error::Schema("관측 총수 또는 실제 필드 집합이 선언과 다릅니다."));
    }
    let mut digest = Sha256::new();
    let mut ordered = database.prepare("SELECT raw_json FROM observations ORDER BY record_id")?;
    let mut cursor = ordered.query([])?;
    while let Some(row) = cursor.next()?
    {
        let raw = row.get_ref(0)?.as_str().map_err(|_| Error::Integrity("관측 원문 JSON이 문자열이 아닙니다."))?;
        digest.update(raw.as_bytes());
        digest.update(b"\n");
    }
    if index["canonical_sha256"] != format!("{:x}",digest.finalize())
    {
        return Err(Error::Integrity("관측 원문 전체의 정규 SHA-256이 일치하지 않습니다."));
    }
    writer.finish()?;
    Ok(json!({"observations":count,"observation_fields":definitions.len(),"partitions":partitions.len()}))
}
