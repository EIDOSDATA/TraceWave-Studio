//! @brief KiCad 원형·사각 랜드, 관통 홀 및 실제 원래 단자를 조립한다.

use super::*;

impl<'b> KiCad<'_,'b>
{
    pub(super) fn contact(&mut self, item: &Value, source: &str, owner: Option<&str>, net: Option<&str>) -> Result<()>
    {
        let via = item["kind"] == "via";
        let pad_type = if via {"thru_hole"} else {field(&item["pad_type"])?};
        let mut source_layers: Vec<_> = record_rows(&item["layers"])?.filter_map(Value::as_str).collect();
        if source_layers.contains(&"*.Cu")
        {
            source_layers = record_rows(&self.data["layers"])?.filter_map(|row| row["name"].as_str())
                .filter(|name| name.ends_with(".Cu")).collect();
            if source_layers.is_empty()
            {
                source_layers = self.mapping.layer_order.iter().filter(|name| name.ends_with(".Cu")).copied().collect();
            }
        }
        source_layers.retain(|name| name.ends_with(".Cu"));
        let plated_pad = pad_type != "np_thru_hole";
        let mut target_layers = if plated_pad
        {
            source_layers.iter().map(|name| self.copper_layer(name,owner)).collect::<Result<Vec<_>>>()?
        }
        else
        {
            Vec::new()
        };
        let target_set: BTreeSet<_> = target_layers.iter().copied().collect();
        if target_set.len() != target_layers.len()
        {
            return Err(Error::Conflict("서로 다른 원본 도체층을 같은 층으로 합칠 수 없습니다."));
        }
        if via && target_layers.len() == 2 && self.conductors.len() >= 2
            && self.conductors.first().is_some_and(|name| target_set.contains(name))
            && self.conductors.last().is_some_and(|name| target_set.contains(name))
        {
            target_layers = self.conductors.clone();
        }
        let reference = model::reference(self.store.upload,source);
        let center = model::read_point(&item["center_mm"])?;
        let angle = if via {0.0} else {model::number(&item["rotation_deg"])?};
        let mut pads = Vec::new();
        if plated_pad
        {
            if target_layers.is_empty()
            {
                return Err(Error::Unsupported("실제 도체층이 없는 패드를 도체로 추정하지 않습니다."));
            }
            let overrides = item["padstack_layers"].as_object();
            if overrides.is_some_and(|rows| rows.keys().any(|name| !source_layers.contains(&name.as_str())))
            {
                return Err(Error::Schema("패드스택이 현재 도체층 밖을 참조합니다."));
            }
            for (index,layer) in target_layers.iter().enumerate()
            {
                let specification = source_layers.get(index).and_then(|name| overrides.and_then(|map| map.get(*name))).unwrap_or(item);
                let shape = if via {"circle"} else {field(&specification["pad_shape"])?};
                let size = if via
                {
                    [positive(&item["size_mm"])?;2]
                }
                else
                {
                    [positive(&specification["size_mm"][0])?,positive(&specification["size_mm"][1])?]
                };
                let shape = match shape
                {
                    "circle" if size[0] == size[1] => "circle",
                    "rect" => "rectangle",
                    _ => return Err(Error::Unsupported("현재 패드 모델은 수입 타원 또는 사용자 형상을 손실 없이 표현하지 못합니다.")),
                };
                let mut row = model::geometry(self.store.frame,"pad",layer,net);
                row["pad_shape"] = json!(shape);
                row["center"] = self.point(center,owner,&reference)?;
                row["size"] = model::point(size,&reference);
                row["rotation"] = self.angle(angle,owner,&reference)?;
                let index = index.to_string();
                let pad = self.append_owned(Section::Geometry,source,&index,owner,row)?;
                pads.push((pad,*layer));
            }
        }
        let hole = if via || !item["drill"].is_null()
        {
            let through = target_layers.iter().copied().collect::<BTreeSet<_>>();
            if (via || pad_type == "thru_hole") && through != self.conductors.iter().copied().collect()
            {
                return Err(Error::Unsupported("현재 새 기계 홀은 전체 적층 관통만 지원합니다."));
            }
            let (shape,plating) = if via
            {
                (self.round_hole(center,positive(&item["finished_hole_diameter_mm"])?,owner,&reference)?,"plated")
            }
            else
            {
                self.drill(&item["drill"],center,angle,owner,&reference)?
            };
            let pads: Vec<_> = pads.iter().map(|(id,_)| *id).collect();
            let row = json!({"shape":shape,"frame_id":self.store.frame,"span":{"kind":"through_base_stackup"},
                "tool_diameter":model::quantity(None,"length","mm",&reference),"surface_cut_ids":[],
                "plating":{"state":plating,"thickness":model::quantity(None,"length","mm",&reference),
                    "material_ref":null,"net_id":if plating == "plated" {net} else {None},"pad_ids":pads}});
            Some(self.append_owned(Section::Hole,source,"",owner,row)?)
        }
        else
        {
            None
        };
        if let Some(footprint) = self.owner(owner)?.and_then(|owner| owner.id)
            && let Some(number) = item["number"].as_str().filter(|value| !value.is_empty())
        {
            if pads.is_empty()
            {
                return Err(Error::Unsupported("패드가 없는 비도금 홀의 핀 번호를 전기 핀으로 추정하지 않습니다."));
            }
            let ids: Vec<_> = pads.iter().map(|(id,_)| *id).collect();
            self.pin(footprint,number,ids,hole)?;
        }
        if !via
        {
            self.pad_artwork(item,source,owner,&pads)?;
        }
        Ok(())
    }

