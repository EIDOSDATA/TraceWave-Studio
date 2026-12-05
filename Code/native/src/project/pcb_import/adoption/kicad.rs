//! @brief KiCad 보드·풋프린트의 원래 도형, 접촉 및 소유 관계를 설계 후보로 구성한다.

use super::model::{self,Section,Store};
use super::placement::Placement;
use super::*;
use crate::project::pcb_import::manufacturing::regions::polygon;
use geo::{Area,Validation};

mod artwork;
mod contacts;

struct Owner
{
    id: Option<Uuid>,
    placement: Option<Placement>,
}

struct KiCad<'a,'b>
{
    store: Store<'a>,
    before: &'b Value,
    mapping: &'b Mapping<'b>,
    data: &'b Value,
    path: &'b str,
    owners: BTreeMap<String,Owner>,
    default_owner: Option<String>,
    conductors: Vec<&'b str>,
}

/// @brief 원문 전체를 한 후보에 조립하고 하나라도 유효하지 않으면 게시할 후보를 만들지 않는다.
pub(super) fn append<'a,'b>(before: &'b Value, candidate: &'a mut Value, mapping: &'b Mapping<'b>, upload: Uuid,
    path: &'b str, data: &'b Value) -> Result<Vec<Value>>
{
    let format = field(&data["format"])?;
    let is_board = format == BOARD_FORMAT;
    let store = Store {document:candidate,upload,frame:mapping.frame,bindings:Vec::new()};
    let mut copper = record_rows(&before["stackup"])?;
    let mut ordered: Vec<_> = copper.by_ref().filter(|row| row["role"] == "conductor").collect();
    ordered.sort_by_key(|row| row["order"].as_i64());
    let conductors = ordered.into_iter().map(|row| field(&row["id"])).collect::<Result<Vec<_>>>()?;
    let mut state = KiCad {store,before,mapping,data,path,owners:BTreeMap::new(),default_owner:None,conductors};
    if is_board
    {
        if !mapping.placement.is_null()
        {
            return Err(Error::Unsupported("기판 파일의 world 좌표를 다시 배치할 수 없습니다."));
        }
        board::apply(&mut state.store,path,&data["edges"])?;
    }
    else if format != FOOTPRINT_FORMAT || record_rows(&data["edges"])?.next().is_some()
    {
        return Err(Error::Unsupported("풋프린트의 Edge.Cuts를 기판 절삭으로 추정하지 않습니다."));
    }
    let placement = (!mapping.placement.is_null()).then_some(mapping.placement);
    state.footprints(!is_board,placement)?;
    for (index,item) in record_rows(&data["shapes"])?.enumerate()
    {
        let source = state.source("shape",index,item);
        let owner = state.source_owner(item);
        let code = item["net_code"].as_u64().ok_or(Error::Integrity("KiCad 도체에 원래 넷 코드가 필요합니다."))?;
        let net = mapping.net(&code.to_string())?;
        match item["kind"].as_str()
        {
            Some("line_path" | "arc_path" | "planar_region") => state.conductor(item,&source,owner.as_deref(),net)?,
            Some("pad" | "via") => state.contact(item,&source,owner.as_deref(),net)?,
            _ => return Err(Error::Unsupported("지원하지 않는 수입 도체 종류입니다.")),
        }
    }
    state.auxiliary()?;
    state.store.sort_changed()?;
    Ok(state.store.bindings)
}

