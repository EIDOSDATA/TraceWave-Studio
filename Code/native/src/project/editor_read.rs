//! @brief 현재 개정의 편집 대상과 선택 속성을 공개 DTO로 반환한다.

mod edit;
mod fields;

use super::{PendingEdit, Project, canvas_public, canvas_scene};
pub(super) use edit::finite;
pub(super) use fields::{display_quantity, value_label as editor_value_label};
use crate::{Error, MoveReceipt, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) const PROFILE: &str = "rfad.editor/0.1";
const SINGLE_BYTES: usize = 60 * 1024;
const PRIMARY: [(&str, &str); 5] = [("material", "materials"), ("layer", "stackup"), ("net", "nets"),
    ("geometry", "geometry"), ("port", "ports")];
const PCB: [(&str, &str); 6] = [("cutout", "cutouts"), ("hole", "holes"), ("footprint", "footprints"),
    ("artwork_layer", "artwork_layers"), ("aperture", "apertures"), ("keepout", "keepouts")];

impl Project
{
    /// @brief 현재 2D 선택의 도체 속성을 공개 편집 필드와 같은 형식으로 조회한다.
    pub fn geometry_property_fields(&self, expected: Uuid, id: Uuid) -> Result<Vec<Value>>
    {
        self.check_editor_revision(expected)?;
        let document = self.read_revision(expected)?;
        View::new(&document)?.fields("geometry",&id.to_string())
    }

    /// @brief 데스크톱의 도체 속성 편집을 공용 개정과 취소 기록에 연결한다.
    pub fn apply_geometry_properties(&mut self, expected: Uuid, id: Uuid, command: Uuid, values: &Value) -> Result<MoveReceipt>
    {
        self.apply_desktop_properties(expected, command, b"desktop.geometry.properties", &json!({"kind":"geometry","id":id}), values)
    }