    fn round_hole(&self, center: [f64;2], diameter: f64, owner: Option<&str>, reference: &str) -> Result<Value>
    {
        Ok(json!({"kind":"circle","center":self.point(center,owner,reference)?,"diameter":model::length(diameter,reference)}))
    }

    fn drill<'a>(&self, drill: &'a Value, center: [f64;2], angle: f64, owner: Option<&str>, reference: &str)
        -> Result<(Value,&'a str)>
    {
        if model::read_point(&drill["offset_mm"])? != [0.0,0.0]
        {
            return Err(Error::Unsupported("편심 drill의 좌표 의미는 현재 수입 profile에서 지원하지 않습니다."));
        }
        let (width,height) = (positive(&drill["size_mm"][0])?,positive(&drill["size_mm"][1])?);
        let geometry = match drill["shape"].as_str()
        {
            Some("circle") => self.round_hole(center,width,owner,reference)?,
            Some("capsule") =>
            {
                let (long,short,angle) = if height > width {(height,width,angle+90.0)} else {(width,height,angle)};
                json!({"kind":"capsule","center":self.point(center,owner,reference)?,"finished_length":model::length(long,reference),
                    "finished_width":model::length(short,reference),"rotation":self.angle(angle,owner,reference)?})
            }
            _ => return Err(Error::Geometry("KiCad 원문의 관통 홀 모양이 유효하지 않습니다.")),
        };
        let plating = drill["plating"].as_str().filter(|state| matches!(*state,"unplated" | "plated"))
            .ok_or(Error::Integrity("KiCad 홀의 도금 상태가 필요합니다."))?;
        Ok((geometry,plating))
    }

    fn pin(&mut self, footprint: Uuid, number: &str, ids: Vec<Uuid>, hole: Option<Uuid>) -> Result<()>
    {
        if number.chars().count() > 128 || number.chars().any(char::is_control)
        {
            return Err(Error::Schema("KiCad 원문의 풋프린트 핀 번호가 유효한 문자 범위를 벗어났습니다."));
        }
        let owner = self.store.row(Section::Footprint,footprint)?;
        let pins = owner["pins"].as_array_mut().expect("확인한 풋프린트 단자 목록");
        if let Some(pin) = pins.iter_mut().find(|pin| pin["number"] == number)
        {
            if hole.is_some() || !pin["hole_id"].is_null()
            {
                return Err(Error::Unsupported("같은 핀의 여러 관통 홀 관계는 현재 수입하지 않습니다."));
            }
            let pads = pin["pad_ids"].as_array_mut().expect("확인한 핀 패드 목록");
            if pads.len()+ids.len() > 8
            {
                return Err(Error::Resource("한 풋프린트 단자의 패드가 여덟 개를 초과했습니다."));
            }
            pads.extend(ids.into_iter().map(|id| json!(id)));
        }
        else
        {
            if pins.len() >= 64 || ids.len() > 8
            {
                return Err(Error::Resource("풋프린트 단자 또는 패드가 상한을 초과했습니다."));
            }
            pins.push(json!({"number":number,"pad_ids":ids,"hole_id":hole}));
        }
        Ok(())
    }
}
