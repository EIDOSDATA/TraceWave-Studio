//! @brief 관측의 공개 수치와 검토 조건을 원문과 별도의 유한 조회 형식으로 기록한다.

use super::encoded;
use crate::{Error, Result};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use unicode_casefold::UnicodeCaseFold;

pub(super) const REVIEW_MEANING: &str = "Flags describe published observations. Counts are not unique materials, independent measurements, usable layer stacks or solver-ready cases. Flags overlap. No readiness is granted.";
const MAX_PROPERTY_BYTES: usize = 8192;

pub(super) fn present(value: &Value) -> bool
{
    match value
    {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

fn missing(value: &Value) -> bool
{
    value.is_null() || value.as_str().is_some_and(|text| {
        matches!(text.trim().case_fold().collect::<String>().as_str(),""
            | "not stated" | "not specified" | "unknown" | "unspecified" | "n/a")
    })
}

fn same_number(left: &Value, right: &Value) -> bool
{
    left == right || left.as_f64().zip(right.as_f64()).is_some_and(|(left,right)| left == right)
}

/// @brief 원문에서 확인할 조건을 표시하고 누락된 물성을 그대로 둔다.
pub(super) fn flags(record: &Value) -> Vec<&'static str>
{
    [
        (record["dk"].is_null(),"scalar_dk_missing"),
        (record["df"].is_null(),"scalar_df_missing"),
        (record["frequency_ghz"].is_null(),"dk_point_frequency_missing"),
        (missing(&record["method"]),"test_method_missing"),
        (missing(&record["axis"]),"measurement_axis_missing"),
        (present(&record["data_conflict"]),"published_source_conflict"),
        (present(&record["quality_flags"]),"source_specific_quality_flags"),
        (!present(&record["source_file"]),"local_source_file_unavailable"),
        (!record["df_frequency_ghz"].is_null() && !same_number(&record["df_frequency_ghz"],&record["frequency_ghz"]),
            "dk_df_frequency_not_shared"),
        (record["thickness_status"] == "invalid_nonpositive_source_ply_value","invalid_nonpositive_source_ply_value"),
        (record["manufacturer"] == "PCBWay" && record["laminated_group_rows"].as_f64().is_some_and(|rows| rows > 1.0)
            && record["thickness_mm"].is_null(),"group_thickness_not_individual_ply_thickness"),
        (present(&record["stackup_id"]) && record["thickness_mm"].is_null(),"individual_layer_thickness_missing"),
        (!record["relative_permeability"].is_null() && !same_number(&record["relative_permeability"],&json!(1)),
            "nonunit_relative_permeability"),
        (present(&record["method_scope_note"]),"method_scope_note_present"),
        (["df_comparison","df_limit_operator","dk_comparison"].iter().any(|field| present(&record[*field])),
            "value_comparison_qualifier_present"),
        (record["dataset_role"] == "fabricator_published_parameter","fabricator_planning_observation_not_as_built_measurement"),
    ].into_iter().filter_map(|(present,name)| present.then_some(name)).collect()
}

fn number<'a>(record: &'a Value, field: &str) -> Result<&'a Value>
{
    let value = &record[field];
    if !value.is_null() && !value.as_f64().is_some_and(f64::is_finite)
    {
        return Err(Error::Schema("물성의 수치 필드가 유효하지 않습니다."));
    }
    Ok(value)
}

fn hertz(ghz: &Value) -> Result<Value>
{
    const SCALE: i64 = 1_000_000_000;
    if ghz.is_null()
    {
        return Ok(Value::Null);
    }
    if let Some(value) = ghz.as_i64()
    {
        if let Some(hertz) = value.checked_mul(SCALE)
        {
            return Ok(json!(hertz));
        }
    }
    else if let Some(value) = ghz.as_u64()
    {
        if let Some(hertz) = value.checked_mul(SCALE as u64)
        {
            return Ok(json!(hertz));
        }
    }
    else if let Some(value) = ghz.as_f64()
    {
        let hertz = value*SCALE as f64;
        if hertz.is_finite()
        {
            return Ok(json!(hertz));
        }
    }
    Err(Error::Schema("주파수 단위 환산의 범위를 벗어났습니다."))
}

struct Projection<'a>
{
    record: &'a Value,
    max_chars: usize,
    truncated: BTreeSet<String>,
}

impl Projection<'_>
{
    fn text(&mut self, field: &str) -> Value
    {
        let value = &self.record[field];
        if value.is_null()
        {
            return Value::Null;
        }
        match value.as_str()
        {
            Some(text) if text.chars().count() <= self.max_chars => value.clone(),
            Some(text) =>
            {
                self.truncated.insert(field.to_owned());
                json!(text.chars().take(self.max_chars).collect::<String>())
            }
            None =>
            {
                self.truncated.insert(field.to_owned());
                Value::Null
            }
        }
    }

    fn frequency(&mut self, prefix: &str, scope: &str, ranges: bool) -> Result<Value>
    {
        let point = number(self.record,&format!("{prefix}frequency_ghz"))?;
        let lower = if ranges {number(self.record,"frequency_min_ghz")?} else {&Value::Null};
        let upper = if ranges {number(self.record,"frequency_max_ghz")?} else {&Value::Null};
        Ok(json!({"scope":scope,"point_ghz":point,"minimum_ghz":lower,"maximum_ghz":upper,
            "point_hz":hertz(point)?,"minimum_hz":hertz(lower)?,"maximum_hz":hertz(upper)?,
            "text":self.text(&format!("{prefix}frequency_text"))}))
    }

    fn property(&mut self, name: &str) -> Result<Value>
    {
        let scalar = number(self.record,name)?;
        let minimum = number(self.record,&format!("{name}_min"))?;
        let maximum = number(self.record,&format!("{name}_max"))?;
        let comparison = self.text(&format!("{name}_comparison"));
        let df = name == "df";
        let operator = if df {self.text("df_limit_operator")} else {Value::Null};
        let text = self.text(&format!("{name}_text"));
        let range = !minimum.is_null() || !maximum.is_null();
        let representation = if present(&comparison) || present(&operator)
        {
            "qualified"
        }
        else
        {
            match (!scalar.is_null(),range,present(&text))
            {
                (true,true,_) => "scalar_and_range",
                (true,false,_) => "scalar",
                (false,true,_) => "range",
                (false,false,true) => "text_only",
                _ => "missing",
            }
        };
        let scope = if df {"explicit_df"} else {"record"};
        Ok(json!({"value":{"representation":representation,"scalar":scalar,"minimum":minimum,"maximum":maximum,
            "comparison":comparison,"limit_operator":operator,"text":text,"unit":"1"},
            "frequency":self.frequency(if df {"df_"} else {""},scope,!df)?,
            "method":{"value":self.text(if df {"df_method"} else {"method"}),"scope":scope}}))
    }
}

/// @brief Dk와 명시 Df의 주파수·시험 조건을 별도 값으로 보존한다.
pub(super) fn properties(record: &Value) -> Result<String>
{
    for max_chars in [128,64]
    {
        let mut view = Projection {record,max_chars,truncated:BTreeSet::new()};
        let properties = json!({"dk":view.property("dk")?,"df":view.property("df")?});
        let mut context = Map::new();
        context.insert("frequency".to_owned(),view.frequency("","record_not_automatically_assigned_to_df",true)?);
        for field in ["method","axis","value_type","material_form","glass_style","construction","conditioning"]
        {
            context.insert(field.to_owned(),view.text(field));
        }
        for field in ["thickness_mm","resin_content_pct","temperature_c","relative_humidity_pct"]
        {
            context.insert(field.to_owned(),number(record,field)?.clone());
        }
        let source = json!({"record_id":view.text("record_id"),"source_id":view.text("source_id"),
            "source_location":view.text("source_location")});
        let output = json!({"schema":"rfad.catalog.properties/0.1","readiness":"not_assessed",
            "properties":properties,"record_context":context,"source":source,"truncated_fields":view.truncated,
            "raw_json_is_authoritative":true});
        let raw = encoded(&output)?;
        if raw.len() <= MAX_PROPERTY_BYTES
        {
            return Ok(raw);
        }
    }
    Err(Error::Resource("물성 표시 DTO의 크기가 허용 범위를 초과했습니다."))
}
