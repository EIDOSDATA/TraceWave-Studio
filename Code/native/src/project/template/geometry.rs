//! @brief 카드의 고정 역할과 표현식을 같은 UUID의 해석형 도체에 연결한다.

use super::{ARC, Draft, G031, IFA, Issue, MONOPOLE, PRINTED_IFA, fields, identity, input, key, rows};
use crate::project::canvas_scene;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use uuid::Uuid;

const DERIVED_LABELS: &[(&str,&str)] = &[
    ("arc_start_x","원호 시작 X"), ("arc_start_y","원호 시작 Y"), ("ground_right","접지 오른쪽 X"),
    ("ground_top","접지 위쪽 Y"), ("radiator_end_x","방사 가지 끝 X"), ("pad_rotation","패드 회전각"),
    ("placed_center_x","배치 원호 중심 X"), ("placed_center_y","배치 원호 중심 Y"),
    ("placed_feed_start_x","배치 stub 시작 X"), ("placed_feed_start_y","배치 stub 시작 Y"),
    ("placed_feed_end_x","배치 stub 끝 X"), ("placed_feed_end_y","배치 stub 끝 Y"),
    ("mono_left","모노폴 왼쪽 X"), ("mono_right","모노폴 오른쪽 X"), ("mono_tip","모노폴 끝 Y"),
    ("arm_right","수평 가지 오른쪽 X"), ("arm_bottom","수평 가지 아래 Y"), ("arm_top","수평 가지 위 Y"),
    ("short_right","단락 가지 오른쪽 X"), ("feed_left","급전 가지 왼쪽 X"), ("feed_right","급전 가지 오른쪽 X"),
];

pub(super) fn object_id(instance: Uuid, role: &str) -> String
{
    Uuid::new_v5(&instance,role.as_bytes()).to_string()
}

pub(super) fn existing_ids(document: &Value) -> BTreeSet<&str>
{
    let mut ids = BTreeSet::new();
    ids.extend([document["project_id"].as_str(), document["revision_id"].as_str(),document["board"]["id"].as_str()].into_iter().flatten());
    ids.extend(rows(&document["parent_revision_ids"]).iter().filter_map(Value::as_str));
    if let Some(parameters) = document["parameters"].as_object()
    {
        ids.extend(parameters.keys().map(String::as_str));
    }
    if let Some(frames) = document["frames"].as_object()
    {
        ids.extend(frames.values().filter_map(|row| row["id"].as_str()));
    }
    for kind in ["materials","stackup","nets","geometry","ports","targets"]
    {
        ids.extend(rows(&document[kind]).iter().filter_map(|row| row["id"].as_str()));
    }
    ids.extend(rows(&document["targets"]).iter().filter_map(|row| row["revision_id"].as_str()));
    ids
}

pub(super) fn validate_binding(document: &Value, binding: &Value, card: &Value) -> Draft<()>
{
    fields(binding,&["board_id","frame_id","layer_id","material_id"],"binding")?;
    let board = &document["board"];
    if board.is_null() || board["id"] != binding["board_id"] || board["frame_id"] != binding["frame_id"]
    {
        return Err(Issue::at("E_CONFLICT","선택한 기존 보드와 좌표계가 다릅니다.","binding.board_id"));
    }
    if !rows(&card["board_kinds"]).contains(&board["outline"]["kind"])
    {
        return Err(Issue::at("E_UNSUPPORTED","이 템플릿이 지원하지 않는 보드 외곽입니다.","binding.board_id"));
    }
    identity(&binding["layer_id"],"binding.layer_id")?;
    if !rows(&document["stackup"]).iter().any(|layer| layer["role"] == "conductor" && layer["id"] == binding["layer_id"])
    {
        return Err(Issue::at("E_CONFLICT","기존 도체 층을 선택하십시오.","binding.layer_id"));
    }
    if !binding["material_id"].is_null()
    {
        identity(&binding["material_id"],"binding.material_id")?;
        if !rows(&document["materials"]).iter().any(|row| row["id"] == binding["material_id"])
        {
            return Err(Issue::at("E_CONFLICT","지정한 재료가 프로젝트에 없습니다.","binding.material_id"));
        }
    }
    Ok(())
}

