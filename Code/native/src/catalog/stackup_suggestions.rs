//! @brief 검증한 제조업체 적층에서 수용 가능한 물성 제안을 읽기 전용으로 제공한다.

use super::{Catalog, Error, Result, Value, adoption_reasons, json, missing_condition, property_conditions};
use super::{build::stable_id, stackup::stackup_source, stackup_match::{self, LayerMatch}};
use crate::canonical::catalog_bytes;
use crate::pcb_selection::TOTAL_TAN_DELTA_MODEL;
use std::collections::BTreeMap;

const MAX_PAGE: usize = 8;
const MAX_REPLY: usize = 128 * 1024;

impl Catalog
{
    /// @brief 적층 초안과 띄워 볼 층의 물성 및 시험 조건을 같은 카탈로그 개정에서 읽는다.
    pub(crate) fn stackup_suggestions(&self, input: &Value) -> Result<Value>
    {
        if !input.as_object().is_some_and(|input| input.contains_key("source")
            && input.keys().all(|key| matches!(key.as_str(), "source" | "offset" | "limit")))
        {
            return Err(Error::Schema("적층 제안에는 source와 선택적 offset, limit만 허용합니다."));
        }
        let reference = &input["source"];
        let source = stackup_source(reference)?;
        let mut reader = self.selection_reader(source.catalog)?;
        if source.template
        {
            let (template,components) = reader.template(source.id)?;
            reader.reserve_template(&template,&components)?;
            let draft = reader.native_draft_from(&template,&components)?;
            let page = Page::parse(input, layers(&draft).len())?;
            let records = stackup_match::native_observations(&mut reader,&template)?;
            let matches = stackup_match::native_matches(&template,&components,&records,layers(&draft))?;
            return build(reference, draft, page, |key| {
                matches.get(key).ok_or(Error::Integrity("적층 초안에 대응하는 물성 후보가 없습니다."))
            });
        }
        let draft = reader.observation_draft(source.id)?;
        let page = Page::parse(input, layers(&draft).len())?;
        let record = reader.complete_row(true, source.id)?;
        let matched = stackup_match::observation_match(&record);
        build(reference, draft, page, |_| Ok(&matched))
    }
}

struct Page
{
    offset: usize,
    limit: usize,
}

impl Page
{
    fn parse(input: &Value, total: usize) -> Result<Self>
    {
        let integer = |key: &str, default: usize| {
            input.get(key).map_or(Some(default), |value| value.as_u64().and_then(|n| usize::try_from(n).ok()))
        };
        let offset = integer("offset",0).filter(|&n| n <= total)
            .ok_or(Error::Schema("물성 제안의 페이지 시작 위치가 올바르지 않습니다."))?;
        let limit = integer("limit",MAX_PAGE).filter(|n| (1..=MAX_PAGE).contains(n))
            .ok_or(Error::Schema("물성 제안은 한 페이지에 1~8개 층을 요청할 수 있습니다."))?;
        Ok(Self {offset,limit})
    }
}

fn build<'a>(source: &Value, draft: Value, page: Page,
    matched: impl Fn(&str) -> Result<&'a LayerMatch<'a>>) -> Result<Value>
{
    let total = layers(&draft).len();
    let mut rows = Vec::new();
    for layer in layers(&draft).iter().skip(page.offset).take(page.limit)
    {
        let key = layer["key"].as_str().ok_or(Error::Integrity("적층 초안의 층 식별자가 필요합니다."))?;
        let (properties, material) = if layer["role"] == "dielectric"
        {
            let matched = matched(key)?;
            let properties = json!({"epsilon_r": propose(matched,"dk"), "tan_delta": propose(matched,"df")});
            let material = material(source,layer,&properties)?;
            (properties,material)
        }
        else
        {
            let value = missing("유전체 제안 대상 아님.","unsupported",&[]);
            (json!({"epsilon_r":value,"tan_delta":value}),Value::Null)
        };
        let notes: Vec<_> = draft["issues"].as_array().into_iter().flatten()
            .filter(|issue| issue["layer_keys"].as_array().is_some_and(|keys| keys.contains(&layer["key"])))
            .map(|issue| &issue["message"]).collect();
        rows.push(json!({"layer_key":key,"name":layer["name"],"role":layer["role"],
            "thickness_mm":layer["thickness_mm"],"thickness_state":layer["status"],"thickness_basis":layer["thickness_basis"],
            "properties":properties,"material_spec":material,"notes":notes}));
    }
    let mut result = json!({"schema":"rfad.pcb-stackup-suggestions/0.1","source":source,"issues":draft["issues"],"draft":draft,
        "layers":rows,"readiness":"not_assessed","offset":page.offset,"total_count":total,
        "returned_count":0,"next_offset":null,"limited_by_bytes":false});
    loop
    {
        let count = result["layers"].as_array().map_or(0, Vec::len);
        let end = page.offset + count;
        result["returned_count"] = json!(count);
        result["next_offset"] = json!((end < total).then_some(end));
        if catalog_bytes(&result)?.len() <= MAX_REPLY
        {
            return Ok(result);
        }
        if count <= 1
        {
            return Err(Error::Resource("적층과 한 층의 물성 제안이 응답 크기 상한을 초과했습니다."));
        }
        result["layers"].as_array_mut().expect("적층 제안 결과에는 층 배열이 필요합니다.").pop();
        result["limited_by_bytes"] = json!(true);
    }
}

