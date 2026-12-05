//! @brief PCB 원본, 미정 값 및 명시적인 형상 편집 폼을 읽는다.

use super::*;

const SHAPES: &[&str] = &["circle", "rectangle", "capsule", "polygon"];
const PROHIBITIONS: [(&str, &str); 5] = [
    ("tracks", "선과 원호"), ("vias", "비아와 도금 홀"), ("pads", "패드"),
    ("copper_pours", "도체 영역"), ("footprints", "풋프린트"),
];

pub(super) fn view(document: &Value, input: &Value) -> Result<Value>
{
    if !input.as_object().is_some_and(|map| ["expected_revision", "section", "record_id"].iter().all(|key| map.contains_key(*key))
        && map.keys().all(|key| matches!(key.as_str(), "expected_revision" | "section" | "record_id" | "shape_kind" | "definition_mode" | "envelope_kind")))
    {
        return Err(Error::Schema("PCB 폼 조회의 입력 필드가 다릅니다."));
    }
    let overview = input["section"] == "overview";
    let section = (!overview).then(|| Section::parse(&input["section"])).transpose()?;
    validate_modes(input, section.map(|item| item.name))?;
    if !input["record_id"].is_null()
    {
        identifier(&input["record_id"])?;
    }
    let owners = owner_map(document);
    let mut items = Vec::new();
    for section in SECTIONS
    {
        for row in section.records(document)
        {
            let id = row["id"].as_str().unwrap_or_default();
            items.push(json!({"collection": section.path, "section": section.name, "id": id, "label": row["name"], "name": row["name"],
                "owner_footprint_id": owners.get(&(section.collection, id)), "record": row, "missing_fields": missing_fields(row, "record")}));
        }
    }
    let geometry = rows(&document["geometry"]);
    let labels = super::super::canvas_scene::labels(geometry)?;
    let label = |row: &Value| labels.get(row["id"].as_str().unwrap_or_default()).map(String::as_str).unwrap_or("원본 객체");
    let linked = |kind: &str| geometry.iter().filter(|row| row["kind"] == kind)
        .map(|row| json!({"id": row["id"], "label": label(row)})).collect::<Vec<_>>();
    let frames = document["frames"].as_object().into_iter().flatten().map(|(id, row)|
        json!({"id": row["id"], "label": if id == "world" { "전체 좌표계" } else { "기판 좌표계" }})).collect::<Vec<_>>();
    let layers = rows(&document["stackup"]).iter().filter(|row| row["role"] == "conductor").collect::<Vec<_>>();
    let parameters = document["parameters"].as_object().into_iter().flat_map(|map| map.values()).map(|row|
        json!({"id": row["id"], "label": row["name"], "dimension": row["quantity"]["dimension"], "derived": row.get("expression").is_some()})).collect::<Vec<_>>();
    let holes = rows(&document["pcb"]["holes"]).iter().map(|row| json!({"id": row["id"], "label": row["name"]}))
        .chain(linked("via")).collect::<Vec<_>>();
    let mut members = geometry.iter().map(|row| json!({"value": {"collection": "geometry", "id": row["id"]}, "label": label(row)})).collect::<Vec<_>>();
    for collection in ["holes", "apertures", "keepouts"]
    {
        members.extend(rows(&document["pcb"][collection]).iter().map(|row|
            json!({"value": {"collection": collection, "id": row["id"]}, "label": row["name"]})));
    }
    let has_board = !document["board"].is_null();
    let mut offered = operations().map(|(section, action, label)| json!({"id": format!("{}.{action}", section.name),
        "label": format!("{} {label}", section.label), "allowed": has_board, "reason": if has_board { "" } else { "기판이 필요합니다." }})).collect::<Vec<_>>();
    offered.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
    let mut limits = limits();
    limits["max_dto_bytes"] = json!(MAX_DTO);
    let mut result = json!({"profile": PROFILE, "project_id": document["project_id"], "revision_id": document["revision_id"],
        "source_revision_id": document["revision_id"], "rows": items, "limits": limits, "layers": layers, "nets": document["nets"], "materials": document["materials"],
        "surfaces": rows(&document["extensions"]["rfad.physical_setup"]["surfaces"]), "frames": frames, "parameters": parameters,
        "pads": linked("pad"), "holes": holes, "artwork_layers": rows(&document["pcb"]["artwork_layers"]),
        "form": null, "operation_inputs": {}, "scene": pcb_import::candidate_scene(document)?, "member_choices": members, "operations": offered,
        "preflight": {"manufacturing_verified": false, "measurement_verified": false, "solver_mechanical_supported": false,
            "solver_mechanical_scope": "uncut_rectangular_pcb"}});
    if let Some(section) = section
    {
        add_form(document, input, section, &owners, &mut result)?;
    }
    bounded(result)
}

