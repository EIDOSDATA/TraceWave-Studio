//! @brief 현재 뷰의 형상과 저장한 기준점에서 참조 치수를 계산한다.

use super::{Category, DatumKind, Settings, Style};
use crate::project::drawing::{Point, edges, mechanical::Mechanical, via::Via};
use crate::Result;
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

const EPSILON: f64 = 1e-7;

pub(in crate::project::drawing) struct Hole
{
    pub id: Value,
    pub center: Point,
    pub kind: String,
    pub finished: Option<f64>,
    pub length: Option<f64>,
    pub tool: Option<f64>,
    pub plating: String,
    pub mark: String,
}

pub(in crate::project::drawing) struct Evaluation
{
    pub dimensions: Vec<Value>,
    pub holes: Vec<Hole>,
    pub report: Value,
    pub datum: Option<Point>,
}

struct Rows
{
    values: Vec<Value>,
    identities: BTreeMap<(String,String),usize>,
    report: Value,
    with_placement: bool,
}

impl Rows
{
    fn issue(&mut self, status: &str, source: &Value, title: &str, reason: &str)
    {
        self.report[status].as_array_mut().expect("참조 치수 진단 목록")
            .push(json!({"source_id":source,"title":title,"reason":reason}));
    }

    fn emit(&mut self, physical: &Value, row: Value, origin: Value)
    {
        let key = (physical.as_str().unwrap_or_default().to_owned(),row["dimension_key"].as_str().unwrap_or_default().to_owned());
        if let Some(&index) = self.identities.get(&key)
        {
            self.values[index]["origins"].as_array_mut().expect("치수의 원본 목록").push(origin);
            self.issue("duplicates",&row["source_id"],row["title"].as_str().unwrap_or_default(),"이미 기입한 같은 참조 치수에 합쳤습니다.");
        }
        else
        {
            self.identities.insert(key,self.values.len());
            let mut row = row;
            row["origins"] = json!([origin]);
            if self.with_placement
            {
                row["placement_source_id"] = physical.clone();
            }
            self.values.push(row);
        }
    }

    fn automatic(&mut self, source: &Value, key: &str, title: &str, value: Value, anchors: &[Point], kind: &str)
    {
        self.emit(source,json!({"source_id":source,"dimension_key":key,"title":title,"kind":kind,
            "value":value,"unit":"mm","anchors_mm":anchors}),json!({"source_id":source,"kind":"automatic","mode":null}));
    }
}

/// @brief 이 뷰의 치수, 실제 기준 홀과 누락·병합을 같은 원본으로 검토한다.
pub(in crate::project::drawing) fn evaluate(document: &Value, board: &Value, shapes: &[Value], bounds: [f64;4],
    paths: &[Value], model: &[Value], mechanical: &Mechanical<'_>, vias: &[Via<'_>], settings: &Settings) -> Result<Evaluation>
{
    let visible = paths.iter().filter_map(|row| row["source_id"].as_str()).collect::<BTreeSet<_>>();
    let outline = settings.view["kind"] == "outline";
    let holes = holes(mechanical,vias,&visible,outline)?;
    let selected = settings.datum.id.map(|id| id.to_string());
    let current = selected.as_deref().and_then(|id| holes.iter().find(|hole| hole.id == id));
    let datum = match settings.datum.kind
    {
        DatumKind::BoardOrigin => Some([0.0,0.0]),
        DatumKind::BoardMin => Some([bounds[0],bounds[1]]),
        DatumKind::Hole => current.map(|hole| hole.center),
    };
    let mut output = Rows {values:Vec::new(),identities:BTreeMap::new(),with_placement:settings.placement.is_some(),report:json!({
        "style":settings.style.id(),"datum_mm":datum,"missing":[],"duplicates":[],"not_applicable":[],
        "dimension_count":0,"hole_count":if settings.hole_table {holes.len()} else {0}
    })};
    if datum.is_none()
    {
        output.issue("missing",&json!(settings.datum.id),"기준점","선택한 홀 중심을 이 뷰에서 확인할 수 없습니다.");
    }
    if settings.categories.contains(&Category::Board)
    {
        board_dimensions(board,bounds,&mut output)?;
    }
    if settings.categories.contains(&Category::Holes)
    {
        hole_dimensions(&holes,current,datum,settings.style,&mut output);
    }
    if settings.categories.contains(&Category::Arcs)
    {
        arc_dimensions(shapes,&visible,&mut output)?;
    }
    let ports = crate::project::drawing::rows(&document["ports"])?;
    if settings.categories.contains(&Category::Feeds)
    {
        feed_dimensions(document,ports,&visible,outline,&mut output);
    }
    let known = model.iter().filter_map(|item| Some(((item["source_id"].as_str()?,item["dimension_key"].as_str()?),item)))
        .collect::<BTreeMap<_,_>>();
    for reference in &settings.model_dimensions
    {
        let id = reference.source_id.to_string();
        let key = reference.key.as_str();
        if let Some(item) = known.get(&(id.as_str(),key))
        {
            let title = model_title(item,key);
            if item["value"].is_null()
            {
                model_missing(&mut output,&json!(id),title);
                continue;
            }
            let points = &item["anchors_mm"];
            let kind = if points.as_array().is_some_and(|points| points.len() == 2)
            {
                match key {"line.length" => "linear","arc.radius" => "radial",_ => "value"}
            }
            else
            {
                "value"
            };
            let source = &item["source_id"];
            output.emit(source,json!({"source_id":source,"dimension_key":key,"title":title,"kind":kind,
                "value":item["value"],"unit":item["unit"],"anchors_mm":points}),json!({"source_id":source,"kind":"model","mode":null}));
        }
        else if key == "smart.distance" && smart_dimension(document,ports,&holes,&visible,&id,&mut output)
        {
            continue;
        }
        else
        {
            let name = shapes.iter().find(|shape| shape["id"] == id).and_then(|shape| shape["label"].as_str()).unwrap_or(key);
            model_missing(&mut output,&json!(id),name);
        }
    }
    output.report["dimension_count"] = json!(output.values.len());
    Ok(Evaluation {dimensions:output.values,holes,report:output.report,datum})
}

