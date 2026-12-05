//! @brief 정밀 편집의 원본 수량, 명시 후보, 적용과 보존 이력을 공개한다.

use super::*;
use super::design_edit::{copper,pattern};

mod centerline;
mod dimensions;
mod join;
mod origin;
mod planar;
pub(in crate::project) mod transform;

pub(crate) const PROFILE: &str = "rfad.precision-editor/0.1";
pub(crate) const GET: &str = "precision.get";
pub(crate) const PREVIEW: &str = "precision.preview";
pub(crate) const APPLY: &str = "precision.apply";
const COMMAND: &str = "geometry.precision.apply";
const MAX_SELECTION: usize = 16;
const MAX_DTO: usize = 256 * 1024;
const INVALIDATION: &[&str] = &["revision","geometry","physics","network","design_checks","metrics","assessment","exports"];

struct Operation
{
    name: &'static str,
    label: &'static str,
    fields: &'static [&'static str],
}

const OPERATIONS: &[Operation] = &[
    Operation {name:"rotate",label:"회전",fields:&["pivot_x_mm","pivot_y_mm","angle_deg"]},
    Operation {name:"mirror",label:"미러",fields:&["axis","offset_mm"]},
    Operation {name:"linear_pattern",label:"직선 반복 복사",fields:&["count","dx_mm","dy_mm"]},
    Operation {name:"circular_pattern",label:"원형 반복 복사",fields:&["count","pivot_x_mm","pivot_y_mm","step_deg"]},
    Operation {name:"edit_linear_pattern",label:"직선 반복 설정 편집",fields:&["count","dx_mm","dy_mm"]},
    Operation {name:"edit_circular_pattern",label:"원형 반복 설정 편집",fields:&["count","pivot_x_mm","pivot_y_mm","step_deg"]},
    Operation {name:"detach_pattern",label:"반복 연결 해제",fields:&[]},
    Operation {name:"copper_pour",label:"구리면 자동 채움",fields:&["clearance_mm","tolerance_mm"]},
    Operation {name:"restore_copper_outline",label:"구리면 원래 경계 복원",fields:&[]},
    Operation {name:"curve_chamfer",label:"선과 원호 사이 모따기",fields:&["first_setback_mm","second_setback_mm"]},
    Operation {name:"line_fillet",label:"두 직선 사이 필렛",fields:&["radius_mm"]},
    Operation {name:"curved_fillet",label:"원호에 접하는 필렛",fields:&["radius_mm"]},
    Operation {name:"curve_trim",label:"교차점에서 선·원호 자르기",fields:&["target_id","keep"]},
    Operation {name:"curve_split",label:"선·원호 중심선 분할",fields:&["percent"]},
    Operation {name:"curve_extend",label:"선·원호 한쪽 끝 연장",fields:&["endpoint","distance_mm"]},
    Operation {name:"extend_to_boundary",label:"선택 경계까지 연장",fields:&["target_id","endpoint"]},
    Operation {name:"arc_offset",label:"원호 중심선 오프셋",fields:&["distance_mm"]},
    Operation {name:"dimension_set",label:"치수 변경",fields:&["dimension_key","value","unit"]},
    Operation {name:"bind_dimension",label:"매개변수 연결",fields:&["dimension_key","parameter_id"]},
    Operation {name:"union",label:"영역 합치기",fields:&[]},
    Operation {name:"difference",label:"첫 영역에서 빼기",fields:&[]},
    Operation {name:"intersection",label:"영역 교차",fields:&[]},
    Operation {name:"offset",label:"영역 오프셋",fields:&["distance_mm","join","mitre_limit"]},
];

const SUPPORTED: &[&str] = &["rotate","mirror","arc_offset","dimension_set","bind_dimension",
    "curve_split","curve_extend","curve_trim","extend_to_boundary","curve_chamfer","line_fillet","curved_fillet",
    "linear_pattern","circular_pattern","edit_linear_pattern","edit_circular_pattern","detach_pattern","copper_pour","restore_copper_outline",
    "union","difference","intersection","offset"];

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn exact(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|items| items.len() == keys.len() && keys.iter().all(|key| items.contains_key(*key)))
}

fn identity(value: &Value) -> Result<Uuid>
{
    Ok(serde_json::from_value(value.clone())?)
}