/// @brief 기존 이름의 최대 번호에서 후보 내부 예약 이름을 포함해 다음 번호를 선택한다.
pub(super) fn allocate_name<'a>(prefix: &str, names: impl Iterator<Item = &'a str>) -> Draft<String>
{
    let max = names.filter_map(|name| {
        let number = name.strip_prefix(prefix)?.strip_prefix(' ')?;
        if number.is_empty() || !number.bytes().all(|digit| digit.is_ascii_digit())
        {
            return None;
        }
        Some(number.trim_start_matches('0'))
    }).max_by(|a,b| a.len().cmp(&b.len()).then_with(|| a.cmp(b))).unwrap_or_default();
    let mut digits = max.as_bytes().to_vec();
    let mut carry = true;
    for digit in digits.iter_mut().rev()
    {
        if *digit < b'9'
        {
            *digit += 1;
            carry = false;
            break;
        }
        *digit = b'0';
    }
    if carry
    {
        digits.insert(0,b'1');
    }
    if digits.len() == 1
    {
        digits.insert(0,b'0');
    }
    let number = String::from_utf8(digits).expect("이름 번호는 십진 숫자입니다.");
    let name = format!("{prefix} {number}");
    if name.chars().count() > 256
    {
        return Err(Issue::at("E_SCHEMA","이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.","name"));
    }
    Ok(name)
}

fn resolved(document: &Value, raw: &Value, dimension: &str) -> Option<f64>
{
    crate::project::design_validation::scalar(document,raw,dimension).ok().flatten()
}

enum Outline
{
    Rectangle { width: f64, height: f64 },
    Circle { center: [f64; 2], radius: f64 },
}

impl Outline
{
    fn read(document: &Value) -> Draft<Self>
    {
        let outline = &document["board"]["outline"];
        let known = |raw| resolved(document,raw,"length");
        if outline["kind"] == "rectangle"
        {
            let (width,height) = known(&outline["width"]).zip(known(&outline["height"]))
                .ok_or_else(|| Issue::at("E_GEOMETRY","보드 외곽 치수가 미정입니다.","board.outline"))?;
            return Ok(Self::Rectangle {width,height});
        }
        let center = known(&outline["center"][0]).zip(known(&outline["center"][1]))
            .ok_or_else(|| Issue::at("E_GEOMETRY","원형 보드 중심이 미정입니다.","board.outline.center"))?;
        let radius = known(&outline["radius"])
            .ok_or_else(|| Issue::at("E_GEOMETRY","원형 보드 외곽 치수가 미정입니다.","board.outline"))?;
        Ok(Self::Circle {center:[center.0,center.1],radius})
    }

    fn inside(&self, [x,y]: [f64; 2], margin: f64, field: &str) -> Draft<()>
    {
        let valid = match self
        {
            Self::Rectangle {width,height} => margin <= x && x <= width-margin && margin <= y && y <= height-margin,
            Self::Circle {center,radius} => (x-center[0]).hypot(y-center[1])+margin <= radius+1e-12,
        };
        if !valid
        {
            return Err(Issue::at("E_GEOMETRY","생성 패턴과 선폭이 실제 보드 외곽을 벗어납니다.",field));
        }
        Ok(())
    }

