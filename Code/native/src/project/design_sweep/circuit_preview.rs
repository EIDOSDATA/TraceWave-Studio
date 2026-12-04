//! @brief 현재 개정의 봉인 회로와 복소 부하에서 외부 스윕 후보를 검토한다.

use super::*;
use super::preview_input::{CircuitSweepInput, fields, identity};
use crate::project::network_import::{sweep_value_text, validate_sweep_circuit};

pub(super) const PAGE_SIZE: usize = 25;
const EXCLUDED_EXTENSIONS: &[&str] = &["rfad.network-library","rfad.precision-origin","rfad.template-origin",
    "rfad.pcb-selection","rfad.sweep-selection","rfad.measurement"];

/// @brief 검토와 봉인이 같은 정규 정의와 원래 회로·자료를 사용한다.
pub(super) struct PreparedCircuitSweep
{
    pub review: Value,
    pub document: Value,
    pub specification: Value,
    pub network: Value,
    pub engine: Value,
}

impl Project
{
    /// @brief 원문을 수정하거나 새 파일을 쓰지 않고 외부 회로 후보를 순서대로 검사한다.
    pub(crate) fn preview_design_sweep(&self, input: &Value) -> Result<Value>
    {
        Ok(self.prepare_design_sweep(input)?.review)
    }

    pub(super) fn prepare_design_sweep(&self, input: &Value) -> Result<PreparedCircuitSweep>
    {
        if identity(&input["expected_revision"])? != self.head()
        {
            return Err(Error::Conflict("연구 입력의 기준 개정이 바뀌었습니다. 다시 조회하십시오."));
        }
        let document = self.read_revision(self.head())?;
        self.prepare_sweep_from_revision(document,&input["specification"])
    }

    /// @brief 과거 스냅샷과 현재 개정에 동일한 후보 검토 절차를 적용한다.
    pub(super) fn prepare_sweep_from_revision(&self, document: Value, raw: &Value) -> Result<PreparedCircuitSweep>
    {
        super::preview_input::validate_contract(raw)?;
        match raw["type"].as_str()
        {
            Some("circuit_sweep") => {}
            Some("grid_sweep" | "numerical_study") =>
            {
                return Err(Error::Unsupported("현재 설계 스윕 후보 검토는 외부 회로 축을 지원합니다."));
            }
            _ => return Err(Error::Unsupported("지원하지 않는 연구 종류입니다.")),
        }
        let selection = &raw["network"];
        if !fields(selection,&["dataset_id","circuit_id"],&[])
        {
            return Err(Error::Schema("회로 스윕에는 원래 복소 자료와 회로 ID가 필요합니다."));
        }
        let data_id = identity(&selection["dataset_id"])?;
        let circuit_id = identity(&selection["circuit_id"])?;
        let network = self.design_sweep_circuit(&document,data_id,circuit_id)?;
        let circuit = &network["circuit"];
        let specification = CircuitSweepInput::parse(raw,&document,circuit)?;
        let mut first_page = Vec::new();
        let mut keys = BTreeMap::new();
        let mut invalid = 0;
        let mut duplicates = 0;
        let mut reasons: Vec<Value> = Vec::new();
        let physical_model = physical_model(&document)?;
        for ordinal in 0..specification.count
        {
            let (mut row,_) = planned_circuit_row(&specification,circuit,&document,&physical_model,ordinal)?;
            if row["validation_status"] == "invalid"
            {
                invalid += 1;
                let diagnostic = &row["diagnostics"][0];
                let code = &diagnostic["code"];
                if let Some(existing) = reasons.iter_mut().find(|reason| reason["code"] == *code)
                {
                    existing["count"] = json!(existing["count"].as_u64().expect("같은 진단 건수") + 1);
                }
                else
                {
                    reasons.push(json!({"code":code,"count":1,"first_ordinal":ordinal,"message":diagnostic["message_ko"]}));
                }
            }
            else
            {
                let key = row["evaluation_key"].as_str().expect("유효한 후보의 계산 키").to_owned();
                let first = *keys.entry(key).or_insert(ordinal);
                if first != ordinal
                {
                    duplicates += 1;
                    row["duplicate_of"] = json!(first);
                }
            }
            if ordinal < PAGE_SIZE
            {
                first_page.push(row);
            }
        }
        let engine = sweep_engine();
        let fingerprint = canonical_hash(&json!({"profile":DESIGN_SWEEP_PROFILE,"base":canonical_hash(&document)?,
            "input":raw,"normalized":specification.normalized,"network":network,"runtime_identity":null,"engine_identity":engine}))?;
        let review = bounded(json!({"profile":DESIGN_SWEEP_PROFILE,"project_id":self.id(),"revision_id":document["revision_id"],"review_hash":fingerprint,
            "can_create":true,"candidate_count":specification.count,"counts":{"total":specification.count,
                "valid":specification.count-invalid,"invalid":invalid,"unsupported":0,"duplicates":duplicates},
            "candidates":first_page,"reason_counts":reasons,"next_offset":(specification.count > PAGE_SIZE).then_some(PAGE_SIZE),
            "diagnostics":[],"budget_estimate":{"kind":"candidate_count_only_plans_checked_lazily","native_solves":0,
                "native_budget_insufficient":false,"ram_bytes":null,"disk_bytes":null,
                "note":"실행 직전 후보별 실제 계획의 자원 추정치를 검사합니다. 전체 RAM/디스크 사용량 예측은 미확립입니다."},
            "source_preserved":true,"physical_validation":"not_established"}))?;
        Ok(PreparedCircuitSweep {review,document,specification:specification.normalized,network,engine})
    }
}