fn object<'a>(items: &'a [Value], id: &Value) -> Option<&'a Value>
{
    items.iter().find(|row| row["id"] == *id)
}

fn limits() -> Value
{
    json!({"max_selection":MAX_SELECTION,"max_output_regions":16,"max_region_points":64,"max_region_holes":8,
        "max_dto_bytes":MAX_DTO,"max_coordinate_mm":transform::MAX_MM,"max_origin_bytes":origin::ORIGIN_BYTES,"max_origin_records":origin::ORIGIN_ROWS})
}

fn engine() -> Value
{
    json!({"name":"rfad.precision","version":"0.1","available":true,"reason":""})
}

fn bounded(value: Value) -> Result<Value>
{
    if canonical_bytes(&value)?.len() > MAX_DTO
    {
        return Err(Error::Resource("정밀 편집 응답이 256 KiB를 초과했습니다.").at_field("selection_ids"));
    }
    Ok(value)
}

pub(crate) fn capabilities() -> Value
{
    json!({"profile":PROFILE,"geometry_solver_supported":true,"engine":engine(),"operations":SUPPORTED,"limits":limits(),
        "planar_engine":planar::backend(),"sketch_solver":super::sketch::capabilities(),"preview_required":true,"atomic_apply":true,"constraint_editor":"design.rules.get"})
}

struct Input<'a>
{
    expected: Uuid,
    selected: &'a [Value],
    operation: &'static str,
    values: &'a Value,
}

fn validate_input<'a>(method: &str, input: &'a Value) -> Result<Input<'a>>
{
    let keys: &[&str] = match method
    {
        GET => &["expected_revision","selection_ids"],
        PREVIEW => &["expected_revision","selection_ids","operation","values"],
        _ => &["expected_revision","selection_ids","operation","values","command_id","review_hash","reason"],
    };
    if !exact(input,keys)
    {
        return Err(Error::Schema("정밀 편집 요청의 원래 필드가 다릅니다."));
    }
    let expected = identity(&input["expected_revision"])?;
    let selected = input["selection_ids"].as_array().filter(|rows| rows.len() <= MAX_SELECTION)
        .ok_or_else(|| Error::Resource("선택은 최대 16개 UUID입니다.").at_field("selection_ids"))?;
    let mut ids = BTreeSet::new();
    for raw in selected
    {
        if !ids.insert(identity(raw)?)
        {
            return Err(Error::Conflict("선택 객체가 중복됩니다.").at_field("selection_ids"));
        }
    }
    let values = &input["values"];
    let operation = if method == GET
    {
        ""
    }
    else
    {
        let operation = OPERATIONS.iter().find(|operation| input["operation"] == operation.name)
            .ok_or_else(|| Error::Unsupported("지원하지 않는 정밀 편집 작업입니다.").at_field("operation"))?;
        let mut fields = operation.fields.to_vec();
        if operation.name.contains("pattern") && operation.name != "detach_pattern" && values.get("excluded_instances").is_some()
        {
            fields.push("excluded_instances");
        }
        if !exact(values,&fields)
        {
            return Err(Error::Schema("정밀 편집에 명시한 수치 입력의 필드가 다릅니다.").at_field("values"));
        }
        operation.name
    };
    if method == APPLY && input["reason"].as_str().is_none_or(|reason|
        reason.chars().count() > 512 || reason.chars().any(|character| character <= '\u{1f}' || character == '\u{7f}'))
    {
        return Err(Error::Schema("정밀 편집 사유는 제어 문자 없이 최대 512자로 입력하십시오.").at_field("reason"));
    }
    Ok(Input {expected,selected,operation,values})
}

fn selection(document: &Value, selected: &[Value]) -> Result<Vec<Value>>
{
    selected.iter().map(|id| object(rows(&document["geometry"]),id).cloned()
        .ok_or_else(|| Error::Conflict("선택 객체가 현재 개정에 없습니다.").at_field("selection_ids"))).collect()
}