    fn arc(&self, center: [f64; 2], radius: f64, start: f64, sweep: f64, width: f64) -> Draft<()>
    {
        let on_arc = |angle: f64| {
            let delta = if sweep > 0.0 {angle-start} else {start-angle};
            delta.rem_euclid(TAU) <= sweep.abs()+1e-12
        };
        let cardinal = [0.0,FRAC_PI_2,PI,3.0*PI/2.0];
        let farthest = match self
        {
            Self::Circle {center:origin,..} => Some((center[1]-origin[1]).atan2(center[0]-origin[0])),
            _ => None,
        };
        for angle in [start,start+sweep].into_iter().chain(cardinal.into_iter().chain(farthest).filter(|&angle| on_arc(angle)))
        {
            self.inside(polar(center,radius,angle),width/2.0,"explicit_inputs.radius")?;
        }
        Ok(())
    }
}

fn polar(center: [f64; 2], radius: f64, angle: f64) -> [f64; 2]
{
    [center[0]+radius*angle.cos(),center[1]+radius*angle.sin()]
}

struct Builder<'a>
{
    instance: Uuid,
    binding: &'a Value,
    outline: Outline,
    prefix: String,
    parameters: Map<String,Value>,
    parameter_names: BTreeSet<String>,
    shapes: Vec<Value>,
    shape_names: BTreeSet<String>,
    values: BTreeMap<String,f64>,
    net: Value,
}