fn layers(draft: &Value) -> &[Value]
{
    draft["layers"].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn material(source: &Value, layer: &Value, properties: &Value) -> Result<Value>
{
    let key = stable_id("suggested", &[source["catalog_id"].clone(),source["id"].clone(),layer["key"].clone()])?;
    let name = format!("{} - 적층 물성 제안",layer["name"].as_str().unwrap_or_default()).chars().take(256).collect::<String>();
    Ok(json!({"key":key,"name":name,"model":TOTAL_TAN_DELTA_MODEL,
        "model_reason":"총 Df 유전체 모델: 독립 전도도는 소비하지 않습니다.",
        "properties":{"epsilon_r":choice(&properties["epsilon_r"]),"tan_delta":choice(&properties["tan_delta"]),
            "conductivity":{"mode":"missing","reason":"미정 전도도 보존, 총 Df 모델에서 미소비."}},
        "validity_hz":{"min":null,"max":null,"reason":"모델 적용 대역은 미정입니다. 사용자가 별도로 지정해야 합니다."}}))
}

fn choice(property: &Value) -> Value
{
    let mut result = json!({"mode": if property["state"] == "published" {"catalog"} else {"missing"}, "reason":property["reason"]});
    if !property["record_id"].is_null()
    {
        result["record_id"] = property["record_id"].clone();
    }
    result
}

fn missing(reason: &str, state: &str, records: &[&str]) -> Value
{
    json!({"state":state,"value":null,"reason":reason,"conditions":{},"record_id":null,
        "candidate_record_ids":&records[..records.len().min(16)],"candidate_count":records.len(),"applicability":"not_assessed"})
}

/// @brief 출처별 조건과 원래 한계 표기를 보존하고 다음 명시 선택을 위한 값만 반환한다.
fn propose(matched: &LayerMatch<'_>, property: &str) -> Value
{
    let rows = match matched
    {
        LayerMatch::Records(rows) => rows,
        LayerMatch::Missing(reason) => return missing(reason,"missing",&[]),
        LayerMatch::Unsupported(reason) => return missing(reason,"unsupported",&[]),
    };
    let ids: Vec<_> = rows.iter().filter_map(|row| row.raw["record_id"].as_str()).collect();
    let [row] = rows.as_slice() else
    {
        return missing("같은 층에 대응하는 관측이 여러 개입니다. 조건을 확인하고 직접 선택하십시오.","ambiguous",&ids);
    };
    let source = &row.raw;
    let mut result = missing("원문에 해당 물성의 단일 수치가 없습니다.","missing",&ids);
    let mut conditions = property_conditions(source,property);
    let incomplete = ["frequency_ghz","method","axis"].iter().any(|key| missing_condition(&conditions[*key]));
    conditions["frequency_text"] = source[if property == "df" {"df_frequency_text"} else {"frequency_text"}].clone();
    if property == "dk"
    {
        conditions["frequency_min_ghz"] = source["frequency_min_ghz"].clone();
        conditions["frequency_max_ghz"] = source["frequency_max_ghz"].clone();
    }
    for field in ["value_type","dataset_role"]
    {
        conditions[field] = source[field].clone();
    }
    conditions.as_object_mut().expect("물성 시험 조건은 객체여야 합니다.").retain(|_,value| !value.is_null());
    result["record_id"] = source["record_id"].clone();
    result["conditions"] = conditions;
    result["source"] = json!({"publisher":row.publisher,"source_id":source["source_id"],
        "source_location":source["source_location"],"raw_sha256":row.digest});
    let blocks = adoption_reasons(source,property);
    result["review_reasons"] = json!(blocks);
    let scalar = &source[property];
    let valid = scalar.as_f64().is_some_and(|value| value.is_finite() && if property == "dk" {value > 0.0} else {value >= 0.0});
    if blocks.contains("published_source_conflict")
    {
        result["state"] = json!("ambiguous");
        result["reason"] = json!("원문에 충돌 표시가 있습니다. 자동으로 값을 선택하지 않았습니다.");
    }
    else if !blocks.is_empty()
    {
        result["state"] = json!("approximation_required");
        result["reason"] = json!("범위, 한정자 또는 물리 모델 조건이 있어 근사값과 이유를 직접 입력해야 합니다.");
        result["reported_value"] = if valid {scalar.clone()} else {Value::Null};
        let limits: BTreeMap<_,_> = ["_min","_max","_comparison","_limit_operator"].into_iter()
            .map(|suffix| (suffix,source[format!("{property}{suffix}")].clone())).collect();
        result["reported_limits"] = json!(limits);
    }
    else if valid
    {
        result["state"] = json!("published");
        result["value"] = scalar.clone();
        result["reason"] = json!(if incomplete {"동일 적층 층의 공개값. 해석 대역 적합성은 미평가입니다. 시험 조건에 미정 항목이 있습니다."}
            else {"동일 적층 층의 공개값. 해석 대역 적합성은 미평가입니다."});
    }
    else if !scalar.is_null()
    {
        result["reason"] = json!("원문 수치의 타입 또는 범위가 올바르지 않아 미정으로 유지했습니다.");
    }
    result
}