fn validate_modes(input: &Value, section: Option<&str>) -> Result<()>
{
    if input.get("shape_kind").is_some_and(|kind| !kind.as_str().is_some_and(|name| SHAPES.contains(&name)))
    {
        return Err(Error::Unsupported("지원하지 않는 형상 종류입니다.").at_field("shape_kind"));
    }
    if input.get("definition_mode").is_some_and(|mode| section != Some("aperture")
        || !matches!(mode.as_str(), Some("explicit_shape" | "pad_margin")))
    {
        return Err(Error::Unsupported("지원하지 않는 개구 정의입니다.").at_field("definition_mode"));
    }
    if input.get("envelope_kind").is_some_and(|kind| section != Some("footprint") || !(kind.is_null()
        || kind.as_str().is_some_and(|name| SHAPES.contains(&name))))
    {
        return Err(Error::Unsupported("지원하지 않는 배치 외곽입니다.").at_field("envelope_kind"));
    }
    Ok(())
}

fn add_form(document: &Value, input: &Value, section: Section, owners: &BTreeMap<(&str, &str), &Value>, result: &mut Value) -> Result<()>
{
    let record_id = &input["record_id"];
    let kind = input["shape_kind"].as_str().unwrap_or("circle");
    let original = match object(section.records(document), record_id)
    {
        Some(row) => row.clone(),
        None if record_id.is_null() => new_record(document, section, kind)?,
        None => return Err(Error::Conflict("선택한 PCB 원본이 없습니다.").at_field("record_id")),
    };
    let mut row = original.clone();
    if section.name == "keepout" && row.get("all_conductor_layers").is_none()
    {
        row["all_conductor_layers"] = json!(false);
    }
    match section.name
    {
        "aperture" if input.get("definition_mode").is_some() && input["definition_mode"] != row["definition"]["mode"] =>
        {
            row["definition"] = if input["definition_mode"] == "pad_margin"
            {
                json!({"mode": "pad_margin", "pad_id": null, "margin": length(), "size_ratio": missing("dimensionless", "1")})
            }
            else
            {
                json!({"mode": "explicit_shape", "shape": shape(kind)})
            };
        }
        "footprint" if input.get("envelope_kind").is_some() =>
        {
            row["placement_envelope"] = input["envelope_kind"].as_str().map(shape).unwrap_or(Value::Null);
        }
        _ => (),
    }
    if input.get("shape_kind").is_some()
    {
        if row.get("shape").is_some() && row["shape"]["kind"] != kind
        {
            row["shape"] = shape(kind);
        }
        if row["definition"]["mode"] == "explicit_shape" && row["definition"]["shape"]["kind"] != kind
        {
            row["definition"]["shape"] = shape(kind);
        }
    }
    let fields = Fields::read(document, &row, section, result)?;
    result["form"] = json!({"section": section.name, "record_id": record_id, "original_record": original, "record": row, "fields": fields});
    let operations = &mut result["operation_inputs"];
    let set = format!("{}.set", section.name);
    let remove = format!("{}.remove", section.name);
    operations[&set] = json!({"record": row});
    operations[&remove] = json!({"id": row["id"]});
    match section.name
    {
        "artwork_layer" =>
        {
            operations[&set]["remove_aperture_ids"] = json!([]);
            operations[&remove]["remove_aperture_ids"] = json!(rows(&document["pcb"]["apertures"]).iter()
                .filter(|item| item["artwork_layer_id"] == row["id"]).map(|item| &item["id"]).collect::<Vec<_>>());
        }
        "footprint" =>
        {
            operations["footprint.place"] = json!({"id": row["id"], "placement": row["placement"]});
            operations["footprint.detach"] = json!({"id": row["id"]});
            operations[&remove]["remove_members"] = row["members"].clone();
            operations["footprint.member_edit"] = member_input(&row, json!([]));
        }
        _ =>
        {
            if let Some(parent) = owners.get(&(section.collection, row["id"].as_str().unwrap_or_default()))
                .and_then(|owner| object(rows(&document["pcb"]["footprints"]), owner))
            {
                let changes = json!([{"collection": section.collection, "id": row["id"], "record": row}]);
                operations["footprint.member_edit"] = member_input(parent, changes);
            }
        }
    }
    Ok(())
}