    /// @brief 저장 급전의 조건과 전기 단자 및 평면에 나타나는 급전 영역을 한 개정에서 읽는다.
    pub fn desktop_saved_ports(&self, expected: Uuid) -> Result<Value>
    {
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("급전 포트를 조회할 저장 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(expected)?;
        let view = View::new(&document)?;
        let ports = rows(&document["ports"]).iter().map(|port| desktop_port_row(&view, port)).collect::<Result<Vec<_>>>()?;
        Ok(json!({"revision_id":expected,"ports":ports}))
    }

    /// @brief 미저장 후보의 급전 하나를 동일한 표시 필드로 읽으며 후보를 기록하지 않는다.
    pub fn desktop_applied_port(&self, expected: Uuid, id: Uuid) -> Result<Value>
    {
        self.check_editor_revision(expected)?;
        let document = self.read_revision(expected)?;
        let identity = id.to_string();
        let port = rows(&document["ports"]).iter().find(|port| port["id"] == identity)
            .ok_or(Error::Conflict("미저장 개정에 검토할 급전이 없습니다."))?;
        desktop_port_row(&View::new(&document)?, port)
    }

    /// @brief 저장한 포트 양단을 공통 DRC의 실제 및 가능 연결 그래프에서 찾는다.
    pub fn desktop_check_saved_port_connection(&self, expected: Uuid, port: Uuid, inclusion: &str) -> Result<Value>
    {
        self.check_editor_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("급전 양단을 검사할 개정을 먼저 저장하십시오."));
        }
        let document = self.read_revision(expected)?;
        let identity = port.to_string();
        let port = rows(&document["ports"]).iter().find(|row| row["id"] == identity)
            .ok_or(Error::Conflict("검사할 포트가 저장 개정에 없습니다."))?;
        let terminals = [&port["positive_geometry_id"], &port["reference_geometry_id"]];
        let report = super::design_validation::check_rules(&document, &json!({
            "inclusion":inclusion,"target_ids":[],"manufacturing_profile_id":null,
        }))?;
        let connectivity = &report["connectivity"];
        let actual = terminals.map(|id| contact_component(&connectivity["components"], id));
        let possible = terminals.map(|id| contact_component(&connectivity["possible_components"], id));
        let (relation, reason) = if actual[0].is_some() && actual[0] == actual[1]
        {
            ("connected", "양단이 실제로 같은 도체 연결 성분에 있습니다.")
        }
        else if terminals.iter().any(|terminal| terminal.is_null())
        {
            ("not_evaluated", "저장된 단자 도체가 미정입니다.")
        }
        else if possible.iter().any(Option::is_none)
        {
            ("not_evaluated", "단자 도체가 검사 범위에 없거나 개정에 기록되지 않았습니다.")
        }
        else if possible[0] != possible[1]
        {
            ("separated", "양단은 실제와 가능한 연결 그래프에서 서로 다른 성분에 있습니다.")
        }
        else
        {
            ("not_evaluated", "치수 또는 접촉이 미정인 경로가 있습니다.")
        };
        Ok(json!({"revision_id":expected,"port_id":identity,"inclusion":inclusion,"terminal_ids":terminals,
            "actual_components":actual,"relation":relation,"reason":reason,
            "expectations":port_connection_expectations(&document, port)}))
    }

    /// @brief 공통 해석 전 검사의 차단 진단 중 선택 포트와 양단에 연결된 항목을 반환한다.
    pub fn desktop_check_saved_port_input(&self, expected: Uuid, port: Uuid) -> Result<Value>
    {
        self.check_editor_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("급전 입력을 검사할 개정을 먼저 저장하십시오."));
        }
        let document = self.read_revision(expected)?;
        let identity = port.to_string();
        let ports = rows(&document["ports"]);
        let port = ports.iter().find(|row| row["id"] == identity)
            .ok_or(Error::Conflict("검사할 포트가 저장 개정에 없습니다."))?;
        let diagnostics = super::design_validation::preflight(&document, super::design_validation::DesignPurpose::Em)?;
        let total = diagnostics.len();
        let terminals = [&port["positive_geometry_id"], &port["reference_geometry_id"]];
        let prefix = format!("ports.{identity}");
        let geometry_prefixes = terminals.iter().filter_map(|id| id.as_str()).map(|id| format!("geometry.{id}")).collect::<Vec<_>>();
        let within = |path: &str, root: &str| path == root || path.strip_prefix(root).is_some_and(|tail| tail.starts_with('.'));
        let mut related = diagnostics.into_iter().filter(|row| {
            rows(&row["entity_ids"]).iter().any(|id| terminals.contains(&id))
                || rows(&row["field_paths"]).iter().filter_map(Value::as_str).any(|path| {
                    within(path, &prefix) || geometry_prefixes.iter().any(|prefix| within(path, prefix))
                })
        }).collect::<Vec<_>>();
        let port_count = related.len();
        let mut solver_total = 0;
        for saved_port in ports
        {
            for (field, message) in crate::solver::unsupported_pcb_excitation(saved_port)?
            {
                solver_total += 1;
                if saved_port["id"] == identity
                {
                    related.push(json!({"code":"E_UNSUPPORTED","severity":"blocking","message_ko":message,
                        "entity_ids":[identity],"field_paths":[format!("{prefix}.{field}")],
                        "details":{"scope":"pcb_excitation","analysis_profile":crate::solver::NATIVE_PCB_PROFILE}}));
                }
            }
        }
        let count = related.len();
        related.truncate(64);
        Ok(json!({"revision_id":expected,"port_id":identity,"project_diagnostic_count":total,
            "port_input_diagnostic_count":port_count,"solver_project_diagnostic_count":solver_total,
            "solver_port_diagnostic_count":count-port_count,"diagnostic_count":count,"diagnostics":related}))
    }

    /// @brief 새 집중 포트의 기본값과 도체 후보를 공개 편집과 동일한 저장 개정에서 읽는다.
    pub fn desktop_new_port(&self, expected: Uuid, id: Uuid) -> Result<Value>
    {
        self.check_editor_revision(expected)?;
        if self.saved_revision() != expected
        {
            return Err(Error::Conflict("현재 개정을 저장한 뒤 새 집중 포트를 만드십시오."));
        }
        let document = self.read_revision(expected)?;
        let fields = View::new(&document)?.fields("new_port", &id.to_string())?;
        let name = fields.iter().find(|field| field["key"] == "name")
            .ok_or(Error::Integrity("새 집중 포트의 기본 이름이 없습니다."))?["value"].clone();
        Ok(json!({"id":id,"name":name,"fields":fields}))
    }

    /// @brief 새 집중 포트는 공개 새 객체 편집과 같은 검증과 이력을 사용한다.
    pub fn apply_desktop_new_port(&mut self, expected: Uuid, id: Uuid, command: Uuid, values: &Value) -> Result<MoveReceipt>
    {
        self.apply_desktop_properties(expected, command, b"desktop.new_port", &json!({"kind":"new_port","id":id}), values)
    }

    /// @brief 선택한 급전의 초안을 공개 속성 편집과 같은 검증과 이력에 적용한다.
    pub fn apply_desktop_port_properties(&mut self, expected: Uuid, id: Uuid, command: Uuid, values: &Value) -> Result<MoveReceipt>
    {
        self.apply_desktop_properties(expected, command, b"desktop.port.properties", &json!({"kind":"port","id":id}), values)
    }

    /// @brief 공용 속성 계약에서 이름을 편집할 수 있는 객체의 종류와 기존 식별자를 읽는다.
    pub fn desktop_rename_items(&self, expected: Uuid) -> Result<Vec<Value>>
    {
        self.check_editor_revision(expected)?;
        let document = self.read_revision(expected)?;
        let view = View::new(&document)?;
        Ok(view.items().into_iter().filter(|item| {
            matches!(item["kind"].as_str(), Some("project" | "board" | "geometry" | "parameter" | "layer" | "material" | "net" | "port"))
        }).collect())
    }

    /// @brief 선택한 객체의 안정 식별자와 원래 표시 이름을 같은 개정에서 읽는다.
    pub fn desktop_rename_target(&self, expected: Uuid, kind: &str, id: Option<Uuid>) -> Result<Value>
    {
        self.check_editor_revision(expected)?;
        let document = self.read_revision(expected)?;
        let view = View::new(&document)?;
        if kind == "board" && id.is_none() && !document["board"].is_null()
        {
            return Ok(view.item(kind, "board", &document["board"]));
        }
        let identity = id.ok_or(Error::Conflict("이름을 변경할 객체를 선택하십시오."))?.to_string();
        let item = view.items().into_iter().find(|item| item["kind"] == kind && item["id"] == identity)
            .ok_or(Error::Conflict("이름을 변경할 객체가 현재 개정에 없습니다."))?;
        if !view.fields(kind, &identity)?.iter().any(|field| field["key"] == "name" && field["readonly"] == false)
        {
            return Err(Error::Conflict("이 객체는 이름을 편집할 수 없습니다."));
        }
        Ok(item)
    }

    /// @brief 데스크톱의 이름 편집을 공용 속성 검사와 되돌리기 이력에 적용한다.
    pub fn apply_desktop_object_name(&mut self, expected: Uuid, command: Uuid, kind: &str, id: Uuid, name: &str)
        -> Result<MoveReceipt>
    {
        self.apply_desktop_properties(expected, command, b"desktop.object.name", &json!({"kind":kind,"id":id}), &json!({"name":name}))
    }

    fn apply_desktop_properties(&mut self, expected: Uuid, command: Uuid, namespace: &[u8], selection: &Value, values: &Value)
        -> Result<MoveReceipt>
    {
        let request_key = Uuid::new_v5(&command, namespace);
        let request_hash = canonical_hash(&json!({"expected_revision":expected,"selection":selection,"values":values}))?;
        self.reject_other_response_key(request_key,&request_hash,OffsetDateTime::now_utc().unix_timestamp())?;
        if let Some(receipt) = self.replay_or_check(request_key,command,expected,&request_hash)?
        {
            return Ok(receipt);
        }
        let pending = PendingEdit {
            request_key,request_hash,command_id:command,revision_id:Uuid::new_v4(),changed_ids:Vec::new(),
            invalidation_set:None,history_action:None,native_command:None,public_expires_at:None,
        };
        self.commit_editor(pending,expected,selection,values)
    }

    /// @brief 공개 요청과 데스크톱의 속성 변경에 동일한 원본 검사와 기록을 적용한다.
    pub(super) fn commit_editor(&mut self, pending: PendingEdit, expected: Uuid, selection: &Value, values: &Value)
        -> Result<MoveReceipt>
    {
        self.check_editor_revision(expected)?;
        let document = self.read_revision(expected)?;
        match edit::prepare(&document,selection,values)?
        {
            edit::EditorCommand::Metadata(kind,payload) => self.commit_metadata(pending,expected,kind,&payload),
            edit::EditorCommand::Parameter(kind,payload) => self.commit_parameter(pending,expected,kind,&payload),
            edit::EditorCommand::Design(kind,payload) => self.commit_design(pending,expected,kind,&payload,None),
        }
    }

    fn check_editor_revision(&self, expected: Uuid) -> Result<()>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("선택 속성의 기준 개정이 현재 개정과 다릅니다.").at_field("expected_revision"));
        }
        Ok(())
    }

    /// @brief 같은 개정의 저장과 이력 상태를 표시하고 단일 또는 유한 페이지 계약을 지킨다.
    pub(crate) fn public_editor(&self, expected: Uuid, selection: &Value, extended: bool, page: Option<(usize, bool)>)
        -> Result<Value>
    {
        if self.head() != expected
        {
            let reason = match page
            {
                Some(_) => Error::Conflict("편집 표시의 기준 개정이 현재 개정과 다릅니다."),
                None => Error::Conflict("속성 조회의 기준 개정이 현재 개정과 다릅니다.").at_field("expected_revision"),
            };
            return Err(reason);
        }
        let document = self.read_revision(expected)?;
        let view = View::new(&document)?;
        let mut result = view.selection(selection)?;
        result["saved_revision"] = json!(self.saved_revision());
        result["history"] = json!(self.history_status());
        result["items"] = if page.is_none_or(|(_, include)| include) { json!(view.items()) } else { json!([]) };
        if let Some((offset, _)) = page
        {
            let mut choices = Vec::new();
            for (index, field) in result["selection"]["fields"].as_array_mut().expect("편집 필드 목록이 필요합니다.").iter_mut().enumerate()
            {
                let items = field["choices"].as_array_mut().expect("편집 필드 선택 목록이 필요합니다.");
                choices.extend(items.drain(..).map(|item| json!([index, item])));
            }
            if let Some(items) = result.get_mut("coordinate_choices").and_then(Value::as_array_mut)
            {
                choices.extend(items.drain(..).map(|item| json!([-1, item])));
            }
            result["view_choices"] = json!(choices);
            return canvas_public::edit_page(result, offset, &["items", "view_choices"], &["profile", "project_id", "revision_id"]);
        }
        let limit = if extended { canvas_public::EDIT_VIEW_BYTES } else { SINGLE_BYTES };
        if canonical_bytes(&result)?.len() + canvas_public::separator_spaces(&result) > limit
        {
            return Err(Error::Resource("선택 속성 DTO가 해당 전송 크기 상한을 초과합니다.").at_field("selection"));
        }
        Ok(result)
    }
}