impl<'b> KiCad<'_,'b>
{
    fn footprints(&mut self, standalone: bool, requested: Option<&Value>) -> Result<()>
    {
        let mut records = record_rows(&self.data["footprints"])?;
        if standalone && records.len() != 1
        {
            return Err(Error::Unsupported("독립 풋프린트 하나만 명시 재배치할 수 있습니다."));
        }
        for (index,item) in records.by_ref().enumerate()
        {
            let key = item["id"].as_str().map_or_else(|| format!("footprint:{index}"),str::to_owned);
            let source = format!("{}:{key}",self.path);
            if self.owners.contains_key(&key)
            {
                return Err(Error::Conflict("중복된 풋프린트 원본 ID입니다."));
            }
            let technical = item["technical_container"] == true;
            if technical
            {
                if requested.is_some()
                {
                    return Err(Error::Unsupported("기술 컨테이너에는 풋프린트 사용자 배치를 지정할 수 없습니다."));
                }
                self.owners.insert(key,Owner {id:None,placement:None});
                continue;
            }
            let reference = model::reference(self.store.upload,&source);
            let placement = Placement::read(&item["placement"],requested,&reference)?;
            if placement.flip() && self.conductors.len() < 2
            {
                return Err(Error::Unsupported("상하면 반전에는 양면의 실제 도체층이 필요합니다."));
            }
            let label = item["properties"]["Reference"].as_str().filter(|name| !name.is_empty()).unwrap_or(field(&item["library_id"])?);
            let row = json!({"name":label,"reference":item["properties"]["Reference"],"value":item["properties"]["Value"],
                "library_id":item["library_id"],"placement":placement.record,"members":[],"pins":[],"placement_envelope":null,
                "edit_state":"original"});
            let id = self.store.append(Section::Footprint,&source,"",row)?;
            if standalone && item["id"].is_null()
            {
                self.default_owner = Some(key.clone());
            }
            self.owners.insert(key,Owner {id:Some(id),placement:Some(placement)});
        }
        Ok(())
    }

    fn conductor(&mut self, item: &Value, source: &str, owner: Option<&str>, net: Option<&str>) -> Result<()>
    {
        let kind = field(&item["kind"])?;
        let layer = self.copper_layer(field(&item["layer"])?,owner)?;
        let reference = model::reference(self.store.upload,source);
        let mut row = model::geometry(self.store.frame,kind,layer,net);
        match kind
        {
            "line_path" =>
            {
                let (start,end) = (model::read_point(&item["start_mm"])?,model::read_point(&item["end_mm"])?);
                if start == end
                {
                    return Err(Error::Geometry("영 길이 KiCad 배선을 적용할 수 없습니다."));
                }
                row["start"] = self.point(start,owner,&reference)?;
                row["end"] = self.point(end,owner,&reference)?;
                row["width"] = model::length(positive(&item["width_mm"])?,&reference);
            }
            "arc_path" =>
            {
                row["center"] = self.point(model::read_point(&item["center_mm"])?,owner,&reference)?;
                row["radius"] = model::length(positive(&item["radius_mm"])?,&reference);
                row["width"] = model::length(positive(&item["width_mm"])?,&reference);
                row["start_angle"] = self.angle(model::number(&item["start_angle_deg"])?,owner,&reference)?;
                let sweep = model::number(&item["sweep_angle_deg"])?;
                if sweep == 0.0 || sweep.abs() > 360.0
                {
                    return Err(Error::Geometry("KiCad 배선 원호의 실제 진행각을 확인하지 못했습니다."));
                }
                row["sweep_angle"] = self.placement(owner)?.map_or_else(|| model::angle(sweep,&reference),|place| place.sweep(sweep,&reference));
            }
            "planar_region" =>
            {
                let fill = &item["fill_settings"];
                if !fill.is_null() && (fill["connect_pads"] != "yes" || [ "clearance_mm","thermal_gap_mm" ].iter().any(|key| {
                    !fill[*key].is_null() && fill[*key].as_f64() != Some(0.0)
                }))
                {
                    return Err(Error::Unsupported("열연결·간격 재계산이 필요한 zone은 원문 경계만 도체로 추정하지 않습니다."));
                }
                let shape = self.polygon(item,owner,&reference)?;
                row["outer"] = shape["outer"].clone();
                row["holes"] = shape["holes"].clone();
            }
            _ => return Err(Error::Unsupported("지원하지 않는 KiCad 동박 종류입니다.")),
        }
        self.append_owned(Section::Geometry,source,"",owner,row)?;
        Ok(())
    }

    fn polygon(&self, item: &Value, owner: Option<&str>, reference: &str) -> Result<Value>
    {
        let mut loops = vec![read_boundary(&item["outer_mm"])?];
        if !item["holes_mm"].is_null()
        {
            let holes = record_rows(&item["holes_mm"])?;
            if holes.len() > 8
            {
                return Err(Error::Resource("기판 동박의 절연 구멍이 여덟 개를 초과했습니다."));
            }
            for hole in holes
            {
                loops.push(read_boundary(hole)?);
            }
        }
        if loops.iter().map(Vec::len).sum::<usize>() > 64
            || !polygon(loops.clone()).is_some_and(|shape| shape.is_valid() && shape.unsigned_area() > 0.0)
        {
            return Err(Error::Geometry("KiCad 동박의 닫힌 외곽 또는 절연 구멍을 확인하십시오."));
        }
        let mut quantity_loops = loops.into_iter().map(|points| {
            points.into_iter().map(|point| self.point(point,owner,reference)).collect::<Result<Vec<_>>>()
        });
        let outer = quantity_loops.next().expect("PCB 외곽 목록")?;
        let holes = quantity_loops.collect::<Result<Vec<_>>>()?;
        Ok(json!({"kind":"polygon","outer":outer,"holes":holes}))
    }

