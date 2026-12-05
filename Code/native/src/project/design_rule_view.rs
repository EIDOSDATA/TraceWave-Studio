//! @brief 기대 연결과 제약 원본을 공개 설계 규칙 폼으로 읽는다.

use super::{Project, canvas_scene, design_edit::rules::RULES, editor_read::display_quantity, network_import::quantity::unit_names};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const PROFILE: &str = "rfad.design-rules-editor/0.1";
pub(crate) const GET: &str = "design.rules.get";
const BOARD: [(&str, &str); 4] = [
    ("board_width_max", "기판 X 최대 크기"),
    ("board_height_max", "기판 Y 최대 크기"),
    ("board_diameter_max", "원형 기판 최대 지름"),
    ("board_thickness_max", "적층 전체 최대 두께"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section
{
    Target,
    Parameter,
    Connection,
    Manufacturing,
}

impl Section
{
    fn parse(raw: &Value) -> Result<Self>
    {
        match raw.as_str()
        {
            Some("target") => Ok(Self::Target),
            Some("parameter") => Ok(Self::Parameter),
            Some("connection") => Ok(Self::Connection),
            Some("manufacturing_profile") => Ok(Self::Manufacturing),
            _ => Err(Error::Unsupported("규칙 편집 섹션을 지원하지 않습니다.")),
        }
    }

    fn records(self, document: &Value) -> &[Value]
    {
        match self
        {
            Self::Connection => rows(&document["connections"]),
            Self::Manufacturing => rows(&document["manufacturing_profiles"]),
            _ => &[],
        }
    }

    fn permits(self, key: &str) -> bool
    {
        match self
        {
            Self::Target => key == "target_id",
            Self::Parameter => matches!(key, "target_id" | "parameter_id"),
            Self::Connection | Self::Manufacturing => key == "record_id",
        }
    }
}

impl Project
{
    /// @brief 사용자 규칙과 2D 표시를 요청한 같은 저장 개정에서 읽는다.
    pub(crate) fn public_design_rules(&self, expected: Uuid, selection: &Value) -> Result<Value>
    {
        let section = check_selection(selection)?;
        if self.head() != expected
        {
            return Err(Error::Conflict("규칙 요청의 기준 개정이 현재 개정과 다릅니다."));
        }
        let document = self.read_revision(expected)?;
        let view = RuleView::new(&document, selection, section)?;
        let records: Vec<_> = section.records(&document).iter().map(|row| json!({"id":row["id"], "label":row["name"]})).collect();
        let targets: Vec<_> = rows(&document["targets"]).iter().map(|row| json!({"id":row["id"], "revision_id":row["revision_id"], "name":row["name"]})).collect();
        let parameters: Vec<_> = document["parameters"].as_object().into_iter().flat_map(|params| params.values())
            .map(|row| json!({"id":row["id"], "name":row["name"], "dimension":row["quantity"]["dimension"]})).collect();
        let profiles: Vec<_> = rows(&document["manufacturing_profiles"]).iter().map(profile).collect();
        let scene = self.public_canvas(expected, false, None)?;
        let result = json!({"profile":PROFILE,"project_id":document["project_id"],"revision_id":document["revision_id"],
            "selection":selection,"fields":view.fields()?, "exists":view.original.is_some(),"records":records,
            "targets":targets,"parameters":parameters,"profiles":profiles,"scene":scene,
            "physical_defaults_supplied":false,"evaluation_status":"not_evaluated"});
        if canonical_bytes(&result)?.len() > 256 * 1024
        {
            return Err(Error::Resource("설계 규칙 응답이 256 KiB 상한을 초과했습니다."));
        }
        Ok(result)
    }
}

fn check_selection(selection: &Value) -> Result<Section>
{
    let keys = ["section", "record_id", "target_id", "parameter_id"];
    if selection.as_object().is_none_or(|values| values.len() != keys.len() || keys.iter().any(|key| !values.contains_key(*key)))
    {
        return Err(Error::Schema("규칙 선택 섹션과 객체 참조 필드가 다릅니다."));
    }
    let section = Section::parse(&selection["section"])?;
    for key in ["record_id", "target_id", "parameter_id"]
    {
        let id = &selection[key];
        if id.is_null()
        {
            continue;
        }
        if !section.permits(key)
        {
            return Err(Error::Schema("선택 섹션과 객체 참조가 일치하지 않습니다."));
        }
        if !id.as_str().is_some_and(|id| Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id))
        {
            return Err(Error::Schema("규칙 선택에는 정규 UUID가 필요합니다."));
        }
    }
    Ok(section)
}

struct RuleView<'a>
{
    document: &'a Value,
    section: Section,
    original: Option<&'a Value>,
    target: Option<&'a Value>,
    parameter: Option<&'a Value>,
}

impl<'a> RuleView<'a>
{
    fn new(document: &'a Value, selection: &Value, section: Section) -> Result<Self>
    {
        let target_id = &selection["target_id"];
        let parameter_id = &selection["parameter_id"];
        let record_id = &selection["record_id"];
        let target = rows(&document["targets"]).iter().find(|row| row["id"] == *target_id);
        let parameter = parameter_id.as_str().and_then(|id| document["parameters"].get(id));
        if (!target_id.is_null() && target.is_none()) || (!parameter_id.is_null() && parameter.is_none())
        {
            return Err(Error::Conflict("목표/매개변수 선택 대상이 없습니다."));
        }
        let original = match section
        {
            Section::Target => target.and_then(|row| row.get("constraints")),
            Section::Parameter => target.and_then(|row| rows(&row["constraints"]["parameter_bounds"]).iter()
                .find(|bound| bound["parameter_id"] == *parameter_id)),
            _ => {
                let original = section.records(document).iter().find(|row| row["id"] == *record_id);
                if !record_id.is_null() && original.is_none()
                {
                    return Err(Error::Conflict("선택한 설계 규칙이 없습니다."));
                }
                original
            }
        };
        Ok(Self {document, section, original, target, parameter})
    }

    fn fields(&self) -> Result<Vec<Value>>
    {
        if matches!(self.section, Section::Target | Section::Parameter) && self.target.is_none()
        {
            return Ok(Vec::new());
        }
        let original = self.original.unwrap_or(&Value::Null);
        let mut fields = match self.section
        {
            Section::Connection => self.connection(original)?,
            Section::Manufacturing => self.manufacturing(original)?,
            Section::Target => self.target_limits(original)?,
            Section::Parameter => {
                let Some(parameter) = self.parameter else
                {
                    return Ok(Vec::new());
                };
                let quantity = &parameter["quantity"];
                let default = missing(quantity["dimension"].as_str().unwrap_or_default(),
                    quantity["display_unit"].as_str().unwrap_or_default(), "not_applicable");
                let mut fields = Vec::new();
                for (key, label) in [("minimum", "하한"), ("maximum", "상한")]
                {
                    fields.extend(quantity_fields(original.get(key).unwrap_or(&default), key, label)?);
                }
                fields.push(field("integer", "무차원 정수 제약", json!(original["integer"] == true), "bool", Vec::new(), false));
                fields
            }
        };
        fields.push(field("source_refs", "원래 출처/변경 사유",
            json!(rows(&original["source_refs"])), "string_lines", Vec::new(), true));
        Ok(fields)
    }

    fn connection(&self, original: &Value) -> Result<Vec<Value>>
    {
        let labels = canvas_scene::labels(rows(&self.document["geometry"]))?;
        let mut objects = vec![choice("", "미정")];
        objects.extend(rows(&self.document["geometry"]).iter().filter_map(|row| {
            let id = row["id"].as_str()?;
            Some(choice(id, labels.get(id).map_or("", String::as_str)))
        }));
        let kinds = [("", "선택 필요"), ("connected", "연결 필요"), ("isolated", "의도적 분리"), ("parasitic", "기생 도체의 DC 분리")];
        Ok(vec![
            text("name", "연결 의도 이름", &original["name"]),
            field("kind", "연결 의도", string(&original["kind"]), "choice", kinds.into_iter().map(|(value, label)| choice(value, label)).collect(), false),
            field("object_a", "첫 도체", string(&original["object_ids"][0]), "choice", objects.clone(), false),
            field("object_b", "둘째 도체", string(&original["object_ids"][1]), "choice", objects, false)])
    }

    fn manufacturing(&self, original: &Value) -> Result<Vec<Value>>
    {
        let mut fields = vec![text("name", "규칙 이름", &original["name"]),
            text("version", "자료/프로젝트 규칙 버전", &original["version"])];
        for (key, label, dimension, _) in RULES
        {
            let default = missing(dimension, if dimension == "length" { "mm" } else { "1" }, "missing");
            fields.extend(quantity_fields(original["rules"].get(key).unwrap_or(&default), key, label)?);
        }
        Ok(fields)
    }

    fn target_limits(&self, original: &Value) -> Result<Vec<Value>>
    {
        let mut fields = Vec::new();
        let default = missing("length", "mm", "not_applicable");
        for (key, label) in BOARD
        {
            fields.extend(quantity_fields(original.get(key).unwrap_or(&default), key, label)?);
        }
        let mut choices = vec![choice("", "지정 안 함")];
        choices.extend(rows(&self.document["manufacturing_profiles"]).iter().filter_map(|row| {
            Some(choice(row["id"].as_str()?, &format!("{} ({})", row["name"].as_str()?, row["version"].as_str()?)))
        }));
        fields.push(field("manufacturing_profile_id", "연결할 제조 규칙", string(&original["manufacturing_profile_id"]),
            "choice", choices, false));
        Ok(fields)
    }
}

fn quantity_fields(raw: &Value, key: &str, label: &str) -> Result<Vec<Value>>
{
    let (number, unit, note) = display_quantity(raw, None)?;
    let mode = if raw["status"] == "not_applicable" { "not_applicable" } else if raw["value_si"].is_null() { "missing" } else { "value" };
    let modes = [("value", "직접 입력"), ("missing", "한계 미정"), ("not_applicable", "적용 안 함")];
    let units = unit_names(raw["dimension"].as_str().unwrap_or_default()).into_iter().map(|unit| choice(unit, unit)).collect();
    Ok(vec![
        field(&format!("{key}.mode"), &format!("{label} 지정"), json!(mode), "choice", modes.into_iter().map(|(value, label)| choice(value, label)).collect(), false),
        field(&format!("{key}.value"), label, json!(number), "text", Vec::new(), false),
        field(&format!("{key}.unit"), &format!("{label} 단위"), json!(unit), "choice", units, false),
        field(&format!("{key}.status"), &format!("{label} 원래 상태"), raw["status"].clone(), "text", Vec::new(), true),
        field(&format!("{key}.source_refs"), &format!("{label} 출처"), raw["source_refs"].clone(), "string_lines", Vec::new(), true),
        field(&format!("{key}.display_note"), &format!("{label} 안내"), json!(note), "text", Vec::new(), true),
    ])
}

fn text(key: &str, label: &str, value: &Value) -> Value
{
    field(key, label, string(value), "text", Vec::new(), false)
}

fn string(value: &Value) -> Value
{
    json!(value.as_str().unwrap_or_default())
}

fn field(key: &str, label: &str, value: Value, editor: &str, choices: Vec<Value>, readonly: bool) -> Value
{
    let mut metadata = json!({"key":key,"label":label,"value":value,"editor":editor,"choices":choices,"readonly":readonly});
    if editor == "string_lines"
    {
        metadata["multiline"] = json!(true);
    }
    if readonly
    {
        metadata["advanced"] = json!(true);
    }
    metadata
}

fn choice(value: &str, label: &str) -> Value
{
    json!({"value":value,"label":label})
}

fn missing(dimension: &str, unit: &str, status: &str) -> Value
{
    json!({"value_si":null,"dimension":dimension,"display_unit":unit,"status":status,"source_refs":[]})
}

fn profile(value: &Value) -> Value
{
    json!({"id":value["id"],"name":value["name"],"version":value["version"]})
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