fn reason(document: &Value, selected: &[Value], operation: &str) -> (&'static str, bool)
{
    let Some(first) = selected.first()
    else
    {
        return ("도체 객체를 선택하십시오.",true);
    };
    if !SUPPORTED.contains(&operation)
    {
        return ("이 작업의 네이티브 경로를 준비 중입니다.",false);
    }
    if copper::is_operation(operation)
    {
        return (copper::review_reason(document,selected,operation),true);
    }
    if matches!(operation,"dimension_set" | "bind_dimension" | "arc_offset" | "offset") && selected.len() != 1
    {
        return ("이 작업에는 객체 한 개를 선택하십시오.",true);
    }
    if planar::is_operation(operation)
    {
        return (planar::reason(document,selected,operation),true);
    }
    if matches!(operation,"dimension_set" | "bind_dimension")
    {
        let key = if operation == "dimension_set" {"editable"} else {"binding_supported"};
        return (if dimensions::view(document,first).iter().any(|row| row[key] == true)
            {""} else {"선택 객체에 지원하는 직접 치수가 없습니다."},true);
    }
    if matches!(operation,"curve_split" | "curve_extend" | "curve_trim" | "extend_to_boundary")
    {
        return (centerline_reason(document,selected,operation),true);
    }
    if matches!(operation,"curve_chamfer" | "line_fillet" | "curved_fillet")
    {
        return (join_reason(document,selected,operation),true);
    }
    if operation == "arc_offset"
    {
        if first["kind"] != "arc_path"
        {
            return ("원의 중심과 전개각을 유지하면서 이동할 원호를 선택하십시오.",true);
        }
        if first["radius"].get("parameter_id").is_some() || first["radius"]["value_si"].is_null()
        {
            return ("원호 반경이 매개변수에 연결되었거나 미정입니다.",true);
        }
        if super::design_edit::validate_removed_geometry(document,first["id"].as_str().unwrap_or_default()).is_err()
        {
            return ("연결 관계나 급전에서 참조한 중심선을 먼저 검토하십시오.",true);
        }
        return ("",true);
    }
    if matches!(operation,"edit_linear_pattern" | "edit_circular_pattern" | "detach_pattern")
    {
        return (if pattern::settings(document,selected,operation).is_ok()
            {""} else {"편집할 반복에 속한 고유한 사본을 선택하세요."},true);
    }
    if matches!(operation,"linear_pattern" | "circular_pattern")
    {
        if selected.len()*2 > MAX_SELECTION
        {
            return ("원본과 복사본을 합쳐 최대 16개까지 지원합니다.",true);
        }
        if selected.iter().flat_map(|row| rows(&row["pad_ids"])).any(|pad| object(selected,pad).is_none())
        {
            return ("비아를 복사할 때 연결한 모든 패드를 함께 선택하십시오.",true);
        }
    }
    for row in selected
    {
        let locked = |quantity: &Value| quantity.get("parameter_id").is_some() || quantity["value_si"].is_null();
        if transform::visit_points_mut(&mut row.clone(),|point| {
            if rows(point).iter().any(locked) { Err(Error::Conflict("위치 미정 또는 매개변수 결합")) } else { Ok(()) }
        }).is_err()
        {
            return ("위치가 미정이거나 매개변수에 연결되어 있습니다. 해당 속성/매개변수를 편집하십시오.",true);
        }
        if operation != "linear_pattern" && (row["kind"] == "arc_path"
            && (locked(&row["start_angle"]) || operation == "mirror" && locked(&row["sweep_angle"]))
            || row["kind"] == "pad" && row["pad_shape"] == "rectangle" && locked(&row["rotation"]))
        {
            return ("변환 각도가 미정이거나 매개변수에 연결되어 있습니다. 해당 매개변수를 편집하십시오.",true);
        }
    }
    ("",true)
}

fn centerline_reason(document: &Value, selected: &[Value], operation: &str) -> &'static str
{
    let single = matches!(operation,"curve_split" | "curve_extend");
    let is_centerline = |row: &Value| matches!(row["kind"].as_str(),Some("line_path" | "arc_path"));
    if single
    {
        if selected.len() != 1 || !is_centerline(&selected[0])
        {
            return "분할하거나 연장할 열린 선 또는 원호 하나를 선택하십시오.";
        }
        let id = &selected[0]["id"];
        let sketch = rows(&document["extensions"]["rfad.sketch-constraints"]["groups"]);
        if sketch.iter().flat_map(|group| rows(&group["constraints"]).iter().chain(rows(&group["protected"])))
            .flat_map(|relation| rows(&relation["refs"])).any(|reference| reference["id"] == *id)
        {
            return "스케치 구속이 참조하는 도체입니다. 구속을 먼저 편집하십시오.";
        }
        return referenced(document,id);
    }
    if selected.len() != 2 || !selected.iter().all(is_centerline)
    {
        return "편집할 도체와 경계 도체를 선 또는 원호로 두 개 선택하십시오.";
    }
    if selected[0]["frame_id"] != selected[1]["frame_id"] || selected[0]["layer_id"] != selected[1]["layer_id"]
    {
        return "같은 좌표계와 층의 도체 두 개를 선택하십시오.";
    }
    ""
}

fn join_reason(document: &Value, selected: &[Value], operation: &str) -> &'static str
{
    if selected.len() != 2 || !selected.iter().all(|row| matches!(row["kind"].as_str(),Some("line_path" | "arc_path")))
    {
        return "공통 끝점을 가진 선·원호 도체 두 개를 선택하십시오.";
    }
    let line = |row: &Value| row["kind"] == "line_path";
    if operation == "line_fillet" && !selected.iter().all(line)
    {
        return "공통 끝점을 가진 직선 도체 두 개를 선택하십시오.";
    }
    if operation == "curved_fillet" && selected.iter().all(line)
    {
        return "하나 이상의 열린 원호를 선택하십시오.";
    }
    let fields = ["frame_id","layer_id","net_id","material_ref","role","include_in_em","include_in_export"];
    if fields.into_iter().any(|key| selected[0][key] != selected[1][key])
    {
        return "같은 좌표계, 층, 넷, 재료, 역할, 선폭 및 포함 상태인 도체만 연결할 수 있습니다.";
    }
    selected.iter().map(|row| referenced(document,&row["id"])).find(|message| !message.is_empty()).unwrap_or("")
}

fn referenced(document: &Value, id: &Value) -> &'static str
{
    if rows(&document["ports"]).iter().any(|port| port["positive_geometry_id"] == *id || port["reference_geometry_id"] == *id)
    {
        return "포트가 참조한 영역입니다. 급전 의미를 자동으로 새 객체에 넘기지 않습니다.";
    }
    if rows(&document["connections"]).iter().any(|row| rows(&row["object_ids"]).contains(id))
    {
        return "기대 연결이 참조한 영역입니다. 먼저 연결 참조를 명시적으로 정리하십시오.";
    }
    if rows(&document["geometry"]).iter().any(|row| rows(&row["pad_ids"]).contains(id))
    {
        return "비아가 참조한 패드입니다. 참조를 자동 교체하지 않습니다.";
    }
    ""
}

fn labelled(row: &Value, labels: &BTreeMap<String,String>, include_layer: bool) -> Value
{
    let id = row["id"].as_str().unwrap_or_default();
    let label = labels.get(id).map(String::as_str).unwrap_or("원본 도체");
    let mut result = json!({"id":id,"label":label,"name":row["name"],"kind":row["kind"],"name_state":if row.get("name").is_some() {"stored"} else {"temporary"}});
    if include_layer
    {
        result["layer_id"] = row["layer_id"].clone();
    }
    result
}

fn dimension_rows(document: &Value, geometry: &[Value]) -> Vec<Value>
{
    geometry.iter().flat_map(|row| dimensions::view(document,row).into_iter().map(|mut item| {
        item["object_id"] = row["id"].clone();
        item
    })).collect()
}

fn view(document: &Value, request: &Input<'_>) -> Result<Value>
{
    let selected = selection(document,request.selected)?;
    let geometry = rows(&document["geometry"]);
    let labels = super::canvas_scene::labels(geometry)?;
    let operations = OPERATIONS.iter().map(|operation| {
        let (reason,_) = reason(document,&selected,operation.name);
        let mut item = json!({"id":operation.name,"label":operation.label,"enabled":reason.is_empty(),"reason":reason});
        if reason.is_empty() && matches!(operation.name,"edit_linear_pattern" | "edit_circular_pattern")
            && let Ok(values) = pattern::settings(document,&selected,operation.name)
        {
            item["values"] = values.clone();
        }
        if reason.is_empty() && operation.name == "copper_pour"
            && let Some(values) = selected.first().and_then(|row| copper::review_values(document,row))
        {
            item["values"] = values.clone();
        }
        item
    }).collect::<Vec<_>>();
    let parameters = document["parameters"].as_object().into_iter().flatten().map(|(id,row)|
        json!({"id":id,"label":row["name"],"dimension":row["quantity"]["dimension"],"status":row["quantity"]["status"],
            "derived":row.get("expression").is_some()})).collect::<Vec<_>>();
    bounded(json!({"profile":PROFILE,"project_id":document["project_id"],"revision_id":document["revision_id"],
        "items":geometry.iter().map(|row| labelled(row,&labels,true)).collect::<Vec<_>>(),
        "selection":selected.iter().map(|row| labelled(row,&labels,false)).collect::<Vec<_>>(),"operations":operations,
        "dimensions":dimension_rows(document,&selected),"parameters":parameters,"limits":limits(),"geometry_solver_supported":true,
        "planar_engine":planar::backend(),
        "sketch_solver":super::sketch::capabilities(),"constraint_editor":"design.rules.get","constraints_checked":false}))
}

struct Preview
{
    view: Value,
    change: Option<origin::Change>,
    origin: Uuid,
}

/// @brief 동일 원본에서 공개 후보의 적용 가능 여부와 재계산할 편집 본문을 만든다.
fn preview(document: &Value, input: &Value, request: &Input<'_>) -> Result<Preview>
{
    let mut view = json!({"profile":PROFILE,"project_id":document["project_id"],"revision_id":request.expected,
        "operation":request.operation,"selection_ids":request.selected,"limits":limits(),"physics_verified":false,"constraints_checked":false,
        "can_apply":false,"review_hash":null,"scene":null,"changes":[],"result_ids":[],"dimensions":[],"engine":null,"notices":[]});
    let candidate = || -> Result<_>
    {
        let original = selection(document,request.selected)?;
        let (reason,supported) = reason(document,&original,request.operation);
        if !reason.is_empty()
        {
            return Err(if supported {Error::Conflict(reason)} else {Error::Unsupported(reason)}.at_field("selection_ids"));
        }
        let base_hash = canonical_hash(document)?;
        let seed = canonical_hash(&json!({"base_content_hash":base_hash,"operation":request.operation,
            "values":request.values,"selection_ids":request.selected}))?;
        let id = Uuid::new_v5(&identity(&document["project_id"])?,format!("precision:{seed}").as_bytes());
        let mut engine = engine();
        let (original,mut revised) = if pattern::is_pattern(request.operation)
        {
            let (previous,next,metadata) = pattern::candidate(document,&original,request.operation,request.values,id)?;
            for (key,value) in metadata.as_object().into_iter().flatten()
            {
                engine[key] = value.clone();
            }
            (previous,next)
        }
        else if planar::is_operation(request.operation)
        {
            let revised = planar::candidate(document,&original,request.operation,request.values,id)?;
            engine = planar::backend();
            (original,revised)
        }
        else if copper::is_operation(request.operation)
        {
            let (previous,next,backend) = copper::edit_candidate(document,&original,request.operation,request.values)?;
            engine = backend;
            (previous,next)
        }
        else
        {
            let revised = replacement(document,request,&original,id)?;
            if original == revised
            {
                return Err(Error::Conflict("현재 원본과 같은 결과입니다. 변경할 값을 입력하십시오.").at_field("values"));
            }
            (original,revised)
        };
        check_replacements(document,&original,&mut revised,request.operation)?;
        let change = origin::prepare(document,input,&original,&revised,&engine,&base_hash,id)?;
        let size = canonical_bytes(&change.document)?.len();
        if size > 512*1024
        {
            return Err(Error::Resource("출처 사본을 포함한 프로젝트가 512 KiB를 초과했습니다.").at_field("selection_ids"));
        }
        Ok((original,revised,change,engine,id,size))
    };
    let (original,revised,change,engine,id,size) = match candidate()
    {
        Ok(value) => value,
        Err(error) =>
        {
            let details = match &error
            {
                Error::Diagnostic {details,..} => details.clone(),
                Error::FieldContext {path,..} => json!({"field_path":path}),
                _ => json!({}),
            };
            let message = error.to_string();
            let (code,message) = message.split_once(' ').unwrap_or(("E_SCHEMA",message.as_str()));
            view["notices"] = json!([{"severity":"blocker","code":code,"message":message,"details":details}]);
            return Ok(Preview {view:bounded(view)?,change:None,origin:Uuid::nil()});
        }
    };
    let direct = super::footprint_metadata::split(super::design_edit::copper::split(&change.forward).0).0;
    let extent = &direct["payload"]["replacement_origin"];
    let mut notices = vec![json!({"severity":"info","code":"I_PRECISION_ONLY",
        "message":"명시 기하 편집 후보입니다. 연결/목표 제약/제조 규칙은 적용 후 현재 개정에서 다시 검사하십시오."})];
    if planar::is_operation(request.operation)
    {
        notices.push(json!({"severity":"info","code":"I_PLANAR_REPLACEMENT",
            "message":"선택 영역을 새 다각형 UUID로 교체합니다. 원본/결과/출처 사본을 보존하며 자동 복구나 단순화는 수행하지 않습니다."}));
    }
    let scene = super::pcb_import::candidate_scene(&change.document)?;
    for omission in rows(&scene["omissions"])
    {
        if object(&revised,&omission["id"]).is_some()
        {
            notices.push(json!({"severity":"warning","code":"W_DISPLAY_OMISSION","message":omission["message"],"object_id":omission["id"]}));
        }
    }
    view["changes"] = changes(document,&change,&original,&revised)?;
    view["can_apply"] = json!(true);
    view["review_hash"] = extent["review_hash"].clone();
    view["scene"] = scene;
    view["result_ids"] = json!(revised.iter().map(|row| &row["id"]).collect::<Vec<_>>());
    view["dimensions"] = json!(dimension_rows(&change.document,&revised));
    view["notices"] = json!(notices);
    view["engine"] = engine;
    view["size"] = json!({"document_bytes":size,"document_limit_bytes":512*1024});
    Ok(Preview {view:bounded(view)?,change:Some(change),origin:id})
}

fn check_replacements(document: &Value, original: &[Value], replacements: &mut [Value], operation: &str) -> Result<()>
{
    let mut view = document.clone();
    let retained = rows(&document["geometry"]).iter().filter(|row| object(original,&row["id"]).is_none());
    view["geometry"] = json!(retained.chain(replacements.iter()).collect::<Vec<_>>());
    let mut names = BTreeSet::new();
    if rows(&view["geometry"]).iter().filter_map(|row| row["name"].as_str()).any(|name| !names.insert(name))
    {
        return Err(Error::Conflict("같은 도체 이름이 이미 있습니다.").at_field("geometry.name"));
    }
    for row in replacements
    {
        super::design_edit::validate_pcb_member_geometry(&view,row,"geometry")?;
        let id = row["id"].as_str().unwrap_or_default();
        if !copper::is_operation(operation)
        {
            super::design_edit::check_precision_geometry_dependency(document,id,object(original,&row["id"]),Some(row))?;
        }
    }
    Ok(())
}

fn replacement(document: &Value, request: &Input<'_>, original: &[Value], origin: Uuid) -> Result<Vec<Value>>
{
    let values = request.values;
    let row = &original[0];
    match request.operation
    {
        "dimension_set" => Ok(vec![dimensions::set(document,row,values)?]),
        "bind_dimension" => Ok(vec![dimensions::bind(document,row,values)?]),
        "curve_split" => centerline::split(document,row,values,origin),
        "curve_extend" => centerline::extend(document,row,values),
        "curve_trim" | "extend_to_boundary" => centerline::edit_to_boundary(document,original,values,request.operation),
        "curve_chamfer" => join::chamfer(document,original,values,origin),
        "line_fillet" | "curved_fillet" => join::fillet(document,original,values,request.operation,origin),
        "arc_offset" =>
        {
            let mut output = row.clone();
            let radius = transform::value(document,&row["radius"],"mm","geometry.radius")?;
            let radius = radius + transform::number(&values["distance_mm"],"distance_mm")?;
            if radius <= 0.0
            {
                return Err(Error::Geometry("오프셋 이후 원호 반경이 양수여야 합니다.").at_field("distance_mm"));
            }
            transform::update(document,&mut output["radius"],radius,"mm","geometry.radius")?;
            Ok(vec![output])
        }
        "rotate" | "mirror" =>
        {
            let change = transform::Transform::read(request.operation,values)?;
            original.iter().map(|row| change.shape(document,row)).collect()
        }
        _ => Err(Error::Unsupported("이 정밀 편집은 아직 네이티브 환경에서 지원하지 않습니다.")),
    }
}

fn changes(document: &Value, change: &origin::Change, original: &[Value], revised: &[Value]) -> Result<Value>
{
    let before = super::canvas_scene::labels(rows(&document["geometry"]))?;
    let after_rows = rows(&change.document["geometry"]);
    let after = super::canvas_scene::labels(after_rows)?;
    let mut changes = Vec::new();
    let label = |labels: &BTreeMap<String,String>, id: &str| labels.get(id).cloned().unwrap_or_else(|| id.to_owned());
    for row in original
    {
        if object(revised,&row["id"]).is_none()
        {
            let id = row["id"].as_str().unwrap_or_default();
            changes.push(json!({"id":id,"label":label(&before,id),"action":"remove"}));
        }
    }
    for row in revised
    {
        let id = row["id"].as_str().unwrap_or_default();
        let old = object(original,&row["id"]);
        if old != Some(row)
        {
            changes.push(json!({"id":id,"label":label(&after,id),"action":if old.is_some() {"modify"} else {"create"}}));
        }
    }
    for id in &change.derived
    {
        let id = id.to_string();
        let action = if after.contains_key(&id) { if before.contains_key(&id) {"modify"} else {"create"} } else {"remove"};
        changes.push(json!({"id":id,"label":label(&after,&id),"action":action}));
    }
    Ok(json!(changes))
}

impl Project
{
    /// @brief 정밀 편집의 선택 치수와 후보를 현재 개정에서만 읽는다.
    pub(crate) fn public_precision_read(&self, method: &str, input: &Value) -> Result<Value>
    {
        let request = validate_input(method,input)?;
        let document = self.precision_revision(request.expected)?;
        if method == GET
        {
            return view(&document,&request);
        }
        Ok(preview(&document,input,&request)?.view)
    }

    /// @brief 실제 편집과 출처 및 원래 검토 응답을 동일한 개정·영수증으로 게시한다.
    pub(crate) fn public_precision_apply(&mut self, epoch: Uuid, key: &str, digest: String, input: &Value, now: i64) -> Result<Value>
    {
        let request = validate_input(APPLY,input)?;
        let hash = input["review_hash"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or_else(|| Error::Integrity("정밀 편집에 검토한 해시가 필요합니다.").at_field("review_hash"))?;
        let command_id = identity(&input["command_id"])?;
        let key = external_key(epoch,key)?;
        self.reject_other_response_key(key,&digest,now)?;
        if let Some(record) = self.state.receipts.get(&key)
        {
            let public = record.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at,&record.request_hash,&digest,now)?;
            return response(record);
        }
        if self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 키가 다른 작업을 가리킵니다."));
        }
        self.check_epoch(epoch,now)?;
        self.replay_or_check(key,command_id,request.expected,&digest)?;
        let before = self.precision_revision(request.expected)?;
        let preview = preview(&before,input,&request)?;
        let change = preview.change.ok_or_else(|| Error::Conflict("정밀 편집 후보의 차단 원인을 해결하십시오.").at_field("values"))?;
        if preview.view["review_hash"] != hash
        {
            return Err(Error::Conflict("검토한 후보와 입력, 원본 또는 엔진이 다릅니다.").at_field("review_hash"));
        }
        let revision_id = Uuid::new_v4();
        let invalidation = INVALIDATION.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let mut history = self.edit_history().clone();
        history.record(Edit {before:request.expected,after:revision_id,command_id:Some(command_id),target:EditTarget::Archive {
            changed_ids:change.ids.clone(),undo_changed_ids:Some(origin::change(&change.document,&change.inverse)?.ids),
            undo_invalidation:invalidation.clone(),redo_invalidation:invalidation.clone(),
        }});
        let editor = json!({"operation":request.operation,"values":request.values,"review_hash":hash,"reason":input["reason"]});
        let migration = (before["schema_version"] != change.document["schema_version"]).then(||
            json!({"from":before["schema_version"],"to":change.document["schema_version"],"original_revision":request.expected}));
        self.commit_edit(change.document,PendingEdit {request_key:key,request_hash:digest,command_id,revision_id,
            changed_ids:change.ids,invalidation_set:Some(invalidation),history_action:None,public_expires_at:Some(now+RETENTION_SECONDS),
            native_command:Some(NativeCommand::Precision {forward:change.forward,inverse:change.inverse,editor,schema_migration:migration,
                selection_ids:preview.view["result_ids"].clone(),origin_id:preview.origin}),
        },history)?;
        response(self.state.receipts.get(&key).ok_or(Error::Integrity("정밀 편집 적용 영수증이 없습니다."))?)
    }

    fn precision_revision(&self, expected: Uuid) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("정밀 편집의 기준 개정이 현재 개정과 다릅니다.").at_field("expected_revision"));
        }
        self.read_revision(expected)
    }
}