/// @brief 저장본과 후보의 급전을 같은 단위·참조·단자 형식으로 표시한다.
fn desktop_port_row(view: &View<'_>, port: &Value) -> Result<Value>
{
    let document = view.document;
    let id = port["id"].as_str().ok_or(Error::Integrity("급전의 ID가 없습니다."))?;
    let terminal = |terminal: &Value| {
        let raw = rows(&document["geometry"]).iter().find(|row| row["id"] == *terminal);
        let layer = raw.and_then(|row| rows(&document["stackup"]).iter().find(|layer| layer["id"] == row["layer_id"]));
        json!({"id":terminal,"name":raw.map(|row| view.label("geometry", row)),
            "layer":layer.map(|row| &row["name"]),"included_in_em":raw.map(|row| &row["include_in_em"])})
    };
    let fields = view.fields("port", id)?;
    let quantities = [("resistance", &port["resistance"]), ("validity_hz.min", &port["validity_hz"]["min"]),
        ("validity_hz.max", &port["validity_hz"]["max"])];
    let sources = quantities.into_iter().map(|(key, raw)| Ok((key, view.quantity(raw)?.0["source_refs"].clone())))
        .collect::<Result<BTreeMap<_, _>>>()?;
    Ok(json!({"id":port["id"],"name":port["name"],"kind":port["kind"],"fields":fields,"sources":sources,
        "reference_plane":port["reference_plane"],"terminals":[terminal(&port["positive_geometry_id"]),
            terminal(&port["reference_geometry_id"])],"marker":canvas_scene::port_marker(document, port),
        "connection_expectations":port_connection_expectations(document, port),
        "adoption_evidence":crate::pcb_selection::port_adoption_evidence(document, port)?}))
}

/// @brief 두 단자 ID를 모두 지정한 규칙만 찾아 저장한 선언을 하나씩 반환한다.
fn port_connection_expectations(document: &Value, port: &Value) -> Vec<Value>
{
    let (Some(signal), Some(reference)) = (port["positive_geometry_id"].as_str(), port["reference_geometry_id"].as_str()) else
    {
        return Vec::new();
    };
    if signal == reference
    {
        return Vec::new();
    }

    rows(&document["connections"]).iter().filter_map(|rule| {
        let [first, second] = rows(&rule["object_ids"]) else
        {
            return None;
        };
        if !((first == signal && second == reference) || (first == reference && second == signal))
        {
            return None;
        }

        let kind = rule["kind"].as_str().unwrap_or_default();
        Some(json!({"id":rule["id"],"name":rule["name"],
            "relation":super::design_rule_view::connection_kind_label(kind)}))
    }).collect()
}

/// @brief 봉인 원본의 탐색 이름을 편집 화면과 같은 순서로 반환한다.
pub(super) fn editor_items(document: &Value) -> Result<Vec<Value>>
{
    Ok(View::new(document)?.items())
}

struct View<'a>
{
    document: &'a Value,
    labels: BTreeMap<String, String>,
}

impl<'a> View<'a>
{
    fn new(document: &'a Value) -> Result<Self>
    {
        Ok(Self { document, labels: canvas_scene::labels(rows(&document["geometry"]))? })
    }

    /// @brief 원본 이름과 개정에서 계산한 임시 표시 이름을 함께 유지한다.
    fn label<'b>(&'b self, collection: &str, item: &'b Value) -> &'b str
    {
        item["name"].as_str().unwrap_or_else(|| match collection
        {
            "board" => "기판 01",
            "geometry" => item["id"].as_str().and_then(|id| self.labels.get(id)).map(String::as_str).unwrap_or(""),
            _ => "",
        })
    }

    fn item(&self, kind: &str, collection: &str, item: &Value) -> Value
    {
        json!({"kind": kind, "id": item["id"], "name": item["name"], "label": self.label(collection, item),
            "name_state": if item.get("name").is_some() { "stored" } else { "temporary" }})
    }

    fn items(&self) -> Vec<Value>
    {
        let document = self.document;
        let mut items = vec![json!({"kind": "project", "id": document["project_id"], "name": document["metadata"]["name"],
            "label": document["metadata"]["name"], "name_state": "stored"})];
        items.extend(parameters(document).map(|(_, item)| self.item("parameter", "parameters", item)));
        if !document["board"].is_null()
        {
            items.push(self.item("board", "board", &document["board"]));
        }
        for (kind, collection) in PRIMARY
        {
            items.extend(rows(&document[collection]).iter().map(|item| self.item(kind, collection, item)));
        }
        for (kind, collection) in PCB
        {
            items.extend(self.pcb_rows(collection).iter().map(|item| self.item(kind, collection, item)));
        }
        items
    }

    fn pcb_rows(&self, collection: &str) -> &[Value]
    {
        let parent = if collection == "cutouts" { "board" } else { "pcb" };
        rows(&self.document[parent][collection])
    }

    fn selection(&self, selection: &Value) -> Result<Value>
    {
        let document = self.document;
        let (kind, id) = if selection.is_null()
        {
            ("project", document["project_id"].as_str().ok_or(Error::Schema("프로젝트 식별자가 없습니다."))?)
        }
        else
        {
            let keys = selection.as_object().filter(|keys| keys.len() == 2 && keys.contains_key("id") && keys.contains_key("kind"))
                .ok_or_else(|| Error::Schema("선택에는 kind와 id가 필요합니다.").at_field("selection"))?;
            let id = keys["id"].as_str().filter(|id| Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == *id))
                .ok_or_else(|| Error::Schema("선택 식별자가 유효하지 않습니다.").at_field("selection.id"))?;
            let kind = keys["kind"].as_str().ok_or(Error::Schema("선택 객체의 종류가 필요합니다."))?;
            (kind, id)
        };
        let fields = self.fields(kind, id)?;
        let coordinate_table = fields.iter().any(|field| field["editor"] == "coordinate_table");
        let mut result = json!({"profile": PROFILE, "project_id": document["project_id"], "revision_id": document["revision_id"],
            "metadata": {"name": document["metadata"]["name"], "description": document["metadata"]["description"]},
            "selection": {"kind": kind, "id": id, "fields": fields}});
        if let Some(links) = self.port_links(id)?
        {
            result["port_links"] = links;
        }
        if coordinate_table
        {
            result["coordinate_choices"] = json!(self.parameter_choices(Some("length")));
        }
        Ok(result)
    }

    /// @brief 선택한 도체와 급전의 관련 조건을 원래 매개변수에서 읽는다.
    fn port_links(&self, id: &str) -> Result<Option<Value>>
    {
        let ports = rows(&self.document["ports"]);
        let Some(port) = ports.iter().find(|port| ["id", "positive_geometry_id", "reference_geometry_id"].iter()
            .any(|key| port[*key] == id)).or_else(|| ports.first())
        else
        {
            return Ok(None);
        };
        let scalars = [("reference_impedance_ohm", &port["resistance"], "impedance"),
            ("frequency_min_hz", &port["validity_hz"]["min"], "frequency"), ("frequency_max_hz", &port["validity_hz"]["max"], "frequency")];
        let mut links = json!({"id": port["id"], "label": port["name"], "terminal_ids": [port["positive_geometry_id"], port["reference_geometry_id"]],
            "reference_plane": port["reference_plane"].as_str().unwrap_or("")});
        let mut sources = BTreeSet::new();
        for (key, raw, dimension) in scalars
        {
            links[key] = json!(super::design_validation::scalar(self.document, raw, dimension)?);
            let (value, _) = self.quantity(raw)?;
            sources.extend(rows(&value["source_refs"]).iter().filter_map(Value::as_str));
        }
        links["source_ref_count"] = json!(sources.len());
        Ok(Some(links))
    }

    /// @brief 표의 선택 값은 이름과 별도로 원래 UUID를 보낸다.
    fn parameter_choices(&self, dimension: Option<&str>) -> Vec<Value>
    {
        parameters(self.document).filter(|(_, value)| dimension.is_none_or(|dimension| value["quantity"]["dimension"] == dimension))
            .map(|(key, value)| json!({"value": key, "label": value["name"]})).collect()
    }

    fn quantity<'b>(&'b self, value: &'b Value) -> Result<(&'b Value, &'b str)>
    {
        if let Some(id) = value["parameter_id"].as_str()
        {
            let quantity = self.document["parameters"][id].get("quantity").ok_or(Error::Schema("참조한 매개변수가 없습니다."))?;
            return Ok((quantity, id));
        }
        Ok((value, ""))
    }
}

fn contact_component<'a>(groups: &'a Value, id: &Value) -> Option<&'a Value>
{
    rows(groups).iter().find(|group| rows(group).contains(id))
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn parameters(document: &Value) -> impl Iterator<Item = (&String, &Value)>
{
    document["parameters"].as_object().into_iter().flatten()
}