fn holes(mechanical: &Mechanical<'_>, vias: &[Via<'_>], visible: &BTreeSet<&str>, outline: bool) -> Result<Vec<Hole>>
{
    let mut output = Vec::new();
    for (raw,source) in mechanical.hole_sources()
    {
        let shape = &source["shape"];
        output.push(Hole {id:raw["id"].clone(),center:edges::point(&shape["center_mm"])?,
            kind:shape["kind"].as_str().unwrap_or_default().to_owned(),
            finished:shape["diameter_mm"].as_f64().or_else(|| shape["finished_width_mm"].as_f64()),
            length:shape["finished_length_mm"].as_f64(),tool:source["tool_diameter_mm"].as_f64(),
            plating:source["plating"].as_str().unwrap_or_default().to_owned(),mark:String::new()});
    }
    for via in vias.iter().filter(|via| outline || visible.contains(via.source["id"].as_str().unwrap_or_default()))
    {
        output.push(Hole {id:via.source["id"].clone(),center:edges::point(&via.shape["center"])?,
            kind:"via".to_owned(),finished:via.shape["finished_hole_diameter"].as_f64(),
            length:None,tool:via.shape["tool_hole_diameter"].as_f64(),plating:"plated".to_owned(),mark:String::new()});
    }
    output.sort_by(|a,b| a.center[0].total_cmp(&b.center[0]).then(a.center[1].total_cmp(&b.center[1]))
        .then(a.id.as_str().cmp(&b.id.as_str())));
    for (index,hole) in output.iter_mut().enumerate()
    {
        hole.mark = format!("H{}",index+1);
    }
    Ok(output)
}

fn board_dimensions(board: &Value, [left,bottom,right,top]: [f64;4], output: &mut Rows) -> Result<()>
{
    let vertices = match board["kind"].as_str()
    {
        Some("polygon") => edges::points(&board["outer"])?,
        Some("circle") =>
        {
            let [x,y] = edges::point(&board["center"])?;
            vec![[left,y],[right,y],[x,bottom],[x,top]]
        }
        _ => vec![[left,bottom],[right,bottom],[right,top],[left,top]],
    };
    for (axis,key,title,kind) in [(0,"board.x","외곽 X","board_x"),(1,"board.y","외곽 Y","board_y")]
    {
        let mut extrema = [vertices[0];2];
        for &point in &vertices
        {
            if point[axis] < extrema[0][axis]
            {
                extrema[0] = point;
            }
            if point[axis] > extrema[1][axis]
            {
                extrema[1] = point;
            }
        }
        output.automatic(&board["id"],key,title,json!(extrema[1][axis]-extrema[0][axis]),&extrema,kind);
    }
    Ok(())
}

fn hole_dimensions(holes: &[Hole], selected: Option<&Hole>, datum: Option<Point>, style: Style, output: &mut Rows)
{
    if holes.is_empty()
    {
        output.issue("not_applicable",&Value::Null,"홀 중심","이 뷰에 표시할 홀이 없습니다.");
    }
    let Some(datum) = datum else
    {
        return;
    };
    let mut previous = datum;
    let mut previous_name = "기준점";
    for hole in selected.into_iter().chain(holes.iter().filter(|hole| selected.is_none_or(|chosen| chosen.id != hole.id)))
    {
        let chain = style == Style::Chain;
        let origin = if chain {previous} else {datum};
        let title = if chain {format!("{} / {previous_name} 기준",hole.mark)} else {hole.mark.clone()};
        let delta = [hole.center[0]-origin[0],hole.center[1]-origin[1]];
        output.automatic(&hole.id,"hole.center",&title,json!(delta),&[origin,hole.center],"hole");
        previous = hole.center;
        previous_name = &hole.mark;
    }
}