fn response(record: &ReceiptRecord) -> Result<Value>
{
    let (Some(NativeCommand::Precision {editor,selection_ids,origin_id,schema_migration,..}),Some(public)) = (&record.native_command,&record.public)
    else
    {
        return Err(Error::Conflict("정밀 편집에 사용한 원래 영수증이 아닙니다."));
    };
    let receipt = &record.receipt;
    let mut response = json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,"revision_hash":receipt.revision_hash,
        "changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,"history":public.history,
        "review_hash":editor["review_hash"],"selection_ids":selection_ids,"origin_id":origin_id});
    if let Some(migration) = schema_migration
    {
        response["schema_migration"] = migration.clone();
    }
    Ok(response)
}

/// @brief 정밀 출처를 가진 설계의 직접 이동을 기존 도체 편집·반복 갱신에 연결한다.
pub(super) fn linked_move(document: &Value, request: &MoveRequest) -> Result<Option<Value>>
{
    if document["extensions"].get(origin::EXTENSION).is_none()
    {
        return Ok(None);
    }
    let offsets = request.offsets_m()?;
    if offsets == [0.0,0.0]
    {
        return Err(Error::Conflict("이동량이 0입니다.").at_field("values"));
    }
    let mut row = object(rows(&document["geometry"]),&json!(request.geometry_id)).cloned()
        .ok_or_else(|| Error::Conflict("선택한 패턴이 없습니다.").at_field("values.id"))?;
    transform::visit_points_mut(&mut row,|point| crate::translate::translate_point(point,offsets))?;
    Ok(Some(row))
}