fn member_input(owner: &Value, changes: Value) -> Value
{
    json!({"id": owner["id"], "members": owner["members"], "pins": owner["pins"],
        "placement_envelope": owner["placement_envelope"], "changes": changes})
}

fn new_record(document: &Value, section: Section, kind: &str) -> Result<Value>
{
    if document["board"].is_null() && matches!(section.name, "cutout" | "hole" | "keepout")
    {
        return Err(Error::Conflict("PCB 형상에는 기판 원본이 필요합니다.").at_field("board"));
    }
    let project = identifier(&document["project_id"])?;
    let revision = identifier(&document["revision_id"])?;
    let id = Uuid::new_v5(&project, format!("pcb:{revision}:{}:{kind}", section.name).as_bytes());
    let names = section.records(document).iter().filter_map(|row| row["name"].as_str()).collect::<BTreeSet<_>>();
    let name = (1..=section.limit+1).map(|index| format!("{} {index:02}",section.label))
        .find(|name| !names.contains(name.as_str())).ok_or(Error::Resource("PCB 새 객체의 이름 후보 한도를 초과했습니다."))?;
    let mut row = json!({"id": id, "name": name, "source_refs": [], "origin": null});
    if matches!(section.name, "cutout" | "hole" | "keepout")
    {
        row["frame_id"] = document["frames"]["board"]["id"].clone();
        row["shape"] = shape(kind);
    }
    match section.name
    {
        "cutout" => row["surface_cut_ids"] = json!([]),
        "hole" =>
        {
            row["span"] = json!({"kind": "through_base_stackup"});
            row["tool_diameter"] = length();
            row["surface_cut_ids"] = json!([]);
            row["plating"] = json!({"state": "unknown", "thickness": length(), "material_ref": null, "net_id": null, "pad_ids": []});
        }
        "footprint" =>
        {
            for key in ["reference", "value", "library_id", "placement_envelope"]
            {
                row[key] = Value::Null;
            }
            row["members"] = json!([]);
            row["pins"] = json!([]);
            row["edit_state"] = json!("custom");
            row["placement"] = json!({"origin": point(), "rotation": angle(), "side": null});
        }
        "artwork_layer" =>
        {
            row["role"] = json!("solder_mask");
            row["side"] = json!("top");
            row["use_state"] = json!("unknown");
            row["physical_surface_id"] = Value::Null;
        }
        "aperture" =>
        {
            let active = rows(&document["pcb"]["artwork_layers"]).iter().filter(|row| row["use_state"] == "used").collect::<Vec<_>>();
            row["artwork_layer_id"] = if let [layer] = active.as_slice() { layer["id"].clone() } else { Value::Null };
            row["definition"] = json!({"mode": "explicit_shape", "shape": shape(kind)});
        }
        "keepout" =>
        {
            row["layer_ids"] = json!([]);
            row["prohibit"] = Value::Object(PROHIBITIONS.into_iter().map(|(key, _)| (key.to_owned(), json!(false))).collect());
        }
        _ => (),
    }
    Ok(row)
}

fn missing(dimension: &str, unit: &str) -> Value
{
    json!({"value_si": null, "dimension": dimension, "display_unit": unit, "status": "missing", "source_refs": []})
}

fn angle() -> Value
{
    missing("angle", "deg")
}

fn length() -> Value
{
    missing("length", "mm")
}

fn point() -> Value
{
    json!([length(), length()])
}

fn shape(kind: &str) -> Value
{
    match kind
    {
        "polygon" => json!({"kind": kind, "outer": [point(), point(), point()], "holes": []}),
        "rectangle" => json!({"kind": kind, "center": point(), "size": point(), "rotation": angle()}),
        "capsule" => json!({"kind": kind, "center": point(), "finished_length": length(), "finished_width": length(), "rotation": angle()}),
        _ => json!({"kind": kind, "center": point(), "diameter": length()}),
    }
}

pub(super) fn missing_fields(value: &Value, path: &str) -> Vec<String>
{
    if value.is_null() || value.get("value_si").is_some_and(Value::is_null)
    {
        return vec![path.to_owned()];
    }
    match value
    {
        Value::Object(fields) => fields.iter().flat_map(|(key,item)| missing_fields(item, &format!("{path}.{key}"))).collect(),
        Value::Array(rows) => rows.iter().enumerate().flat_map(|(index,item)| missing_fields(item, &format!("{path}[{index}]"))).collect(),
        _ => Vec::new(),
    }
}

