//! @brief 외부 이상 RLC의 불변 정의와 원래 단위·출처를 저장한다.

mod coupling;
pub(in crate::project) use coupling::calculate_sweep_network;

use super::*;
use crate::project::network_math::{CONDITION_LIMIT, RESIDUAL_LIMIT};

const DEFINITION_SCHEMA: &str = "rfad.ideal-rlc/0.1";

/// @brief 기존 회로 계산과 연구 조회가 동일한 네이티브 엔진을 식별한다.
pub(in crate::project) fn circuit_engine() -> Value
{
    json!({"name":"tracewave-native-ideal-rlc","version":env!("CARGO_PKG_VERSION"),
        "runtime_checked":true,"available":true,"condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT})
}

/// @brief 후보 외부 회로에도 기존 원문 회로의 무결성과 상한을 적용한다.
pub(in crate::project) fn validate_sweep_circuit(definition: &Value) -> Result<()>
{
    validate_definition(definition).map_err(problem_error)
}

pub(super) fn validate_parameters(input: &Value) -> Result<()>
{
    if !has_fields(input, &["name", "definition"])
    {
        return Err(Error::Schema("회로 정의 작업에는 이름과 원래 정의가 필요합니다."));
    }
    Ok(())
}

pub(super) fn validate_apply_parameters(input: &Value) -> Result<()>
{
    if !has_fields(input, &["name", "dataset_id", "circuit_id"]) || ["dataset_id", "circuit_id"].iter().any(|id| {
        input[*id].as_str().is_none_or(|original| Uuid::parse_str(original).ok().is_none_or(|id| id.to_string() != original))
    })
    {
        return Err(Error::Schema("결합 이름과 원래 부하·회로 정의의 정규 UUID가 필요합니다."));
    }
    Ok(())
}

impl Project
{
    /// @brief 저장 개정의 회로 정의와 표시 수량을 원본과 함께 조회한다.
    pub fn network_library(&self, expected: Uuid) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("현재 개정으로 복소 자료 목록을 다시 조회하십시오."));
        }
        let document = self.read_revision(expected)?;
        let mut model = library(&document).map_err(problem_error)?;
        add_circuit_display(&mut model["circuits"])?;
        let targets = document["targets"].as_array().into_iter().flatten().map(|row| {
            json!({"id":row["id"],"name":row["name"],"revision_id":row["revision_id"],"port_id":row["port_id"],
                "reference_impedance":row["reference_impedance"],"reference_plane":row["reference_plane"]})
        }).collect::<Vec<_>>();
        let ports = document["ports"].as_array().into_iter().flatten().map(|row| {
            json!({"id":row["id"],"name":row["name"],"reference_plane":row["reference_plane"]})
        }).collect::<Vec<_>>();
        let mut solver_results = Vec::new();
        for job in self.state.jobs.values().filter(|job| {
            job.state() == "completed" && matches!(job.operation, Operation::SolverRun {..})
        })
        {
            let operation = job.events.last().and_then(|event| event.get("operation_result"))
                .ok_or(Error::Integrity("완료 해석의 게시 기록이 없습니다."))?;
            let network = self.verified_solver_dataset(job, operation)?;
            let frequencies = network["frequency_hz"].as_array().ok_or(Error::Integrity("해석 주파수 축이 없습니다."))?;
            solver_results.push(json!({"artifact_id":job.run_id,"snapshot":operation["snapshot"],"profile":operation["profile"],
                "sample_count":frequencies.len(),"physics_validation_state":"not_validated"}));
        }
        let mut result = json!({"profile":IMPORT_PROFILE,"project_id":self.id(),"revision_id":expected,"targets":targets,
            "ports":ports,"solver_results":solver_results,"physical_validation":"not_established",
            "limits":{"records_per_kind":32,"source_bytes":MAX_IMPORT_BYTES,"ports":12,"samples":1001,"page_size":201}});
        result.as_object_mut().expect("자료 목록 응답 객체가 필요합니다.")
            .extend(model.as_object().expect("자료 목록 원문 객체가 필요합니다.").clone());
        if canonical_bytes(&result)?.len() > 256 * 1024
        {
            return Err(Error::Resource("네트워크 자료 목록이 공개 응답 상한을 초과했습니다."));
        }
        Ok(result)
    }

    /// @brief 스윕에 필요한 고정 복소 자료와 회로 정의만 원래 파일에서 읽는다.
    pub(in crate::project) fn design_sweep_network_inputs(&self, document: &Value) -> Result<(Value,Vec<Value>)>
    {
        let mut model = library(document).map_err(problem_error)?;
        let mut circuits = model["circuits"].take();
        add_circuit_display(&mut circuits)?;
        let mut datasets = Vec::new();
        for entry in model["datasets"].as_array_mut().into_iter().flatten()
        {
            let data = self.read_network_source(entry)?;
            let description = NetworkPage::decode(&data)?.descriptor(&data);
            let mut overview = json!({"full_conditions_method":"network.get"});
            for key in ["parameter_kind","unit","port_ids","port_names","wave_definition","phasor_convention",
                "reference_planes","port_modes","current_orientation","sample_count","frequency_min_hz","frequency_max_hz",
                "z0_ohm","z0_frequency_dependent"]
            {
                overview[key] = description[key].clone();
            }
            entry["descriptor"] = overview;
            datasets.push(entry.take());
        }
        Ok((circuits,datasets))
    }

    /// @brief 현재 개정의 외부 회로와 복소 자료 식별자를 실제 봉인 원문에 연결한다.
    pub(in crate::project) fn design_sweep_circuit(&self, document: &Value, dataset: Uuid, circuit: Uuid) -> Result<Value>
    {
        let model = library(document).map_err(problem_error)?;
        let entry = model["datasets"].as_array().into_iter().flatten().find(|row| row["id"] == json!(dataset))
            .ok_or(Error::Conflict("현재 프로젝트에 선택한 자료가 없습니다."))?;
        let definition = model["circuits"].as_array().into_iter().flatten().find(|row| row["id"] == json!(circuit))
            .map(|row| &row["definition"]).ok_or(Error::Conflict("현재 프로젝트에 선택한 회로 정의가 없습니다."))?;
        validate_sweep_circuit(definition)?;
        let data = self.read_network_source(entry)?;
        let descriptor = NetworkPage::decode(&data)?.descriptor(&data);
        Ok(json!({"dataset":entry["dataset"],"entry":entry,"circuit":definition,"descriptor":descriptor}))
    }

    /// @brief 현재 개정을 확인하고 표시 단위 변경과 사용자 원문을 구분한다.
    pub fn network_quantity(&self, input: &Value) -> Result<Value>
    {
        let expected: Uuid = serde_json::from_value(input["expected_revision"].clone())?;
        if expected != self.head()
        {
            return Err(Error::Conflict("현재 개정으로 수량을 다시 확인하십시오."));
        }
        let mut original = quantity::input(&input["quantity"], None).map_err(problem_error)?;
        original["display_unit"] = input["display_unit"].clone();
        let text = quantity::display(&original, None).map_err(problem_error)?;
        let result = json!({"profile":IMPORT_PROFILE,"quantity":original,"text":text,"unit":input["display_unit"]});
        if canonical_bytes(&result)?.len() > 256 * 1024
        {
            return Err(Error::Resource("수량과 출처가 공개 응답 상한을 초과했습니다."));
        }
        Ok(result)
    }

    /// @brief GPUI가 검토한 외부 회로 정의를 편집 개정에 한 번만 게시한다.
    pub fn apply_circuit_definition_review(&mut self, input: &Value, review: &str, command: Uuid) -> Result<Value>
    {
        if input["operation"] != "circuit_save"
        {
            return Err(Error::Unsupported("외부 회로 정의의 검토가 필요합니다."));
        }
        let (id, revision) = self.apply_reviewed_network_record(input, review, command, b"tracewave-circuit-definition")?;
        Ok(json!({"circuit_id":id,"revision_id":revision}))
    }

    /// @brief 검토한 고정 부하 결합을 게시하고 그대로 다시 열 결과 선택을 반환한다.
    pub fn apply_circuit_application_review(&mut self, input: &Value, review: &str, command: Uuid) -> Result<Value>
    {
        if input["operation"] != "circuit_apply"
        {
            return Err(Error::Unsupported("고정 부하에 대한 외부 회로 결합 검토가 필요합니다."));
        }
        let (id, revision) = self.apply_reviewed_network_record(input,review,command,b"tracewave-circuit-application")?;
        Ok(json!({"kind":"network","dataset_id":id,"revision_id":revision,"snapshot_id":null}))
    }

    pub(super) fn prepare_circuit_definition(&self, document: &Value, parameters: &Value, base: &str)
        -> Result<Candidate<NetworkCandidate>>
    {
        let prepared = (|| {
            checked_name(&parameters["name"], "name")?;
            let definition = normalize_definition(&parameters["definition"])?;
            let display = circuit_display(&definition)?;
            let model = library(document)?;
            Ok::<_, Problem>((definition, display, model))
        })();
        let (definition, display, mut model) = match prepared
        {
            Ok(prepared) => prepared,
            Err(problem) => return Ok(Err(problem)),
        };
        let seed = canonical_hash(&json!({"base":base,"operation":"circuit_save","parameters":parameters}))?;
        let id = Uuid::new_v5(&self.id(), format!("network:{seed}").as_bytes());
        let entry = json!({"id":id,"name":parameters["name"],"created_revision":self.head(),"definition":definition});
        if let Err(problem) = add_record(&mut model, "circuits", entry)?
        {
            return Ok(Err(problem));
        }
        let (engine, files) = self.circuit_sources()?;
        let output = json!({"record_id":id,"descriptor":null,"page":null,"assessment":null,
            "diagnostics":[],"engine":engine,"circuit_display":display});
        Ok(Ok(NetworkCandidate {library:model, output, files}))
    }

    fn circuit_sources(&self) -> Result<(Value, BTreeMap<String, Vec<u8>>)>
    {
        let manifest = json!({"schema":"tracewave.native-circuit-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":{"network_import.rs":sha256(include_bytes!("../network_import.rs")),
                "circuit.rs":sha256(include_bytes!("circuit.rs")),
                "quantity.rs":sha256(include_bytes!("quantity.rs")),
                "circuit/coupling.rs":sha256(include_bytes!("circuit/coupling.rs")),
                "circuit/coupling/input.rs":sha256(include_bytes!("circuit/coupling/input.rs")),
                "network_math.rs":sha256(include_bytes!("../network_math.rs"))}});
        let bytes = canonical_bytes(&manifest)?;
        let path = format!("{}/host-calculation-sources/{}.json", self.api_path()?, sha256(&bytes));
        let engine = json!({"host_identity_hash":canonical_hash(&manifest)?,"host_source":reference(&path,&bytes)});
        Ok((engine, BTreeMap::from([(path, bytes)])))
    }
}