/// @brief 검토와 실행이 같은 실제 네이티브 계산·검토 원문을 고정한다.
pub(super) fn sweep_engine() -> Value
{
    json!({"definition":circuit_engine(),"sources":{
        "circuit_preview.rs":sha256(include_bytes!("circuit_preview.rs")),
        "preview_input.rs":sha256(include_bytes!("preview_input.rs")),
        "execution.rs":sha256(include_bytes!("execution.rs")),
        "circuit.rs":sha256(include_bytes!("../network_import/circuit.rs")),
        "coupling.rs":sha256(include_bytes!("../network_import/circuit/coupling.rs")),
        "target.rs":sha256(include_bytes!("../network_page/target.rs"))}})
}

/// @brief 봉인된 입력의 한 후보를 재현하고 표시와 계산 원문을 함께 돌려준다.
pub(super) fn planned_circuit_row(input: &CircuitSweepInput, circuit: &Value, document: &Value, model: &Value,
    ordinal: usize) -> Result<(Value,Value)>
{
    let indices = input.indices(ordinal);
    let (mut row,modified) = circuit_row(input,circuit,ordinal,&indices)?;
    if let Some(diagnostic) = circuit_diagnostic(&modified)
    {
        row["validation_status"] = json!("invalid");
        row["diagnostics"] = json!([diagnostic]);
    }
    else
    {
        let physical_circuit = physical(&modified,document)?;
        row["evaluation_key"] = json!(canonical_hash(&json!({"profile":"rfad.sweep-evaluation/0.1","model":model,"settings":null,
            "circuit":physical_circuit,"network":input.normalized["network"]}))?);
    }
    Ok((row,modified))
}

fn circuit_row(input: &CircuitSweepInput, original: &Value, ordinal: usize, indices: &[usize]) -> Result<(Value, Value)>
{
    let axes = input.normalized["variables"].as_array().expect("검증한 외부 스윕 축");
    let mut circuit = original.clone();
    let elements = circuit["elements"].as_array_mut().ok_or(Error::Integrity("회로 요소 목록이 없습니다."))?;
    let mut values = Vec::with_capacity(axes.len());
    for (axis,index) in axes.iter().zip(indices.iter().copied())
    {
        let value = &axis["values"][index];
        let element = elements.iter_mut().find(|row| row["id"] == axis["id"])
            .ok_or(Error::Conflict("축 소자가 기준 회로에 없습니다."))?;
        let name = element["name"].as_str().ok_or(Error::Integrity("원래 회로의 소자 이름이 없습니다."))?;
        let (field,label,text,unit) = if axis["kind"] == "circuit_state"
        {
            let text = match value.as_str()
            {
                Some("connected") => "연결",
                Some("open") => "개방",
                Some("short") => "단락",
                Some("dnp") => "미실장",
                _ => return Err(Error::Integrity("외부 스윕 상태가 검토 중 바뀌었습니다.")),
            };
            ("state",format!("{name} 실장 상태"),text.to_owned(),json!(""))
        }
        else
        {
            ("value",format!("{name} 값"),sweep_value_text(value)?,value["display_unit"].clone())
        };
        element[field] = value.clone();
        values.push(json!({"kind":axis["kind"],"id":axis["id"],"index":index,"value":value,
            "name":label,"unit":unit,"text":text}));
    }
    let row = json!({"ordinal":ordinal,"indices":indices,"values":values,"evaluation_key":null,
        "validation_status":"valid","state":"planned","outcome":"not_evaluated","diagnostics":[],"attempts":[],"results":{}});
    Ok((row,circuit))
}

