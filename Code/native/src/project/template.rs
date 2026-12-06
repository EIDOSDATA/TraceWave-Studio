//! @brief 공개 내장 카드에서 원본을 수정하지 않고 명시 설계 후보를 생성한다.

use super::{Project, design_validation};

mod adoption;
mod context;
pub(super) use context::project_evidence_records;
mod layout;
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use uuid::Uuid;

mod geometry;
mod input;
mod port;

pub(crate) const PROFILE: &str = "rfad.template-candidate/0.2";
pub(crate) const METHODS: &[&str] = &["template.list", "template.get", "template.context", "template.layout_candidates", "template.synthesize"];
pub(crate) const APPLY: &str = "template.apply";
pub(crate) use adoption::{COMMAND as ARCHIVE_COMMAND, archive_changed_ids, archive_commands};
pub(super) use adoption::history_schema;
pub(crate) const CANDIDATE_FIELDS: &[&str] = &["expected_revision", "mode", "template", "instance_id",
    "target_refs", "binding", "explicit_inputs", "port"];
const ARC: &str = "builtin.explicit_arc";
const IFA: &str = "builtin.explicit_planar_ifa";
const G031: &str = "literature.g031_pca20006_arc";
const MONOPOLE: &str = "literature.g001_nwp008_monopole";
const PRINTED_IFA: &[&str] = &["literature.g008_an1088_ifa_62mil", "literature.g009_an1088_ifa_08mm"];
const ORIGIN_KEY: &str = "rfad.template-origin";
const ORIGIN_SCHEMA: &str = "rfad.template-origin/0.1";
const MAX_ORIGIN_BYTES: usize = 256 * 1024;
const MAX_RESULT_BYTES: usize = 256 * 1024;
const MAX_DOCUMENT_BYTES: usize = 24 * 1024 * 1024;
const MAX_INSTANCES: usize = 8;

type Draft<T> = std::result::Result<T, Issue>;

/// @brief 기존 카드 선언의 문헌 원문, 버전, 제한 및 정규 해시를 보존한다.
fn cards() -> &'static [Value]
{
    static CARDS: OnceLock<Vec<Value>> = OnceLock::new();
    CARDS.get_or_init(|| serde_json::from_str(include_str!("template/cards.json"))
        .expect("공개 RC10의 내장 카드 자료가 필요합니다."))
}

/// @brief 공개 합성·적용 및 출처 사본에 대한 실제 기능 범위를 보고한다.
pub(crate) fn capabilities() -> Value
{
    json!({"profile":PROFILE,"modes":["explicit_geometry","initial_estimate"],"preview_required":true,
        "atomic_apply":true,"source_copies_in_project":true,"geometry_generator":true,"seed_synthesizer":true,
        "seed_scope":"G001: ideal free-space quarter-wave or source-scoped nWP008 at 2.45 GHz; no RF performance solution",
        "physics_validated":false,"measurement_validated":false})
}

pub(crate) fn list() -> Value
{
    json!({"profile":PROFILE,"cards":cards(),"read_only":true})
}

pub(crate) fn get(identity: &Value, version: &Value) -> Result<Value>
{
    let card = lookup(identity,version).ok_or(Error::Unsupported("지원하지 않는 템플릿 또는 버전입니다."))?;
    Ok(json!({"profile":PROFILE,"card":card,"new_instance_id":Uuid::new_v4()}))
}