fn normalize_definition(original: &Value) -> Candidate<Value>
{
    if !has_fields(original, &["schema", "name", "em_scope", "input_reference_plane", "load_reference_plane",
        "elements", "source_refs", "assumptions"])
    {
        return Err(Problem::new("E_SCHEMA", "회로 정의의 기준면, 요소 또는 출처 필드가 다릅니다.", "definition"));
    }
    let Some(elements) = original["elements"].as_array().filter(|rows| rows.len() <= 16) else
    {
        return Err(Problem::new("E_SCHEMA", "회로 입력은 최대 16개 소자 목록이 필요합니다.", "definition.elements"));
    };
    let mut normalized = original.clone();
    let mut converted = Vec::with_capacity(elements.len());
    for source in elements
    {
        let mut element = source.clone();
        let (dimension, _) = component(&element["kind"])
            .ok_or(Problem::new("E_SCHEMA", "R/L/C 소자 입력이 유효하지 않습니다.", "definition.elements"))?;
        element["value"] = quantity::input(element.get("value")
            .ok_or(Problem::new("E_SCHEMA", "회로 소자의 수량 필드가 필요합니다.", "definition.elements"))?, Some(dimension))?;
        converted.push(element);
    }
    normalized["elements"] = json!(converted);
    validate_definition(&normalized)?;
    Ok(normalized)
}