/// @brief 구형 파일에서 처음 정밀 편집을 한 뒤에는 이력에서 승격한 스키마를 유지한다.
pub(super) fn history_schema(first: &Value, second: &Value) -> Option<Value>
{
    let (before,after) = if first["schema_version"] == "rfad.project/0.6" {(second,first)} else {(first,second)};
    if before["schema_version"] == after["schema_version"] || after["schema_version"] != "rfad.project/0.6"
    {
        return None;
    }
    let old = rows(&before["extensions"][origin::EXTENSION]["records"]);
    let new = rows(&after["extensions"][origin::EXTENSION]["records"]);
    (new.len() == old.len()+1 && old.iter().all(|record| object(new,&record["id"]) == Some(record))
        && new.iter().any(|record| object(old,&record["id"]).is_none() && record["base_revision"] == before["revision_id"]))
        .then(|| json!("rfad.project/0.6"))
}

pub(crate) fn supported_archive(editor: &Value) -> bool
{
    editor["operation"].as_str().is_some_and(|operation| SUPPORTED.contains(&operation))
}

/// @brief 보존한 명령이 두 개정의 원본과 역방향을 재현할 때만 공개 보존 ZIP에 연결한다.
pub(crate) fn archive_commands(before: &Value, after: &Value, forward: &Value, inverse: &Value) -> Result<(Vec<Uuid>,Vec<Uuid>)>
{
    let replay = origin::change(before,forward)?;
    let mut previous = origin::change(after,inverse)?;
    previous.document["schema_version"] = before["schema_version"].clone();
    if editable_archive_hash(&replay.document)? != editable_archive_hash(after)?
        || editable_archive_hash(&previous.document)? != editable_archive_hash(before)?
    {
        return Err(Error::Integrity("정밀 편집의 원래 명령과 역명령이 실제 개정과 다릅니다."));
    }
    Ok((replay.ids,previous.ids))
}