fn lookup(identity: &Value, version: &Value) -> Option<&'static Value>
{
    cards().iter().find(|card| &card["template_id"] == identity && &card["version"] == version)
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 내장 카드의 공개 버전이 가리키는 전체 내용과 출처의 정규 해시를 대조한다.
    #[test]
    fn bundled_cards_keep_the_public_semantic_hash()
    {
        assert_eq!(cards().len(),6);
        let mut ids = BTreeSet::new();
        for card in cards()
        {
            assert!(ids.insert(card["template_id"].as_str().unwrap()));
            let mut semantic = card.as_object().unwrap().clone();
            let published = semantic.remove("content_hash").unwrap();
            assert_eq!(published,canonical_hash(&Value::Object(semantic)).unwrap());
        }
    }

    /// @brief 출처 사본만 바꾼 후 인스턴스 해시를 다시 쓰더라도 원래 문서 해시를 대조한다.
    #[test]
    fn saved_origin_requires_the_original_document_hash()
    {
        let source = json!({"metadata":{"description":"원래 출처"}});
        let mut record = json!({"id":Uuid::new_v4(),"source_document":source,
            "source_document_hash":canonical_hash(&source).unwrap()});
        record["record_hash"] = json!(canonical_hash(&record).unwrap());
        let mut document = json!({"extensions":{ORIGIN_KEY:{"schema":ORIGIN_SCHEMA,"instances":[record]}}});
        assert_eq!(preserved_origins(&document).ok().unwrap().len(),1);
        let record = &mut document["extensions"][ORIGIN_KEY]["instances"][0];
        record["source_document"]["metadata"]["description"] = json!("바뀐 출처");
        record.as_object_mut().unwrap().remove("record_hash");
        record["record_hash"] = json!(canonical_hash(record).unwrap());
        let Some(error) = preserved_origins(&document).err() else
        {
            panic!("이전 출처의 변조가 거절되어야 합니다.");
        };
        assert_eq!(error.code,"E_HASH");
        assert_eq!(error.details["field_path"],"template_origin.source_document_hash");
    }
}

impl Project
{
    /// @brief 본창에서 지원 카드와 기존 도체 층을 현재 개정에 고정해 조회한다.
    pub fn desktop_template_context(&self) -> Result<Value>
    {
        self.template_context(self.head())
    }

    /// @brief 본창의 입력을 공개 합성과 같은 검토 및 초기식으로 계산한다.
    pub fn preview_desktop_template(&self, data: &Value) -> Result<Value>
    {
        let expected = serde_json::from_value(data["expected_revision"].clone())?;
        let instance = serde_json::from_value(data["instance_id"].clone())?;
        self.template_candidate(expected,instance,data)
    }

    /// @brief 현재 원본과 명시 요청으로 비교 가능한 후보만 만들고 작업이나 영수증을 발행하지 않는다.
    pub(crate) fn template_candidate(&self, expected: Uuid, instance: Uuid, data: &Value) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("템플릿 요청의 기준 개정이 현재 개정과 다릅니다."));
        }
        let document = self.read_revision(expected)?;
        Ok(review(&document,instance,data)?.response)
    }
}

struct Review
{
    response: Value,
    document: Option<Value>,
}

/// @brief 같은 검토 함수가 공개 읽기 결과와 원자 적용에 사용할 원본을 만든다.
fn review(document: &Value, instance: Uuid, data: &Value) -> Result<Review>
{
    let mut response = output_base(document,instance);
    let document = match prepare(document,instance,data)
    {
        Ok((fields,candidate)) =>
        {
            response.as_object_mut().expect("템플릿 응답은 object입니다.").extend(fields);
            if canonical_bytes(&response)?.len() > MAX_RESULT_BYTES
            {
                response = blocked(output_base(document,instance),Issue::plain("E_RESOURCE","템플릿 후보 응답이 256 KiB를 초과했습니다."));
                None
            }
            else
            {
                Some(candidate)
            }
        }
        Err(issue) =>
        {
            response = blocked(response,issue);
            None
        }
    };
    Ok(Review {response,document})
}

fn output_base(document: &Value, instance: Uuid) -> Value
{
    json!({"profile":PROFILE,"project_id":document["project_id"],"expected_revision":document["revision_id"],
        "instance_id":instance,"evaluation_status":"not_evaluated","solver_settings_changed":false})
}

fn blocked(mut output: Value, issue: Issue) -> Value
{
    output["can_apply"] = json!(false);
    output["preview_hash"] = Value::Null;
    output["scene"] = Value::Null;
    output["generated_ids"] = json!({});
    output["input_checks"] = Value::Null;
    output["issues"] = json!([{"severity":"blocker","code":issue.code,"message":issue.message,"details":issue.details}]);
    output
}

/// @brief 읽기 전용 후보에서 미정 입력과 원문의 차단 위치를 구조화한다.
struct Issue
{
    code: &'static str,
    message: String,
    details: Value,
}

