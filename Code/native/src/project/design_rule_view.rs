//! @brief 기대 연결과 제약 원본을 공개 설계 규칙 폼으로 읽는다.

use super::{DesignKind, PendingEdit, Project, canvas_scene, design_edit::{rules::RULES, target::BOARD_LIMITS},
    editor_read::{display_quantity, finite}, network_import::quantity::{unit_names, unit_scale}};
use crate::{Error, MoveReceipt, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use time::OffsetDateTime;
use uuid::Uuid;

mod history;
#[cfg(test)]
mod tests;

pub(crate) const PROFILE: &str = "rfad.design-rules-editor/0.1";
pub(crate) const GET: &str = "design.rules.get";
pub(crate) const APPLY: &str = "design.rules.apply";
pub(crate) const CHECK: &str = "design.rules.check";

const CONNECTION_KINDS: [(&str, &str); 4] = [
    ("", "선택 필요"), ("connected", "연결 필요"), ("isolated", "의도적 분리"), ("parasitic", "기생 도체의 DC 분리"),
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

/// @brief 검사 경로가 가리키는 기존 제조 규칙 또는 기판 목표의 단일 수량이다.
#[derive(Clone, Copy)]
pub struct DesktopRuleInput
{
    section: Section,
    owner: Uuid,
    field: &'static str,
}

impl DesktopRuleInput
{
    /// @brief 현재 문서에서 저장된 수량을 정확히 가리키는 검사 경로만 연결한다.
    pub fn from_path(document: &Value, path: &str) -> Option<Self>
    {
        let mut parts = path.split('.');
        let collection = parts.next()?;
        let owner_key = parts.next()?;
        let group = parts.next()?;
        let field = parts.next()?;
        if parts.next().is_some()
        {
            return None;
        }
        let (section, field) = match (collection, group)
        {
            ("manufacturing_profiles", "rules") =>
                (Section::Manufacturing, RULES.iter().find(|rule| rule.0 == field)?.0),
            ("targets", "constraints") =>
                (Section::Target, BOARD_LIMITS.iter().find(|limit| limit.0 == field)?.0),
            _ => return None,
        };
        let record = rows(document.get(collection)?).iter().find(|record| record["id"] == owner_key)?;
        record.get(group)?.get(field)?.get("value_si")?;
        Some(Self { section, owner: Uuid::parse_str(owner_key).ok()?, field })
    }

    /// @brief 단일 수량의 원래 규칙 양식 키다.
    pub fn field(&self) -> &'static str
    {
        self.field
    }

    fn selection(&self) -> Value
    {
        let section = if self.section == Section::Manufacturing { "manufacturing_profile" } else { "target" };
        json!({"section":section,"record_id":(self.section == Section::Manufacturing).then_some(self.owner),
            "target_id":(self.section == Section::Target).then_some(self.owner),"parameter_id":null})
    }
}

impl Project
{
    /// @brief 선택한 저장 목표의 제약을 초안과 독립된 같은 저장 개정에서 읽는다.
    pub fn desktop_saved_target_constraints(&self, expected: Uuid, target: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("목표 제약을 참조한 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let identity = json!(target);
        let record = rows(&document["targets"]).iter().find(|row| row["id"] == identity)
            .ok_or(Error::Conflict("저장 개정에 선택한 목표가 없습니다."))?;
        let selection = json!({"section":"target","record_id":null,"target_id":target,"parameter_id":null});
        let view = RuleView::new(&document, &selection, Section::Target)?;
        Ok(json!({"revision_id":expected,"target_id":target,"target_name":record["name"],
            "target_revision":record["revision_id"],"fields":view.fields()?,
            "exists":view.original.is_some(),"evaluation_status":"not_evaluated"}))
    }

    /// @brief 저장된 매개변수 평가값·표현식과 선택한 목표의 제약을 같은 개정에서 읽는다.
    pub fn desktop_saved_target_parameter_constraints(&self, expected: Uuid, target: Uuid, requested: Option<Uuid>)
        -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("매개변수 제약을 참조한 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let identity = json!(target);
        let record = rows(&document["targets"]).iter().find(|row| row["id"] == identity)
            .ok_or(Error::Conflict("저장 개정에 선택한 목표가 없습니다."))?;
        let parameters = document["parameters"].as_object();
        let items = parameters.into_iter().flat_map(|table| table.values())
            .map(|parameter| json!({"id":parameter["id"],"name":parameter["name"]})).collect::<Vec<_>>();
        let parameter = requested.and_then(|id| parameters?.get(&id.to_string()))
            .or_else(|| parameters?.values().next());
        let selection = if let Some(parameter) = parameter
        {
            let identity = json!({"section":"parameter","record_id":null,"target_id":target,"parameter_id":parameter["id"]});
            let view = RuleView::new(&document, &identity, Section::Parameter)?;
            let quantity = &parameter["quantity"];
            let (value, unit, note) = display_quantity(quantity, None)?;
            let bindings = parameter["expression"]["bindings"].as_object().into_iter().flatten()
                .map(|(symbol, id)| {
                    let original = id.as_str().and_then(|id| document["parameters"].get(id));
                    json!({"symbol":symbol,"id":id,"name":original.map(|parameter| &parameter["name"])})
                }).collect::<Vec<_>>();
            json!({"id":parameter["id"],"name":parameter["name"],"expression":parameter["expression"]["text"],
                "bindings":bindings,"related_conductors":super::parameter_edit::related_conductors(&document, parameter["id"].as_str().unwrap_or_default()),
                "evaluated":{"value":value,"unit":unit,"dimension":quantity["dimension"],"display_note":note,"status":quantity["status"],
                    "sources":quantity["source_refs"]},"fields":view.fields()?,"exists":view.original.is_some()})
        }
        else
        {
            Value::Null
        };
        Ok(json!({"revision_id":expected,"target_id":target,"target_name":record["name"],
            "items":items,"selection":selection}))
    }

    /// @brief 저장 제조 규칙의 버전·수량·출처와 해당 규칙을 참조하는 목표를 읽는다.
    pub fn desktop_saved_manufacturing(&self, expected: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("제조 규칙을 조회할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let records = Section::Manufacturing.records(&document).iter().map(|row| {
            let selection = json!({"section":"manufacturing_profile","record_id":row["id"],"target_id":null,"parameter_id":null});
            let fields = RuleView::new(&document, &selection, Section::Manufacturing)?.fields()?;
            let targets = rows(&document["targets"]).iter().filter(|target| target["constraints"]["manufacturing_profile_id"] == row["id"])
                .map(|target| json!({"id":target["id"],"name":target["name"]})).collect::<Vec<_>>();
            Ok(json!({"id":row["id"],"name":row["name"],"version":row["version"],"fields":fields,"targets":targets}))
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({"revision_id":expected,"records":records}))
    }

    /// @brief 저장 개정, 제조 규칙 하나와 지정 범위에서 기본 DRC 규칙별 판정을 계산한다.
    pub fn desktop_check_saved_manufacturing(&self, expected: Uuid, profile: Uuid, inclusion: &str) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("제조 규칙을 검사할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let mut report = super::design_validation::check_manufacturing(&document, profile, inclusion)?;
        report["conductor_labels"] = json!(canvas_scene::labels(rows(&document["geometry"]))?);
        history::record(self, history::Kind::Manufacturing, &report)?;
        Ok(report)
    }

    /// @brief 기존 제조 규칙 또는 새 규칙의 기본 입력 서술자를 조회한다.
    pub fn desktop_manufacturing_edit_fields(&self, expected: Uuid, record: Option<Uuid>) -> Result<Vec<Value>>
    {
        self.check_rule_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("미저장 변경을 저장한 뒤 제조 규칙을 편집하십시오."));
        }
        let document = self.read_revision(expected)?;
        let selection = json!({"section":"manufacturing_profile","record_id":record,"target_id":null,"parameter_id":null});
        RuleView::new(&document, &selection, Section::Manufacturing)?.fields()
    }

    /// @brief 제조 규칙 변경에 기존 수량 검증, 영수증과 개정 이력을 사용한다.
    pub fn apply_desktop_manufacturing(&mut self, expected: Uuid, record: Option<Uuid>, command: Uuid, values: &Value, reason: &str)
        -> Result<MoveReceipt>
    {
        let edit = json!({"selection":{"section":"manufacturing_profile","record_id":record,"target_id":null,"parameter_id":null},
            "operation":"set","reason":reason,"values":values});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.manufacturing", &edit)
    }

    /// @brief 저장한 기대 관계와 양쪽 도체를 같은 개정에서 읽는다.
    pub fn desktop_saved_connections(&self, expected: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("기대 연결을 조회할 저장 개정이 바뀌었습니다."));
        }

        let document = self.read_revision(expected)?;
        let connections = Section::Connection.records(&document);
        let geometry = rows(&document["geometry"]);
        let labels = if connections.is_empty() { BTreeMap::new() } else { canvas_scene::labels(geometry)? };
        let records = connections.iter().map(|record| {
            let kind = record["kind"].as_str().unwrap_or_default();
            let label = connection_kind_label(kind);
            let endpoints = [0, 1].map(|index| {
                let id = &record["object_ids"][index];
                let name = id.as_str().and_then(|id| labels.get(id));
                json!({"id":id,"label":name})
            });
            json!({"id":record["id"],"name":record["name"],"kind":kind,"relation":label,
                "endpoints":endpoints,"source_refs":record["source_refs"]})
        }).collect::<Vec<_>>();

        Ok(json!({"revision_id":expected,"records":records,"evaluation_status":"not_evaluated"}))
    }

    /// @brief 저장 도체의 안정 ID와 표시 이름을 연결 규칙 초안에 제공한다.
    pub fn desktop_connection_choices(&self, expected: Uuid) -> Result<Value>
    {
        self.check_rule_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("미저장 변경을 저장한 뒤 기대 연결을 편집하십시오."));
        }
        let document = self.read_revision(expected)?;
        Ok(json!({"objects":connection_objects(&document)?,"kinds":connection_kinds()}))
    }

    /// @brief 기존 규칙 편집 검증과 개정 기록으로 데스크톱의 기대 관계를 적용한다.
    pub fn apply_desktop_connection(&mut self, expected: Uuid, record: Option<Uuid>, command: Uuid, values: &Value, reason: &str)
        -> Result<MoveReceipt>
    {
        let edit = json!({"selection":{"section":"connection","record_id":record,"target_id":null,"parameter_id":null},
            "operation":"set","reason":reason,"values":values});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.connection", &edit)
    }

    /// @brief 기존 규칙 원본을 보존 이력에 남기고 선택한 기대 관계를 삭제한다.
    pub fn remove_desktop_connection(&mut self, expected: Uuid, record: Uuid, command: Uuid, reason: &str) -> Result<MoveReceipt>
    {
        let edit = json!({"selection":{"section":"connection","record_id":record,"target_id":null,"parameter_id":null},
            "operation":"remove","reason":reason,"values":{}});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.connection", &edit)
    }

    /// @brief 저장 개정의 지정 범위에서 기대 관계만 모아 실제 도체의 접촉과 비교한다.
    pub fn desktop_check_saved_connections(&self, expected: Uuid, inclusion: &str) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("기대 연결을 검사할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let mut report = super::design_validation::check_connections(&document, inclusion)?;
        report["conductor_labels"] = json!(canvas_scene::labels(rows(&document["geometry"]))?);
        report["connection_evidence"] = super::contact_graph::connections(&document, &report["connectivity"])?;
        history::record(self, history::Kind::Connections, &report)?;
        Ok(report)
    }

    /// @brief 통합 결과 표에 사용할 저장 개정 검사와 그 개정의 객체 이름을 읽는다.
    pub fn desktop_check_saved_design_rules(&self, expected: Uuid, target: Option<Uuid>, inclusion: &str)
        -> Result<(Value, BTreeMap<String, DesktopRuleInput>)>
    {
        self.check_rule_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("설계 규칙을 검사하기 전에 현재 개정을 저장하십시오."));
        }
        let document = self.read_revision(expected)?;
        let targets = target.map(|id| [id]);
        let mut report = super::design_validation::check_rules(&document, &json!({
            "inclusion":inclusion,"target_ids":targets,"manufacturing_profile_id":null,
        }))?;
        let conductors = canvas_scene::labels(rows(&document["geometry"]))?;
        let mut objects = conductors.clone();
        for object in rows(&document["targets"]).iter().chain(document["parameters"].as_object().into_iter()
            .flat_map(|table| table.values())).chain(std::iter::once(&document["board"]))
        {
            if let (Some(id), Some(name)) = (object["id"].as_str(), object["name"].as_str())
            {
                objects.insert(id.to_owned(), name.to_owned());
            }
        }
        report["conductor_labels"] = json!(conductors);
        report["object_labels"] = json!(objects);
        let inputs = rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter_map(|row| {
            let id = row["id"].as_str()?;
            let input = rows(&row["field_paths"]).iter().filter_map(Value::as_str)
                .find_map(|path| DesktopRuleInput::from_path(&document, path))?;
            Some((id.to_owned(), input))
        }).collect();
        Ok((report, inputs))
    }

    /// @brief 선택한 저장 목표와 그 연결 제조 규칙을 같은 저장 개정에서 검사한다.
    pub fn desktop_check_saved_target_constraints(&self, expected: Uuid, target: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("검사할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let report = super::design_validation::check_rules(&document, &json!({
            "inclusion":"all","target_ids":[target],"manufacturing_profile_id":null,
        }))?;
        history::record(self, history::Kind::Target, &report)?;
        Ok(report)
    }

    /// @brief 검사 개정에서 지정된 단일 규칙 수량의 기존 편집 서술자를 조회한다.
    pub fn desktop_rule_quantity_fields(&self, expected: Uuid, input: DesktopRuleInput) -> Result<Vec<Value>>
    {
        self.check_rule_revision(expected)?;
        let document = self.read_revision(expected)?;
        let selection = input.selection();
        let view = RuleView::new(&document, &selection, input.section)?;
        let prefix = format!("{}.", input.field);
        Ok(view.fields()?.into_iter()
            .filter(|field| field["key"].as_str().is_some_and(|key| key.starts_with(&prefix))).collect())
    }

    /// @brief 원래 표시 단위와 명시된 변경 사유로 한 수량을 공용 규칙 편집 이력에 저장한다.
    pub fn apply_desktop_rule_value(&mut self, expected: Uuid, command: Uuid, input: DesktopRuleInput,
        value: &str, reason: &str) -> Result<MoveReceipt>
    {
        let field = input.field;
        let edit = json!({"selection":input.selection(),"operation":"set","reason":reason,
            "values":{format!("{field}.mode"):"value",format!("{field}.value"):value}});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.value", &edit)
    }

    /// @brief 기판 한계와 제조 규칙 연결을 한 목표의 규칙 개정으로 기록한다.
    pub fn apply_desktop_target_constraints(&mut self, expected: Uuid, target: Uuid, command: Uuid, values: &Value, reason: &str)
        -> Result<MoveReceipt>
    {
        let selection = json!({"section":"target","record_id":null,"target_id":target,"parameter_id":null});
        let edit = json!({"selection":selection,"operation":"set","values":values,"reason":reason});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.target", &edit)
    }

    /// @brief 목표 매개변수 제약만 바꾸고 기존 매개변수와 식의 평가값을 보존한다.
    pub fn apply_desktop_parameter_constraint(
        &mut self, expected: Uuid, target: Uuid, parameter: Uuid, command: Uuid, values: &Value, reason: &str,
    ) -> Result<MoveReceipt>
    {
        let selection = json!({"section":"parameter","record_id":null,"target_id":target,"parameter_id":parameter});
        let edit = json!({"selection":selection,"operation":"set","values":values,"reason":reason});
        self.submit_desktop_rule_edit(expected, command, b"desktop.design.rules.parameter", &edit)
    }

    fn submit_desktop_rule_edit(&mut self, expected: Uuid, command: Uuid, namespace: &[u8], edit: &Value) -> Result<MoveReceipt>
    {
        let request_key = Uuid::new_v5(&command,namespace);
        let request_hash = canonical_hash(&json!({"expected_revision":expected,"input":edit}))?;
        self.reject_other_response_key(request_key,&request_hash,OffsetDateTime::now_utc().unix_timestamp())?;
        if let Some(receipt) = self.replay_or_check(request_key,command,expected,&request_hash)?
        {
            return Ok(receipt);
        }
        let pending = PendingEdit {
            request_key,request_hash,command_id:command,revision_id:Uuid::new_v4(),changed_ids:Vec::new(),
            invalidation_set:None,history_action:None,native_command:None,public_expires_at:None,
        };
        self.commit_rule_editor(pending, expected, edit)
    }

    /// @brief 공개 요청과 데스크톱의 단일 수량 변경을 같은 검증과 개정 기록으로 처리한다.
    pub(super) fn commit_rule_editor(&mut self, pending: PendingEdit, expected: Uuid, input: &Value) -> Result<MoveReceipt>
    {
        validate_apply(input)?;
        self.check_rule_revision(expected)?;
        let document = self.read_revision(expected)?;
        let change = prepare_apply(&document, input)?;
        self.commit_design(pending, expected, change.kind, &change.payload, Some(change.editor))
    }

    fn check_rule_revision(&self, expected: Uuid) -> Result<()>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("규칙 요청의 기준 개정이 현재 개정과 다릅니다."));
        }
        Ok(())
    }

    /// @brief 요청한 현재 개정의 제약과 연결 및 제조 규칙을 검사한다.
    pub(crate) fn public_rule_check(&self, expected: Uuid, data: &Value) -> Result<Value>
    {
        self.check_rule_revision(expected)?;
        super::design_validation::check_rules(&self.read_revision(expected)?, data)
    }

    /// @brief 사용자 규칙과 2D 표시를 요청한 같은 저장 개정에서 읽는다.
    pub(crate) fn public_design_rules(&self, expected: Uuid, selection: &Value) -> Result<Value>
    {
        let section = check_selection(selection)?;
        self.check_rule_revision(expected)?;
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
        let objects = connection_objects(self.document)?;
        Ok(vec![
            text("name", "연결 의도 이름", &original["name"]),
            field("kind", "연결 의도", string(&original["kind"]), "choice", connection_kinds(), false),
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
        for (key, label) in BOARD_LIMITS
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

pub(super) struct RuleChange
{
    pub(super) kind: DesignKind,
    pub(super) payload: Value,
    pub(super) editor: Value,
}

/// @brief 선택 섹션과 명시적인 변경 사유를 writer 진입점에서 먼저 확인한다.
pub(super) fn validate_apply(input: &Value) -> Result<()>
{
    check_selection(&input["selection"])?;
    if !matches!(input["operation"].as_str(), Some("set" | "remove")) || !input["values"].is_object()
    {
        return Err(Error::Schema("규칙 변경 operation/values 형식이 다릅니다."));
    }
    if input["operation"] == "remove" && input["values"].as_object().is_some_and(|fields| !fields.is_empty())
    {
        return Err(Error::Schema("제거 요청에는 빈 values가 필요합니다."));
    }
    if input["reason"].as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > 512 || text.contains('\0'))
    {
        return Err(Error::Schema("설계 문자열이 유효하지 않습니다.").at_field("reason"));
    }
    Ok(())
}

/// @brief 선언된 쓰기 필드와 변경 사유로 원래 도메인 명령 한 건을 구성한다.
pub(super) fn prepare_apply(document: &Value, input: &Value) -> Result<RuleChange>
{
    let selection = &input["selection"];
    let section = check_selection(selection)?;
    let view = RuleView::new(document, selection, section)?;
    let remove = input["operation"] == "remove";
    let reason = input["reason"].as_str().ok_or(Error::Schema("규칙 변경 사유가 필요합니다."))?;
    if remove && view.original.is_none()
    {
        return Err(Error::Conflict("제거할 규칙 원본이 없습니다."));
    }
    let record = if remove { Value::Null } else { edited_record(&view, &input["values"], reason)? };
    let mut result_selection = selection.clone();
    let (kind, payload) = match section
    {
        Section::Target | Section::Parameter =>
        {
            let target = view.target.ok_or(Error::Conflict("제약을 편집할 목표가 없습니다."))?;
            let constraints = if section == Section::Target
            {
                record
            }
            else
            {
                let mut constraints = target.get("constraints").cloned().unwrap_or_else(empty_constraints);
                let list = constraints["parameter_bounds"].as_array_mut()
                    .ok_or(Error::Integrity("저장한 목표의 매개변수 제약 목록이 다릅니다."))?;
                list.retain(|row| row["parameter_id"] != selection["parameter_id"]);
                if !remove
                {
                    list.push(record);
                }
                list.sort_by(|first, second| first["parameter_id"].as_str().cmp(&second["parameter_id"].as_str()));
                source(&mut constraints, reason)?;
                constraints
            };
            result_selection["record_id"] = Value::Null;
            (DesignKind::TargetConstraints, json!({"target_id":target["id"], "constraints":constraints}))
        }
        _ =>
        {
            let id = if selection["record_id"].is_null() { json!(Uuid::new_v4()) } else { selection["record_id"].clone() };
            let name = if section == Section::Connection { "connection" } else { "manufacturing_profile" };
            let action = if remove { "remove" } else { "set" };
            let kind = DesignKind::parse(&format!("{name}.{action}"))
                .ok_or(Error::Integrity("저장할 설계 규칙 유형이 없습니다."))?;
            if remove
            {
                result_selection["record_id"] = Value::Null;
                (kind, json!({"id":id}))
            }
            else
            {
                let mut record = record;
                record["id"] = id.clone();
                result_selection["record_id"] = id;
                (kind, json!({"record":record}))
            }
        }
    };
    let editor = json!({"selection":selection, "reason":reason, "operation":input["operation"], "result_selection":result_selection});
    Ok(RuleChange {kind, payload, editor})
}

fn edited_record(view: &RuleView<'_>, incoming: &Value, reason: &str) -> Result<Value>
{
    let descriptors = view.fields()?;
    if descriptors.is_empty()
    {
        return Err(Error::Conflict("목표와 매개변수를 먼저 선택하십시오.").at_field("selection"));
    }
    let descriptors: BTreeMap<_, _> = descriptors.iter().filter_map(|field| Some((field["key"].as_str()?, field))).collect();
    let mut changed = BTreeMap::new();
    for (key, value) in incoming.as_object().ok_or(Error::Schema("규칙 변경값은 객체여야 합니다."))?
    {
        let field = descriptors.get(key.as_str()).filter(|field| field["readonly"] == false)
            .ok_or_else(|| Error::at_path("E_SCHEMA", "알 수 없거나 읽기 전용인 규칙 필드입니다.", key))?;
        if !(if field["editor"] == "bool" { value.is_boolean() } else { value.is_string() })
        {
            return Err(Error::at_path("E_SCHEMA", "편집 값의 형식이 다릅니다.", key));
        }
        if field["editor"] == "choice" && !rows(&field["choices"]).iter().any(|choice| choice["value"] == *value)
        {
            return Err(Error::at_path("E_SCHEMA", "지원하는 선택값이 아닙니다.", key));
        }
        if *value != field["value"]
        {
            changed.insert(key.as_str(), value);
        }
    }
    let value = |key: &str| changed.get(key).copied().or_else(|| descriptors.get(key).map(|field| &field["value"])).unwrap_or(&Value::Null);
    let mut record = view.original.cloned().unwrap_or_else(|| blank_record(view));
    match view.section
    {
        Section::Target =>
        {
            for (key, _) in BOARD_LIMITS
            {
                rule_quantity(&mut record[key], key, &value, &changed, reason)?;
            }
            record["manufacturing_profile_id"] = optional(value("manufacturing_profile_id"));
        }
        Section::Parameter =>
        {
            for key in ["minimum", "maximum"]
            {
                rule_quantity(&mut record[key], key, &value, &changed, reason)?;
            }
            record["integer"] = value("integer").clone();
        }
        Section::Connection =>
        {
            record["name"] = value("name").clone();
            record["kind"] = value("kind").clone();
            record["object_ids"] = json!([optional(value("object_a")), optional(value("object_b"))]);
        }
        Section::Manufacturing =>
        {
            record["name"] = value("name").clone();
            record["version"] = value("version").clone();
            for (key, _, _, _) in RULES
            {
                rule_quantity(&mut record["rules"][key], key, &value, &changed, reason)?;
            }
        }
    }
    if view.original == Some(&record)
    {
        return Err(Error::Conflict("변경한 규칙 입력이 없습니다.").at_field("values"));
    }
    source(&mut record, reason)?;
    Ok(record)
}

fn blank_record(view: &RuleView<'_>) -> Value
{
    match view.section
    {
        Section::Target => empty_constraints(),
        Section::Parameter =>
        {
            let parameter = view.parameter.unwrap_or(&Value::Null);
            let quantity = &parameter["quantity"];
            let empty = missing(quantity["dimension"].as_str().unwrap_or_default(),
                quantity["display_unit"].as_str().unwrap_or_default(), "not_applicable");
            json!({"parameter_id":parameter["id"], "minimum":empty, "maximum":empty, "integer":false, "source_refs":[]})
        }
        Section::Connection => json!({"id":null,"name":"","kind":"","object_ids":[null,null],"source_refs":[]}),
        Section::Manufacturing =>
        {
            let rules = Value::Object(RULES.into_iter().map(|(key, _, dimension, _)|
                (key.to_owned(), missing(dimension, if dimension == "length" { "mm" } else { "1" }, "missing"))).collect());
            json!({"id":null,"name":"","version":"","source_refs":[],"rules":rules})
        }
    }
}

/// @brief 저장한 연결 종류를 규칙 편집과 급전 조회에서 같은 이름으로 표시한다.
pub(super) fn connection_kind_label(kind: &str) -> &'static str
{
    CONNECTION_KINDS.iter().find(|(key, _)| *key == kind).map_or("미정", |(_, label)| *label)
}

fn connection_kinds() -> Vec<Value>
{
    CONNECTION_KINDS.into_iter().map(|(value, label)| choice(value, label)).collect()
}

fn connection_objects(document: &Value) -> Result<Vec<Value>>
{
    let geometry = rows(&document["geometry"]);
    let labels = canvas_scene::labels(geometry)?;
    let mut objects = vec![choice("", "미정")];
    objects.extend(geometry.iter().filter_map(|row| {
        let id = row["id"].as_str()?;
        Some(choice(id, labels.get(id).map_or("", String::as_str)))
    }));
    Ok(objects)
}

fn empty_constraints() -> Value
{
    let mut record = json!({"parameter_bounds":[],"manufacturing_profile_id":null,"source_refs":[]});
    for (key, _) in BOARD_LIMITS
    {
        record[key] = missing("length", "mm", "not_applicable");
    }
    record
}

fn optional(value: &Value) -> Value
{
    if value == "" { Value::Null } else { value.clone() }
}

fn source(record: &mut Value, reason: &str) -> Result<()>
{
    let refs = record["source_refs"].as_array_mut().ok_or(Error::Integrity("규칙 출처 목록의 형식이 다릅니다."))?;
    refs.push(json!(format!("사용자 변경 사유: {reason}")));
    Ok(())
}

fn rule_quantity<'a>(record: &mut Value, key: &str, value: &impl Fn(&str) -> &'a Value,
    changed: &BTreeMap<&str, &Value>, reason: &str) -> Result<()>
{
    let prefix = format!("{key}.");
    let local: Vec<_> = changed.keys().filter_map(|field| field.strip_prefix(&prefix)).collect();
    if local.is_empty()
    {
        return Ok(());
    }
    let unit_path = format!("{key}.unit");
    let unit = value(&unit_path).as_str().unwrap_or_default();
    let dimension = record["dimension"].as_str().unwrap_or_default();
    let scale = unit_scale(unit, dimension).ok_or_else(|| Error::at_path("E_UNIT", "수량 차원과 단위가 다릅니다.", &unit_path))?;
    let mode_path = format!("{key}.mode");
    let mode = value(&mode_path).as_str().unwrap_or_default();
    if !matches!(mode, "value" | "missing" | "not_applicable") || mode != "value" && local.contains(&"value")
    {
        return Err(Error::at_path("E_SCHEMA", "숫자 변경은 직접 입력을 명시한 경우에만 가능합니다.", &mode_path));
    }
    record["display_unit"] = json!(unit);
    if local == ["unit"]
    {
        return Ok(());
    }
    if mode == "value"
    {
        let input_path = format!("{key}.value");
        let number = finite(value(&input_path), &input_path)? * scale;
        if !number.is_finite()
        {
            return Err(Error::at_path("E_UNIT", "유한한 숫자를 입력하십시오.", &input_path));
        }
        record["value_si"] = json!(number + 0.0);
        record["status"] = json!("user_entered");
    }
    else
    {
        record["value_si"] = Value::Null;
        record["status"] = json!(mode);
    }
    source(record, reason)
}