struct Fields<'a>
{
    document: &'a Value,
    context: &'a Value,
    output: Vec<Value>,
}

impl<'a> Fields<'a>
{
    fn read(document: &'a Value, row: &Value, section: Section, context: &'a Value) -> Result<Vec<Value>>
    {
        let mut form = Self {document, context, output: Vec::new()};
        form.push(json!(["name"]), "객체 이름", "text", json!({}));
        if let Some(shape) = row.get("shape")
        {
            form.shape(shape, &["shape"], section.name != "cutout")?;
        }
        if row.get("frame_id").is_some()
        {
            form.reference(&["frame_id"], "좌표계", "frames", false, false);
        }
        if row.get("surface_cut_ids").is_some()
        {
            form.reference(&["surface_cut_ids"], "실제로 함께 절삭할 표면층", "surfaces", false, true);
        }
        match section.name
        {
            "hole" =>
            {
                form.choice(&["plating","state"], "도금 상태", &[(Some("unknown"),"미정"),(Some("unplated"),"비도금"),(Some("plated"),"도금")]);
                form.numeric(json!(["plating","thickness"]), &row["plating"]["thickness"], "도금 두께")?;
                form.numeric(json!(["tool_diameter"]), &row["tool_diameter"], "실제 공구 지름 (완성 지름과 별도)")?;
                form.reference(&["plating","material_ref"], "도금 재료", "materials", true, false);
                form.reference(&["plating","net_id"], "도금 net", "nets", true, false);
                form.reference(&["plating","pad_ids"], "연결 패드", "pads", false, true);
            }
            "artwork_layer" =>
            {
                form.choice(&["role"], "종류", &[(Some("solder_mask"),"솔더 마스크"),(Some("solder_paste"),"솔더 페이스트")]);
                form.choice(&["side"], "면", &[(Some("top"),"상면"),(Some("bottom"),"하면")]);
                form.choice(&["use_state"], "사용 상태", &[(Some("unknown"),"미정"),(Some("used"),"사용"),(Some("not_used"),"사용 안 함")]);
                form.reference(&["physical_surface_id"], "별도 실제 표면층과 대응", "surfaces", true, false);
            }
            "aperture" =>
            {
                form.reference(&["artwork_layer_id"], "제조 이미지 층", "artwork_layers", true, false);
                let definition = &row["definition"];
                if definition["mode"] == "explicit_shape"
                {
                    form.shape(&definition["shape"], &["definition","shape"], true)?;
                }
                else
                {
                    form.reference(&["definition","pad_id"], "참조 패드", "pads", false, false);
                    form.numeric(json!(["definition","margin"]), &definition["margin"], "둘레 여유값")?;
                    form.numeric(json!(["definition","size_ratio"]), &definition["size_ratio"], "크기 부가 비율 (0은 원래 크기)")?;
                }
            }
            "keepout" =>
            {
                form.push(json!(["all_conductor_layers"]), "모든 도체층에 적용", "boolean", json!({}));
                form.reference(&["layer_ids"], "개별 도체층 (모든 도체층을 선택하면 보존)", "layers", false, true);
                for (key,label) in PROHIBITIONS
                {
                    form.push(json!(["prohibit",key]), &format!("{label} 금지"), "boolean", json!({}));
                }
            }
            "footprint" =>
            {
                for (key,label) in [("reference","참조 번호"),("value","표시값"),("library_id","원본 라이브러리 식별")]
                {
                    form.push(json!([key]), label, "text", json!({"nullable":true}));
                }
                for (axis,label) in ["배치 기준 X","배치 기준 Y"].into_iter().enumerate()
                {
                    form.numeric(json!(["placement","origin",axis]), &row["placement"]["origin"][axis], label)?;
                }
                form.numeric(json!(["placement","rotation"]), &row["placement"]["rotation"], "배치 회전")?;
                form.choice(&["placement","side"], "배치 면", &[(None,"미정"),(Some("top"),"상면"),(Some("bottom"),"하면")]);
                form.push(json!(["members"]), "소유 객체", "members", json!({"choices": context["member_choices"]}));
                form.push(json!(["pins"]), "핀, 패드 및 홀 대응", "pins", json!({"choices": form.choices("pads",false), "hole_choices": form.choices("holes",true)}));
                if !row["placement_envelope"].is_null()
                {
                    form.shape(&row["placement_envelope"], &["placement_envelope"], true)?;
                }
            }
            _ => (),
        }
        form.push(json!(["source_refs"]), "출처 원문", "source_refs", json!({}));
        Ok(form.output)
    }