impl<'a> Builder<'a>
{
    fn new(document: &Value, instance: Uuid, binding: &'a Value, card: &Value, inputs: &Value) -> Draft<Self>
    {
        let template = card["template_id"].as_str().unwrap_or_default();
        let prefix = match template
        {
            ARC => "원호",
            IFA => "IFA",
            _ => card["evidence"]["geometry_id"].as_str().unwrap_or("G031"),
        }.to_owned();
        let net_name = allocate_name("템플릿 네트",rows(&document["nets"]).iter().filter_map(|row| row["name"].as_str()))?;
        let mut builder = Self {
            instance,binding,prefix,outline:Outline::read(document)?,parameters:Map::new(),
            parameter_names:document["parameters"].as_object().into_iter().flat_map(|values| values.values())
                .filter_map(|row| row["name"].as_str().map(str::to_owned)).collect(),
            shapes:Vec::new(),shape_names:canvas_scene::labels(rows(&document["geometry"]))?.into_values().collect(),
            values:BTreeMap::new(),net:json!({"id":object_id(instance,"net"),"name":net_name}),
        };
        for input in rows(&card["input_fields"])
        {
            let key = input["key"].as_str().expect("카드 입력 키가 필요합니다.");
            let label = input["label"].as_str().expect("카드 입력 이름이 필요합니다.");
            let dimension = input["dimension"].as_str().expect("카드 입력 차원이 필요합니다.");
            let value = input::literal(&inputs[key],dimension,&format!("explicit_inputs.{key}"))?;
            builder.insert(key,label,value,inputs[key].clone(),None)?;
        }
        Ok(builder)
    }

    fn parameter_id(&self, role: &str) -> String
    {
        object_id(self.instance,&format!("parameter:{role}"))
    }

    fn parameter(&self, key: &str) -> Value
    {
        json!({"parameter_id":self.parameter_id(key)})
    }

    fn point(&self, x: &str, y: &str) -> Value
    {
        json!([self.parameter(x),self.parameter(y)])
    }

    fn insert(&mut self, key: &str, label: &str, value: f64, quantity: Value, expression: Option<Value>) -> Draft<()>
    {
        let name = allocate_name(&format!("{} {label}",self.prefix),self.parameter_names.iter().map(String::as_str))?;
        self.parameter_names.insert(name.clone());
        let identity = self.parameter_id(key);
        let mut record = json!({"id":identity,"name":name,"quantity":quantity});
        if let Some(expression) = expression
        {
            record["expression"] = expression;
        }
        self.parameters.insert(identity,record);
        self.values.insert(key.into(),value);
        Ok(())
    }

    fn derive(&mut self, key: &str, expression: &str, bindings: &[(&str,&str)], value: f64) -> Draft<()>
    {
        if !value.is_finite()
        {
            return Err(Issue::at("E_NUMERIC","표현식 결과가 float64 범위를 벗어났습니다.","input"));
        }
        let mut estimated = false;
        let mut sources = Vec::new();
        let mut targets = BTreeMap::new();
        for &(name,role) in bindings
        {
            let parameter = self.parameter_id(role);
            let original = &self.parameters[&parameter]["quantity"];
            estimated |= original["status"] == "estimated";
            for source in rows(&original["source_refs"])
            {
                if !sources.contains(source)
                {
                    sources.push(source.clone());
                }
            }
            targets.insert(name,parameter);
        }
        let dependencies: BTreeSet<_> = targets.values().collect();
        let record = json!({"text":expression,"bindings":targets,"dependencies":dependencies,"engine_version":"rfad.expression/0.1"});
        let (dimension,unit) = if key == "pad_rotation" {("angle","deg")} else {("length","mm")};
        let quantity = input::quantity(value+0.0,dimension,unit,if estimated {"estimated"} else {"user_entered"},json!(sources));
        let label = DERIVED_LABELS.iter().find_map(|&(role,label)| (role == key).then_some(label))
            .expect("파생 매개변수 이름이 필요합니다.");
        self.insert(key,label,value,quantity,Some(record))
    }

    fn shape(&mut self, role: &str, kind: &str, fields: Value) -> Draft<()>
    {
        let mut shape = json!({"id":object_id(self.instance,role),"kind":kind,"role":role,
            "frame_id":self.binding["frame_id"],"layer_id":self.binding["layer_id"],"net_id":self.net["id"],
            "material_ref":self.binding["material_id"],"source_ref":format!("template:{}",self.instance),
            "include_in_em":true,"include_in_export":true});
        let name = allocate_name(canvas_scene::shape_name_prefix(&shape),self.shape_names.iter().map(String::as_str))?;
        self.shape_names.insert(name.clone());
        shape["name"] = json!(name);
        shape.as_object_mut().expect("생성 도체는 object입니다.")
            .extend(fields.as_object().expect("도체 세부 형식은 object입니다.").clone());
        self.shapes.push(shape);
        Ok(())
    }

    fn line(&mut self, role: &str, start: (&str,&str), end: (&str,&str), width: &str) -> Draft<()>
    {
        self.shape(role,"line_path",json!({"start":self.point(start.0,start.1),"end":self.point(end.0,end.1),
            "width":self.parameter(width)}))
    }

    fn rectangle(&mut self, role: &str, left: &str, bottom: &str, right: &str, top: &str) -> Draft<()>
    {
        self.shape(role,"planar_region",json!({"outer":[self.point(left,bottom),self.point(right,bottom),
            self.point(right,top),self.point(left,top)],"holes":[]}))
    }

    fn arc(&mut self, x: &str, y: &str) -> Draft<()>
    {
        self.shape("radiator","arc_path",json!({"center":self.point(x,y),"radius":self.parameter("radius"),
            "start_angle":self.parameter("start_angle"),"sweep_angle":self.parameter("sweep_angle"),"width":self.parameter("width")}))
    }

    fn positive(&self, keys: &[&str]) -> Draft<()>
    {
        for key in keys
        {
            if self.values[*key] <= 0.0
            {
                return Err(Issue::at("E_GEOMETRY","길이와 폭은 양수여야 합니다.",&format!("explicit_inputs.{key}")));
            }
        }
        Ok(())
    }
}

fn arc(builder: &mut Builder<'_>) -> Draft<()>
{
    builder.positive(&["radius","width","feed_width"])?;
    let v = &builder.values;
    let [radius,width,start,sweep,feed_width] = ["radius","width","start_angle","sweep_angle","feed_width"].map(|key| v[key]);
    if radius <= width/2.0 || sweep.abs() <= 0.0 || sweep.abs() >= TAU
    {
        return Err(Issue::at("E_GEOMETRY","원호는 양의 inner radius와 0/360도 사이 signed sweep가 필요합니다.","explicit_inputs.sweep_angle"));
    }
    let center = [v["center_x"],v["center_y"]];
    let feed = [v["feed_start_x"],v["feed_start_y"]];
    builder.outline.arc(center,radius,start,sweep,width)?;
    let [x,y] = polar(center,radius,start);
    if (feed[0]-x).hypot(feed[1]-y) <= 1e-12
    {
        return Err(Issue::at("E_GEOMETRY","급전 선의 시작과 원호 연결점이 같습니다.","explicit_inputs.feed_start_x"));
    }
    for point in [feed,[x,y]]
    {
        builder.outline.inside(point,feed_width/2.0,"explicit_inputs.feed_start_x")?;
    }
    builder.derive("arc_start_x","c + r * cos(a)",&[("c","center_x"),("r","radius"),("a","start_angle")],x)?;
    builder.derive("arc_start_y","c + r * sin(a)",&[("c","center_y"),("r","radius"),("a","start_angle")],y)?;
    builder.arc("center_x","center_y")?;
    builder.line("feed",("feed_start_x","feed_start_y"),("arc_start_x","arc_start_y"),"feed_width")
}

fn ifa(builder: &mut Builder<'_>) -> Draft<()>
{
    builder.positive(&["ground_width","ground_height","radiator_length","trace_width","pad_width","pad_height"])?;
    let v = &builder.values;
    let [left,bottom,width,height] = ["ground_left","ground_bottom","ground_width","ground_height"].map(|key| v[key]);
    let [x,y,length,trace] = ["radiator_start_x","radiator_y","radiator_length","trace_width"].map(|key| v[key]);
    let [short_x,short_y,feed_x,feed_y,pad_w,pad_h] = ["short_x","short_start_y","feed_x","feed_start_y","pad_width","pad_height"].map(|key| v[key]);
    let (right,top,end,half) = (left+width,bottom+height,x+length,trace/2.0);
    if !(left+half..=right-half).contains(&short_x) || !(bottom..=top).contains(&short_y)
    {
        return Err(Issue::at("E_CONNECTIVITY","단락 가지의 시작이 유한 접지에 연결되지 않습니다.","explicit_inputs.short_start_y"));
    }
    if [short_x,feed_x].iter().any(|point| !(x..=end).contains(point))
    {
        return Err(Issue::at("E_CONNECTIVITY","단락과 급전 가지가 방사 가지에 연결되지 않습니다.","explicit_inputs.radiator_start_x"));
    }
    if y-half <= top || feed_y-(pad_h/2.0).max(half) <= top || feed_y >= y || short_y >= y
    {
        return Err(Issue::at("E_CONNECTIVITY","방사체/급전 패드와 접지 사이에 양의 gap이 필요합니다.","explicit_inputs.feed_start_y"));
    }
    if (feed_x-short_x).abs() <= trace.max((pad_w+trace)/2.0)
    {
        return Err(Issue::at("E_CONNECTIVITY","급전 패드가 단락 가지에 직접 닿습니다.","explicit_inputs.feed_x"));
    }
    for point in [[left,bottom],[right,bottom],[right,top],[left,top]]
    {
        builder.outline.inside(point,0.0,"explicit_inputs.ground_width")?;
    }
    for point in [[x,y],[end,y],[short_x,short_y],[short_x,y],[feed_x,feed_y],[feed_x,y]]
    {
        builder.outline.inside(point,half,"explicit_inputs.radiator_length")?;
    }
    for dx in [-1.0,1.0]
    {
        for dy in [-1.0,1.0]
        {
            builder.outline.inside([feed_x+dx*pad_w/2.0,feed_y+dy*pad_h/2.0],0.0,"explicit_inputs.pad_width")?;
        }
    }
    builder.derive("ground_right","a + b",&[("a","ground_left"),("b","ground_width")],right)?;
    builder.derive("ground_top","a + b",&[("a","ground_bottom"),("b","ground_height")],top)?;
    builder.derive("radiator_end_x","a + b",&[("a","radiator_start_x"),("b","radiator_length")],end)?;
    builder.derive("pad_rotation","0 deg",&[],0.0)?;
    builder.rectangle("ground","ground_left","ground_bottom","ground_right","ground_top")?;
    builder.line("radiator",("radiator_start_x","radiator_y"),("radiator_end_x","radiator_y"),"trace_width")?;
    builder.line("short",("short_x","short_start_y"),("short_x","radiator_y"),"trace_width")?;
    builder.line("feed",("feed_x","feed_start_y"),("feed_x","radiator_y"),"trace_width")?;
    builder.shape("pad","pad",json!({"role":"feed","pad_shape":"rectangle","center":builder.point("feed_x","feed_start_y"),
        "size":[builder.parameter("pad_width"),builder.parameter("pad_height")],"rotation":builder.parameter("pad_rotation")}))
}

fn g031(builder: &mut Builder<'_>) -> Draft<()>
{
    builder.positive(&["radius","width","feed_width"])?;
    let v = &builder.values;
    let [radius,width,start,sweep,feed_width] = ["radius","width","start_angle","sweep_angle","feed_width"].map(|key| v[key]);
    if radius <= width/2.0 || sweep <= 0.0 || sweep >= TAU
    {
        return Err(Issue::at("E_GEOMETRY","G031은 양의 inner radius와 0/360도 사이 CCW 전개각이 필요합니다.","explicit_inputs.sweep_angle"));
    }
    let placed = |x: &str,y: &str| [v[x]+v["offset_x"],v[y]+v["offset_y"]];
    let center = placed("center_x","center_y");
    builder.outline.arc(center,radius,start,sweep,width)?;
    let [a,b] = [placed("feed_start_x","feed_start_y"),placed("feed_end_x","feed_end_y")];
    let [dx,dy] = [b[0]-a[0],b[1]-a[1]];
    let length = dx.powi(2)+dy.powi(2);
    if length <= 1e-24
    {
        return Err(Issue::at("E_GEOMETRY","G031 stub의 시작과 끝이 같습니다.","explicit_inputs.feed_end_x"));
    }
    for point in [a,b]
    {
        builder.outline.inside(point,feed_width/2.0,"explicit_inputs.feed_start_x")?;
    }
    let [x,y] = polar(center,radius,start+sweep);
    let fraction = (((x-a[0])*dx+(y-a[1])*dy)/length).clamp(0.0,1.0);
    if (x-(a[0]+fraction*dx)).hypot(y-(a[1]+fraction*dy)) > (width+feed_width)/2.0
    {
        return Err(Issue::at("E_CONNECTIVITY","stub 폭과 원호 끝의 도체가 겹치지 않습니다. 원문 연결을 임의 보정하지 않습니다.","explicit_inputs.feed_start_x"));
    }
    for (prefix,[x,y]) in [("center",center),("feed_start",a),("feed_end",b)]
    {
        for (axis,value) in [("x",x),("y",y)]
        {
            let key = format!("{prefix}_{axis}");
            let offset = format!("offset_{axis}");
            builder.derive(&format!("placed_{key}"),"a + b",&[("a",&key),("b",&offset)],value)?;
        }
    }
    builder.arc("placed_center_x","placed_center_y")?;
    builder.line("feed",("placed_feed_start_x","placed_feed_start_y"),("placed_feed_end_x","placed_feed_end_y"),"feed_width")
}

fn printed(builder: &mut Builder<'_>, monopole: bool) -> Draft<()>
{
    let v = &builder.values;
    let [x,y] = ["offset_x","offset_y"].map(|field| v[field]);
    let (left,right,top) = if monopole
    {
        builder.positive(&["length","width"])?;
        let half = v["width"]/2.0;
        let (left,right,top) = (x-half,x+half,y+v["length"]);
        builder.derive("mono_left","x - w / 2",&[("x","offset_x"),("w","width")],left)?;
        builder.derive("mono_right","x + w / 2",&[("x","offset_x"),("w","width")],right)?;
        builder.derive("mono_tip","y + l",&[("y","offset_y"),("l","length")],top)?;
        builder.rectangle("radiator","mono_left","offset_y","mono_right","mono_tip")?;
        (left,right,top)
    }
    else
    {
        builder.positive(&["arm_length","arm_width","short_width","feed_width","inner_gap","arm_clearance"])?;
        let [length,width,short,feed,gap,clearance] = ["arm_length","arm_width","short_width","feed_width","inner_gap","arm_clearance"].map(|key| v[key]);
        if short+gap+feed >= length
        {
            return Err(Issue::at("E_CONNECTIVITY","급전/단락 가지가 수평 가지의 열린 끝을 넘어갑니다.","explicit_inputs.inner_gap"));
        }
        let (right,top) = (x+length,y+clearance+width);
        builder.derive("arm_right","x + l",&[("x","offset_x"),("l","arm_length")],right)?;
        builder.derive("arm_bottom","y + h",&[("y","offset_y"),("h","arm_clearance")],y+clearance)?;
        builder.derive("arm_top","y + h + w",&[("y","offset_y"),("h","arm_clearance"),("w","arm_width")],top)?;
        builder.derive("short_right","x + w",&[("x","offset_x"),("w","short_width")],x+short)?;
        builder.derive("feed_left","x + t + g",&[("x","offset_x"),("t","short_width"),("g","inner_gap")],x+short+gap)?;
        builder.derive("feed_right","x + t + g + w",&[("x","offset_x"),("t","short_width"),("g","inner_gap"),("w","feed_width")],x+short+gap+feed)?;
        builder.rectangle("radiator","offset_x","arm_bottom","arm_right","arm_top")?;
        builder.rectangle("short","offset_x","offset_y","short_right","arm_top")?;
        builder.rectangle("feed","feed_left","offset_y","feed_right","arm_top")?;
        (x,right,top)
    };
    for point in [[left,y],[right,y],[right,top],[left,top]]
    {
        builder.outline.inside(point,0.0,"explicit_inputs.offset_x")?;
    }
    Ok(())
}

/// @brief 검증한 명시 도체, 매개변수 관계와 새 넷을 프로젝트를 쓰지 않고 반환한다.
pub(super) fn generate(document: &Value, instance: Uuid, binding: &Value, card: &Value, inputs: &Value) -> Draft<Value>
{
    validate_binding(document,binding,card)?;
    let mut builder = Builder::new(document,instance,binding,card,inputs)?;
    match card["template_id"].as_str().unwrap_or_default()
    {
        ARC => arc(&mut builder)?,
        IFA => ifa(&mut builder)?,
        G031 => g031(&mut builder)?,
        MONOPOLE => printed(&mut builder,true)?,
        kind if PRINTED_IFA.contains(&kind) => printed(&mut builder,false)?,
        _ => return Err(Issue::at("E_UNSUPPORTED","기하 생성기를 찾을 수 없습니다.","template.template_id")),
    }
    builder.shapes.sort_by(|a,b| key(a).cmp(key(b)));
    let id = instance.to_string();
    let mut used = existing_ids(document);
    for id in builder.parameters.keys().map(String::as_str).chain([key(&builder.net),id.as_str()])
        .chain(builder.shapes.iter().map(key))
    {
        if !used.insert(id)
        {
            return Err(Issue::at("E_CONFLICT","생성할 객체 UUID가 기존 객체와 충돌합니다.","instance_id"));
        }
    }
    Ok(json!({"parameters":builder.parameters,"nets":[builder.net],"geometry":builder.shapes,"ports":[]}))
}