fn circuit_diagnostic(circuit: &Value) -> Option<Value>
{
    let found = circuit["elements"].as_array()?.iter().enumerate().find_map(|(index,element)| {
        let value = &element["value"];
        let (message,code) = if value["value_si"].as_f64().is_some_and(|number| number <= 0.)
        {
            ("연결 소자값은 양수이며 open/short는 별도 상태로 지정하십시오.","E_SCHEMA")
        }
        else if value["value_si"].is_null() && value["status"] != "missing"
        {
            ("미정 소자값은 missing 상태로 보존하십시오.","E_SCHEMA")
        }
        else
        {
            return None;
        };
        Some((code,message,format!("circuit.elements.{index}.value")))
    });
    let found = found.or_else(|| {
        validate_sweep_circuit(circuit).err().map(|error| match error {
            Error::Resource(_) => ("E_RESOURCE","회로 정의 32 KiB 상한을 초과했습니다.","circuit".to_owned()),
            _ => ("E_UNIT","소자 표시 단위를 유한값으로 표현할 수 없습니다.","circuit".to_owned()),
        })
    }).or_else(|| {
        circuit["elements"].as_array()?.iter().enumerate().find_map(|(index,element)| {
            (element["state"] == "connected" && element["value"]["value_si"].is_null())
                .then(|| ("E_CONFLICT","연결한 회로 소자의 값이 미정입니다.",format!("circuit.elements.{index}.value")))
        })
    });
    found.map(|(code,message,field)| json!({"code":code,"severity":"blocking","message_ko":message,"entity_ids":[],"field_paths":[],
        "details":{"field_path":field},"suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],"recoverable":true}))
}

pub(super) fn physical_model(document: &Value) -> Result<Value>
{
    let mut model = json!({"extensions":{}});
    for key in ["schema_version","frames","board","materials","stackup","nets","geometry","ports","environment"]
    {
        model[key] = physical(&document[key],document)?;
    }
    if document["pcb"]["holes"].as_array().is_some_and(|rows| !rows.is_empty())
    {
        model["mechanical_holes"] = physical(&document["pcb"]["holes"],document)?;
    }
    if let Some(extensions) = document["extensions"].as_object()
    {
        for (key,value) in extensions
        {
            if !EXCLUDED_EXTENSIONS.contains(&key.as_str())
            {
                model["extensions"][key] = physical(value,document)?;
            }
        }
    }
    Ok(model)
}

fn physical(value: &Value, document: &Value) -> Result<Value>
{
    if fields(value,&["parameter_id"],&[])
    {
        let id = value["parameter_id"].as_str().ok_or(Error::Integrity("수량 참조 ID가 유효하지 않습니다."))?;
        let quantity = document["parameters"].get(id).and_then(|parameter| parameter.get("quantity"))
            .filter(|quantity| quantity.get("value_si").is_some()).ok_or(Error::Integrity("매개변수에 고정 수량이 없습니다."))?;
        return physical(quantity,document);
    }
    if fields(value,&["value_si","dimension","display_unit","status","source_refs"],&[])
    {
        let state = if value["value_si"].is_null() { value["status"].clone() } else { json!("numeric") };
        return Ok(json!({"dimension":value["dimension"],"value_si":value["value_si"],"state":state}));
    }
    match value
    {
        Value::Object(fields) => fields.iter().filter(|(key,_)| !matches!(key.as_str(),"name" | "source_ref" | "source_refs" | "assumptions"))
            .map(|(key,child)| Ok((key.clone(),physical(child,document)?))).collect::<Result<_>>().map(Value::Object),
        Value::Array(items) => items.iter().map(|item| physical(item,document)).collect::<Result<_>>().map(Value::Array),
        _ => Ok(value.clone()),
    }
}