impl Issue
{
    fn plain(code: &'static str, message: impl Into<String>) -> Self
    {
        Self {code,message:message.into(),details:json!({})}
    }

    fn at(code: &'static str, message: impl Into<String>, field: &str) -> Self
    {
        Self {code,message:message.into(),details:json!({"field_path":field})}
    }
}

impl From<Error> for Issue
{
    fn from(error: Error) -> Self
    {
        let code = match error
        {
            Error::Version(_) => "E_VERSION",
            Error::Conflict(_) => "E_CONFLICT",
            Error::Resource(_) => "E_RESOURCE",
            Error::Integrity(_) => "E_HASH",
            Error::Unsupported(_) => "E_UNSUPPORTED",
            Error::Unit(_) => "E_UNIT",
            Error::Geometry(_) => "E_GEOMETRY",
            Error::Connectivity(_) => "E_CONNECTIVITY",
            Error::Io(_) => "E_DISK",
            _ => "E_SCHEMA",
        };
        let message = error.to_string();
        Self::plain(code,message.split_once(' ').map_or(message.as_str(),|(_,message)| message))
    }
}

fn fields(value: &Value, keys: &[&str], field: &str) -> Draft<()>
{
    if value.as_object().is_none_or(|fields| fields.len() != keys.len() || keys.iter().any(|key| !fields.contains_key(*key)))
    {
        return Err(Issue::at("E_SCHEMA","필수 필드가 없거나 지원하지 않는 설계 필드가 있습니다.",field));
    }
    Ok(())
}

fn identity(value: &Value, field: &str) -> Draft<Uuid>
{
    value.as_str().and_then(|text| text.parse().ok())
        .filter(|id: &Uuid| value.as_str() == Some(id.to_string().as_str()))
        .ok_or_else(|| Issue::at("E_SCHEMA","정규 UUID 문자열이 필요합니다.",field))
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn key(row: &Value) -> &str
{
    row["id"].as_str().unwrap_or_default()
}

fn targets(document: &Value, references: &Value) -> Draft<Vec<Value>>
{
    let references = references.as_array().filter(|rows| rows.len() <= 32)
        .ok_or_else(|| Issue::plain("E_RESOURCE","템플릿 목표 참조는 최대 32개 목록이어야 합니다."))?;
    let known: BTreeMap<_,_> = rows(&document["targets"]).iter().map(|row| (key(row),row)).collect();
    let mut used = BTreeSet::new();
    references.iter().map(|reference| {
        fields(reference,&["id","revision_id"],"input")?;
        identity(&reference["id"],"uuid")?;
        identity(&reference["revision_id"],"uuid")?;
        known.get(key(reference)).filter(|row| row["revision_id"] == reference["revision_id"] && used.insert(key(reference)))
            .map(|row| (*row).clone()).ok_or_else(|| {
                Issue::at("E_CONFLICT","선택한 목표 개정이 없거나 중복/변경되었습니다.","target_refs")
            })
    }).collect()
}

fn prepare(document: &Value, instance: Uuid, data: &Value) -> Draft<(Map<String, Value>, Value)>
{
    let reference = &data["template"];
    fields(reference,&["template_id","version","content_hash"],"template")?;
    let card = lookup(&reference["template_id"],&reference["version"])
        .ok_or_else(|| Issue::at("E_UNSUPPORTED","지원하지 않는 템플릿 또는 버전입니다.","template"))?;
    if reference["content_hash"] != card["content_hash"]
    {
        return Err(Issue::at("E_CONFLICT","선택한 템플릿 내용이 변경되었습니다. 다시 조회하십시오.","template.content_hash"));
    }
    let target_snapshots = targets(document,&data["target_refs"])?;
    let instances = preserved_origins(document)?;
    if instances.len() >= MAX_INSTANCES || instances.iter().any(|row| row["id"] == json!(instance))
    {
        return Err(Issue::plain("E_CONFLICT","인스턴스가 이미 존재하거나 템플릿 8개 상한에 도달했습니다."));
    }
    let mode = data["mode"].as_str().unwrap_or_default();
    let (inputs,estimate) = input::normalize(card,&data["explicit_inputs"],mode,&data["seed"],&target_snapshots)?;
    let mut additions = geometry::generate(document,instance,&data["binding"],card,&inputs)?;
    port::generate(document,instance,&data["binding"],card,&data["port"],&mut additions)?;
    let mut source = document.clone();
    source["extensions"] = json!({});
    let source_hash = canonical_hash(&source)?;
    let mut record = json!({"id":instance,"card":card,"base_revision":document["revision_id"],
        "base_content_hash":canonical_hash(document)?,"binding":data["binding"],"inputs":inputs,
        "requested_inputs":data["explicit_inputs"],"port_recipe":data["port"],"target_snapshots":target_snapshots,
        "objects":additions,"source_document":source,"source_document_hash":source_hash,"naming_profile":"rfad.object-name/0.1"});
    let printed = card["schema"] == "rfad.template-card/0.3";
    if printed
    {
        record["mode"] = json!(mode);
        record["initial_estimate"] = estimate.clone();
    }
    record["record_hash"] = json!(canonical_hash(&record)?);
    let payload = json!({"instance_id":instance,"expected_instance_hash":null,"replacement":record});
    let mut candidate = document.clone();
    candidate["schema_version"] = json!("rfad.project/0.6");
    add_objects(&mut candidate,&record["objects"])?;
    let mut next_instances = instances.to_vec();
    next_instances.push(record.clone());
    next_instances.sort_by(|a,b| key(a).cmp(key(b)));
    let origins = json!({"schema":ORIGIN_SCHEMA,"instances":next_instances});
    if canonical_bytes(&origins)?.len() > MAX_ORIGIN_BYTES
    {
        return Err(Issue::at("E_RESOURCE","템플릿 출처 사본이 256 KiB를 초과했습니다.","template_origin"));
    }
    candidate["extensions"][ORIGIN_KEY] = origins;
    let size = canonical_bytes(&candidate)?.len();
    if size > MAX_DOCUMENT_BYTES
    {
        return Err(Issue::plain("E_RESOURCE","템플릿 출처를 포함한 프로젝트가 문서 크기 상한을 초과했습니다."));
    }
    let digest = canonical_hash(&json!({"project_id":document["project_id"],"expected_revision":data["expected_revision"],
        "payload":payload}))?;
    let mut diagnostics = design_validation::preflight(&candidate,design_validation::DesignPurpose::Em)?;
    let ids = object_ids(&record["objects"]);
    for diagnostic in &diagnostics
    {
        if diagnostic["details"]["rule"] == "pcb_keepout"
            && rows(&diagnostic["entity_ids"]).iter().any(|id| rows(&ids["geometry"]).contains(id))
        {
            return Err(Issue {code:"E_DESIGN_CONSTRAINT",message:diagnostic["message_ko"].as_str().unwrap_or_default().into(),
                details:diagnostic["details"].clone()});
        }
    }
    let diagnostic_count = diagnostics.len();
    diagnostics.truncate(32);
    let warning = |code,message| json!({"severity":"warning","code":code,"message":message});
    let mut issues = Vec::new();
    if data["port"].is_null()
    {
        issues.push(warning("E_PORT_UNKNOWN","포트 미정의 geometry-only 후보입니다. 저항과 급전 조건을 자동 생성하지 않습니다."));
    }
    if printed
    {
        issues.push(warning("W_PARTIAL_REFERENCE","원문 일부 도체만 생성합니다. 접지/비아/급전/적층과 전체 보드 재현은 포함하지 않습니다."));
        issues.extend(rows(&card["evidence"]["source_conflicts"]).iter()
            .filter_map(Value::as_str).map(|message| warning("W_SOURCE_CONFLICT",message)));
    }
    if !estimate.is_null()
    {
        issues.push(warning("W_SEED_ASSUMPTION","초기식 조건은 사용자 가정입니다. 현재 기판의 물성/접지 조건을 확인하거나 공진/정합을 계산한 결과가 아닙니다."));
    }
    let scene = super::pcb_import::candidate_scene(&candidate)?;
    let report = json!({"can_apply":true,"preview_hash":digest,"scene":scene,"card":card,"generated_ids":ids,
        "issues":issues,"generation":input::generation(card,&inputs,&estimate),"initial_estimate":estimate,
        "input_checks":{"scope":"input_only","input_status":if diagnostic_count == 0 {"valid"} else {"blocked"},
            "solver_ready":false,"diagnostics":diagnostics,"diagnostic_count":diagnostic_count},
        "size":{"document_bytes":size,"document_limit_bytes":MAX_DOCUMENT_BYTES}});
    let Value::Object(report) = report else
    {
        unreachable!("템플릿 후보는 object입니다.");
    };
    Ok((report,candidate))
}

/// @brief 이전 템플릿 출처를 해시와 순서로 검증한 후 동일한 사본을 유지한다.
fn preserved_origins(document: &Value) -> Draft<&[Value]>
{
    let Some(origin) = document["extensions"].get(ORIGIN_KEY) else
    {
        return Ok(&[]);
    };
    fields(origin,&["schema","instances"],"extensions.rfad.template-origin")?;
    if origin["schema"] != ORIGIN_SCHEMA
    {
        return Err(Issue::at("E_VERSION","지원하지 않는 템플릿 출처 profile입니다.","extensions.rfad.template-origin"));
    }
    let instances = origin["instances"].as_array().filter(|records| (1..=MAX_INSTANCES).contains(&records.len()))
        .ok_or_else(|| Issue::at("E_RESOURCE","템플릿 출처 사본은 1~8개여야 합니다.","template_origin.instances"))?;
    let mut previous = None;
    for record in instances
    {
        let id = identity(&record["id"],"template_origin.instance.id")?;
        if previous.is_some_and(|previous| previous >= id)
        {
            return Err(Issue::at("E_CONFLICT","템플릿 출처 인스턴스는 중복 없는 UUID 순서여야 합니다.","template_origin.instances"));
        }
        previous = Some(id);
        let mut semantic = record.as_object().ok_or_else(|| Issue::at("E_SCHEMA","템플릿 출처의 형식이 다릅니다.","template_origin.instance"))?.clone();
        let published = semantic.remove("record_hash");
        if published != Some(json!(canonical_hash(&Value::Object(semantic))?))
        {
            return Err(Issue::at("E_HASH","과거 템플릿 출처의 내용과 해시가 다릅니다.","template_origin.record_hash"));
        }
        if record["source_document_hash"] != json!(canonical_hash(&record["source_document"])?)
        {
            return Err(Issue::at("E_HASH","과거 템플릿의 최초 원본과 해시가 다릅니다.","template_origin.source_document_hash"));
        }
    }
    Ok(instances)
}

fn object_ids(objects: &Value) -> Value
{
    let parameters = objects["parameters"].as_object().expect("생성한 매개변수 사전이 필요합니다.");
    let mut identities = json!({"parameters":parameters.keys().collect::<Vec<_>>()});
    for name in ["geometry","nets","ports"]
    {
        let mut ids: Vec<_> = rows(&objects[name]).iter().map(key).collect();
        ids.sort_unstable();
        identities[name] = json!(ids);
    }
    identities
}

/// @brief 같은 후보의 생성 원본을 UUID 순서로 합치고 저장 가능한 개수를 확인한다.
fn add_objects(document: &mut Value, objects: &Value) -> Draft<()>
{
    let input = objects["parameters"].as_object().expect("생성한 매개변수 사전이 필요합니다.");
    let parameters = document["parameters"].as_object_mut().ok_or_else(|| Issue::plain("E_SCHEMA","매개변수 사전이 필요합니다."))?;
    if parameters.len()+input.len() > 1000
    {
        return Err(Issue::at("E_RESOURCE","표현식 그래프는 최대 1000개 매개변수를 지원합니다.","parameters.input.expression"));
    }
    parameters.extend(input.clone());
    for kind in ["geometry","nets","ports"]
    {
        let entries = document[kind].as_array_mut().ok_or_else(|| Issue::at("E_SCHEMA","설계 collection은 목록이어야 합니다.",kind))?;
        entries.extend(rows(&objects[kind]).iter().cloned());
        entries.sort_by(|a,b| key(a).cmp(key(b)));
    }
    if rows(&document["geometry"]).len() > 10_000
    {
        return Err(Issue::at("E_RESOURCE","2D 형상 수 상한 10000개를 초과했습니다.","geometry"));
    }
    let mut count = 0;
    for name in ["materials","stackup","nets","ports"]
    {
        count += rows(&document[name]).len();
        if count > 256
        {
            return Err(Issue::at("E_RESOURCE","형상 외 설계 객체 수 상한 256개를 초과했습니다.",name));
        }
    }
    Ok(())
}