fn arc_dimensions(shapes: &[Value], visible: &BTreeSet<&str>, output: &mut Rows) -> Result<()>
{
    let mut arcs = shapes.iter().filter(|row| row["kind"] == "arc_path" && visible.contains(row["id"].as_str().unwrap_or_default())).peekable();
    if arcs.peek().is_none()
    {
        output.issue("not_applicable",&Value::Null,"원호 반경","이 뷰에 표시할 원호 도체가 없습니다.");
    }
    for row in arcs
    {
        let center = edges::point(&row["center"])?;
        let radius = edges::positive(&row["radius"])?;
        let angle = edges::number(&row["start_angle"])?+edges::number(&row["sweep_angle"])?/2.0;
        let tip = edges::polar(center,radius,angle);
        let name = row["label"].as_str().unwrap_or_default();
        output.automatic(&row["id"],"arc.radius",&format!("{name} 반경"),json!(radius),&[center,tip],"radial");
    }
    Ok(())
}

fn model_title<'a>(row: &'a Value, default: &'a str) -> &'a str
{
    row["text"].as_str().and_then(|text| text.rsplit_once(": ").map(|(title,_)| title)).unwrap_or(default)
}

fn model_missing(output: &mut Rows, id: &Value, title: &str)
{
    output.issue("missing",id,title,"선택한 모델 치수의 값이 미정이거나 이 뷰에서 원본을 찾을 수 없습니다.");
}

fn all_visible(port: &Value, visible: &BTreeSet<&str>) -> bool
{
    ["positive_geometry_id","reference_geometry_id"].iter().all(|field| port[field].as_str().is_some_and(|id| visible.contains(id)))
}

fn feed_positions(document: &Value, port: &Value) -> Option<[[f64;3];2]>
{
    let read = |field| {
        let coordinates = port["excitation_box"][field].as_array().filter(|rows| rows.len() == 3)?;
        let get = |index| crate::inspection::length_mm(document,&coordinates[index]).ok().flatten().filter(|value| value.abs() <= 1e6);
        Some([get(0)?,get(1)?,get(2)?])
    };
    Some([read("start")?,read("stop")?])
}

fn feed_dimensions(document: &Value, ports: &[Value], visible: &BTreeSet<&str>, outline: bool, output: &mut Rows)
{
    let mut ports = ports.iter().filter(|port| !outline && ["positive_geometry_id","reference_geometry_id"].iter()
        .any(|field| port[field].is_null() || port[field].as_str().is_some_and(|id| visible.contains(id)))).peekable();
    if ports.peek().is_none()
    {
        output.issue("not_applicable",&Value::Null,"급전 간극","이 뷰에 연결된 급전이 없습니다.");
    }
    for port in ports
    {
        let name = port["name"].as_str().unwrap_or_default();
        let missing = if !all_visible(port,visible)
        {
            "선택 뷰에 급전 양쪽 도체가 함께 표시되지 않습니다."
        }
        else if let Some([[x,y,z],[a,b,c]]) = feed_positions(document,port)
        {
            let distance = (a-x).hypot(b-y);
            if (c-z).abs() <= EPSILON && distance > EPSILON
            {
                output.automatic(&port["id"],"feed.gap",&format!("{name} 간극"),json!(distance),&[[x,y],[a,b]],"linear");
                continue;
            }
            "같은 높이에서 서로 다른 실제 급전 양단이 필요합니다."
        }
        else
        {
            "급전 양단의 실제 좌표를 먼저 지정하세요."
        };
        output.issue("missing",&port["id"],name,missing);
    }
}

fn smart_dimension(document: &Value, ports: &[Value], holes: &[Hole], visible: &BTreeSet<&str>, id: &str, output: &mut Rows) -> bool
{
    let Some(item) = document["extensions"]["rfad.smart-dimensions"]["items"].as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == id)) else
    {
        return false;
    };
    let anchors = &item["anchors"];
    let (points,physical) = match anchors["kind"].as_str()
    {
        Some("holes") =>
        {
            let find = |index| holes.iter().find(|hole| hole.id == anchors["ids"][index]);
            let (Some(a),Some(b)) = (find(0),find(1)) else
            {
                return false;
            };
            let [x,y] = a.center;
            let [a,b] = b.center;
            (Some([[x,y,0.0],[a,b,0.0]]),None)
        }
        Some("feed") =>
        {
            let Some(port) = ports.iter().find(|row| row["id"] == anchors["ids"][0] && all_visible(row,visible)) else
            {
                return false;
            };
            (feed_positions(document,port),Some(&port["id"]))
        }
        _ => return false,
    };
    let title = item["name"].as_str().unwrap_or("스마트 치수");
    if let Some([[x,y,z],[a,b,c]]) = points
    {
        let planar = (c-z).abs() <= EPSILON;
        let anchors = if planar {json!([[x,y],[a,b]])} else {json!([])};
        let physical = physical.filter(|_| planar);
        let key = if physical.is_some() {"feed.gap"} else {"smart.distance"};
        let source = &item["id"];
        output.emit(physical.unwrap_or(source),json!({"source_id":source,"dimension_key":key,"title":title,
            "kind":if planar {"linear"} else {"value"},"value":(a-x).hypot(b-y).hypot(c-z),"unit":"mm","anchors_mm":anchors}),
            json!({"source_id":source,"kind":"model","mode":item["mode"]}));
    }
    else
    {
        model_missing(output,&item["id"],title);
    }
    true
}