    fn copper_layer(&self, name: &str, owner: Option<&str>) -> Result<&'b str>
    {
        let target = self.mapping.layer(name)?;
        let index = self.conductors.iter().position(|layer| *layer == target)
            .ok_or(Error::Conflict("도체를 제조 이미지 층으로 대응할 수 없습니다."))?;
        if self.placement(owner)?.is_some_and(Placement::flip)
        {
            return Ok(self.conductors[self.conductors.len()-1-index]);
        }
        Ok(target)
    }

    fn point(&self, point: [f64;2], owner: Option<&str>, reference: &str) -> Result<Value>
    {
        self.placement(owner)?.map_or_else(|| Ok(model::point(point,reference)),|place| place.point(point,reference))
    }

    fn angle(&self, angle: f64, owner: Option<&str>, reference: &str) -> Result<Value>
    {
        Ok(self.placement(owner)?.map_or_else(|| model::angle(angle,reference),|place| place.angle(angle,reference)))
    }

    fn placement(&self, key: Option<&str>) -> Result<Option<&Placement>>
    {
        Ok(self.owner(key)?.and_then(|owner| owner.placement.as_ref()))
    }

    fn owner(&self, key: Option<&str>) -> Result<Option<&Owner>>
    {
        key.map(|key| self.owners.get(key).ok_or(Error::Conflict("풋프린트 소유 원문을 찾을 수 없습니다."))).transpose()
    }

    fn append_owned(&mut self, section: Section, source: &str, suffix: &str, key: Option<&str>, row: Value) -> Result<Uuid>
    {
        let owner = self.owner(key)?.map(|owner| owner.id);
        let id = self.store.append(section,source,suffix,row)?;
        match owner
        {
            Some(Some(footprint)) =>
            {
                let owner = self.store.row(Section::Footprint,footprint)?;
                let members = owner["members"].as_array_mut().expect("확인한 풋프린트 소유 목록");
                if members.len() >= 64
                {
                    return Err(Error::Resource("한 풋프린트의 원문 멤버가 64개를 초과했습니다."));
                }
                let collection = section.collection().strip_prefix("pcb.").unwrap_or(section.collection());
                members.push(json!({"collection":collection,"id":id}));
            }
            Some(None) =>
            {
                let technical = format!("{}:{}",self.path,key.expect("원래 기술 컨테이너 ID"));
                self.store.bind(&technical,section.collection(),id);
            }
            None => {}
        }
        Ok(id)
    }

    fn source_owner(&self, item: &Value) -> Option<String>
    {
        item["footprint_id"].as_str().map(str::to_owned).or_else(|| self.default_owner.clone())
    }

    fn source(&self, family: &str, index: usize, item: &Value) -> String
    {
        let id = item["id"].as_str().map_or_else(|| format!("{family}:{index}"),str::to_owned);
        format!("{}:{id}",self.path)
    }
}

fn record_rows(value: &Value) -> Result<std::slice::Iter<'_,Value>>
{
    Ok(value.as_array().ok_or(Error::Integrity("봉인 KiCad 원문의 객체 목록이 필요합니다."))?.iter())
}

fn read_boundary(value: &Value) -> Result<Vec<[f64;2]>>
{
    let rows = record_rows(value)?;
    if !(3..=64).contains(&rows.len())
    {
        return Err(Error::Resource("원문 외곽의 정점은 3~64개여야 합니다."));
    }
    rows.map(model::read_point).collect()
}

fn positive(value: &Value) -> Result<f64>
{
    let number = model::number(value)?;
    if number <= 0.0
    {
        return Err(Error::Geometry("KiCad 원문에 양수의 실제 도형 치수가 필요합니다."));
    }
    Ok(number)
}