fn validate_definition(definition: &Value) -> Candidate<()>
{
    if !has_fields(definition, &["schema", "name", "em_scope", "input_reference_plane", "load_reference_plane",
        "elements", "source_refs", "assumptions"])
    {
        return Err(Problem::new("E_SCHEMA", "회로 정의의 기준면, 요소 또는 출처 필드가 다릅니다.", "definition"));
    }
    if definition["schema"] != DEFINITION_SCHEMA || definition["em_scope"] != "outside_em"
    {
        return Err(Problem::new("E_UNSUPPORTED", "명시적 EM 외부 이상 RLC만 지원합니다.", "definition"));
    }
    text(&definition["name"], "definition.name", 256)?;
    for plane in ["input_reference_plane", "load_reference_plane"]
    {
        if !definition[plane].is_null()
        {
            text(&definition[plane], "definition.reference_plane", 4096)?;
        }
    }
    text_list(&definition["source_refs"], "definition.source_refs")?;
    text_list(&definition["assumptions"], "definition.assumptions")?;
    let elements = definition["elements"].as_array().filter(|items| (1..=16).contains(&items.len()))
        .ok_or(Problem::new("E_RESOURCE", "직렬/병렬 요소는 1~16개여야 합니다.", "definition.elements"))?;
    let mut ids = std::collections::BTreeSet::new();
    for element in elements
    {
        if !has_fields(element, &["id", "name", "connection", "kind", "state", "value", "source_refs"])
        {
            return Err(Problem::new("E_SCHEMA", "회로 요소의 연결, 상태, 수량 또는 출처 필드가 다릅니다.", "definition.elements"));
        }
        let id = element["id"].as_str().and_then(|original| Uuid::parse_str(original).ok().filter(|id| id.to_string() == original))
            .ok_or(Problem::new("E_SCHEMA", "회로 요소의 정규 UUID가 필요합니다.", "definition.elements.id"))?;
        if !ids.insert(id)
        {
            return Err(Problem::new("E_CONFLICT", "회로 요소 ID가 중복됩니다.", "definition.elements.id"));
        }
        text(&element["name"], "definition.elements.name", 256)?;
        if !matches!(element["connection"].as_str(), Some("series" | "shunt"))
            || !matches!(element["state"].as_str(), Some("connected" | "open" | "short" | "dnp"))
        {
            return Err(Problem::new("E_UNSUPPORTED", "지원하는 직렬/병렬 연결과 소자 상태가 필요합니다.", "definition.elements"));
        }
        let (dimension, _) = component(&element["kind"])
            .ok_or(Problem::new("E_UNSUPPORTED", "현재 이상 R/L/C만 지원합니다.", "definition.elements.kind"))?;
        let value = &element["value"];
        quantity::display(value, Some(dimension))?;
        if value["value_si"].as_f64().is_some_and(|number| number <= 0.0)
            || (value["value_si"].is_null() && value["status"] != "missing")
        {
            return Err(Problem::new("E_SCHEMA", "회로 값은 양수 또는 명시한 미정 수량으로 보존하십시오.", "definition.elements.value"));
        }
        text_list(&element["source_refs"], "definition.elements.source_refs")?;
    }
    if canonical_bytes(definition).map_or(true, |bytes| bytes.len() > 32 * 1024)
    {
        return Err(Problem::new("E_RESOURCE", "회로 정의가 32 KiB 상한을 초과했습니다.", "definition"));
    }
    Ok(())
}