    fn push(&mut self, path: Value, label: &str, kind: &str, mut extras: Value)
    {
        extras["path"] = path;
        extras["label"] = json!(label);
        extras["kind"] = json!(kind);
        self.output.push(extras);
    }

    fn choices(&self, source: &str, optional: bool) -> Vec<Value>
    {
        optional.then(|| json!({"value": null, "label": "미정 (연결 없음)"})).into_iter()
            .chain(rows(&self.context[source]).iter().map(|row|
                json!({"value": row["id"], "label": row.get("label").or_else(|| row.get("name")).and_then(Value::as_str).unwrap_or("원본 객체")})))
            .collect()
    }

    fn reference(&mut self, path: &[&str], label: &str, source: &str, optional: bool, list: bool)
    {
        let kind = if list { "reference_list" } else { "reference" };
        self.push(json!(path), label, kind, json!({"choices": self.choices(source,optional)}));
    }

    fn choice(&mut self, path: &[&str], label: &str, choices: &[(Option<&str>, &str)])
    {
        let options = choices.iter().map(|(value,label)| json!({"value":value, "label":label})).collect::<Vec<_>>();
        self.push(json!(path), label, "choice", json!({"choices":options}));
    }

    fn numeric(&mut self, path: Value, value: &Value, label: &str) -> Result<()>
    {
        let mut display = describe_quantity(self.document,value)?;
        display["parameters"] = json!(rows(&self.context["parameters"]).iter()
            .filter(|row| row["dimension"] == display["dimension"]).collect::<Vec<_>>());
        self.push(path,label,"scalar",display);
        Ok(())
    }

    fn shape(&mut self, value: &Value, path: &[&str], include_holes: bool) -> Result<()>
    {
        let at = |key: &str, axis: Option<usize>|
        {
            let mut order = path.iter().map(|key| json!(key)).collect::<Vec<_>>();
            order.push(json!(key));
            order.extend(axis.map(|axis| json!(axis)));
            json!(order)
        };
        if value["kind"] == "polygon"
        {
            let display = |ring: &Value| rows(ring).iter().map(|point|
                Ok(json!({"x": describe_quantity(self.document,&point[0])?, "y": describe_quantity(self.document,&point[1])?})))
                .collect::<Result<Vec<Value>>>();
            self.push(at("outer",None),"외곽 좌표","coordinates",json!({"display_rows":display(&value["outer"])?, "units":["mm","um","m"]}));
            if include_holes
            {
                let holes = rows(&value["holes"]).iter().map(display).collect::<Result<Vec<_>>>()?;
                self.push(at("holes",None),"내부 구멍 목록","coordinate_loops",
                    json!({"display_loops":holes, "units":["mm","um","m"], "max_loops":8, "max_total_points":64}));
            }
            return Ok(());
        }
        for (key,labels) in [("center",["중심 X","중심 Y"]),("size",["크기 X","크기 Y"])]
        {
            if let Some(point) = value.get(key)
            {
                for (axis,label) in labels.into_iter().enumerate()
                {
                    self.numeric(at(key,Some(axis)),&point[axis],label)?;
                }
            }
        }
        for (key,label) in [("diameter","완성 지름"),("finished_length","슬롯 완성 전체 길이"),("finished_width","슬롯 완성 폭"),("rotation","회전각")]
        {
            if let Some(quantity) = value.get(key)
            {
                self.numeric(at(key,None),quantity,label)?;
            }
        }
        Ok(())
    }
}

/// @brief 수량 출처와 매개변수 결합을 그대로 표시한다.
pub(super) fn describe_quantity(document: &Value, value: &Value) -> Result<Value>
{
    let quantity = value["parameter_id"].as_str().map_or(value, |id| &document["parameters"][id]["quantity"]);
    let (text,unit,note) = super::super::editor_read::display_quantity(quantity,None)?;
    let dimension = &quantity["dimension"];
    let units = super::super::network_import::quantity::UNITS.iter()
        .filter_map(|(unit,kind,_)| (dimension == *kind).then_some(unit)).collect::<Vec<_>>();
    Ok(json!({"original":value, "quantity":quantity, "dimension":dimension, "text":text, "display_note":note, "unit":unit, "units":units}))
}