fn add_circuit_display(circuits: &mut Value) -> Result<()>
{
    let rows = circuits.as_array_mut().ok_or(Error::Integrity("회로 정의 목록의 형식이 다릅니다."))?;
    for row in rows
    {
        row["display"] = circuit_display(&row["definition"]).map_err(problem_error)?;
    }
    Ok(())
}

fn circuit_display(definition: &Value) -> Candidate<Value>
{
    let mut display = definition.clone();
    let elements = display["elements"].as_array_mut()
        .ok_or(Problem::new("E_SCHEMA", "보존 회로의 요소가 없습니다.", "definition.elements"))?;
    for element in elements
    {
        let (dimension, units) = component(&element["kind"])
            .ok_or(Problem::new("E_UNSUPPORTED", "현재 이상 R/L/C만 지원합니다.", "definition.elements.kind"))?;
        element["value_text"] = json!(quantity::display(&element["value"], Some(dimension))?);
        element["value_unit"] = element["value"]["display_unit"].clone();
        element["allowed_units"] = json!(units);
    }
    Ok(display)
}

fn component(kind: &Value) -> Option<(&'static str, &'static [&'static str])>
{
    match kind.as_str()
    {
        Some("R") => Some(("impedance", &["ohm", "kohm"])),
        Some("L") => Some(("inductance", &["H", "uH", "nH"])),
        Some("C") => Some(("capacitance", &["F", "uF", "nF", "pF"])),
        _ => None,
    }
}

fn text(value: &Value, field: &'static str, max: usize) -> Candidate<()>
{
    if value.as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > max || text.chars().any(|ch| ch < ' '))
    {
        return Err(Problem::new("E_SCHEMA", "제어 문자 없는 유한 문자열이 필요합니다.", field));
    }
    Ok(())
}

fn text_list(value: &Value, field: &'static str) -> Candidate<()>
{
    let items = value.as_array().filter(|items| items.len() <= 128)
        .ok_or(Problem::new("E_RESOURCE", "출처 또는 가정 목록은 최대 128개여야 합니다.", field))?;
    for item in items
    {
        if item.as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > 1024 || text.contains('\0'))
        {
            return Err(Problem::new("E_SCHEMA", "보존할 출처 또는 가정 문자열이 유효하지 않습니다.", field));
        }
    }
    Ok(())
}
