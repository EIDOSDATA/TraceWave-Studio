//! @brief KiCad의 명시 마스크·페이스트 개구, 배치 외곽과 금지 영역을 보존한다.

use super::*;

impl<'b> KiCad<'_,'b>
{
    pub(super) fn pad_artwork(&mut self, item: &Value, source: &str, owner: Option<&str>, pads: &[(Uuid,&str)]) -> Result<()>
    {
        let reference = model::reference(self.store.upload,source);
        for name in record_rows(&item["layers"])?.filter_map(Value::as_str)
            .filter(|name| name.ends_with(".Mask") || name.ends_with(".Paste"))
        {
            if name.starts_with("*.")
            {
                return Err(Error::Unsupported("양면 제조 이미지의 암시 대응 대신 각 면을 명시하십시오."));
            }
            let layer = self.artwork_layer(name,owner)?;
            let copper = self.copper_layer(if name.starts_with("F.") {"F.Cu"} else {"B.Cu"},owner)?;
            let pad = pads.iter().find(|(_,layer)| *layer == copper).map(|(id,_)| *id)
                .ok_or(Error::Conflict("제조 개구와 같은 면의 실제 패드가 없습니다."))?;
            let (margin,ratio) = if layer["role"] == "solder_mask"
            {
                (item["solder_mask_margin"].as_f64(),Some(0.0))
            }
            else
            {
                (item["solder_paste_margin"].as_f64(),item["solder_paste_margin_ratio"].as_f64())
            };
            let row = json!({"artwork_layer_id":layer["id"],"definition":{"mode":"pad_margin","pad_id":pad,
                "margin":model::quantity(margin,"length","mm",&reference),"size_ratio":model::quantity(ratio,"dimensionless","1",&reference)}});
            self.append_owned(Section::Aperture,source,name,owner,row)?;
        }
        Ok(())
    }

    pub(super) fn auxiliary(&mut self) -> Result<()>
    {
        for (index,item) in record_rows(&self.data["keepouts"])?.enumerate()
        {
            let source = self.source("keepout",index,item);
            let reference = model::reference(self.store.upload,&source);
            let owner = self.source_owner(item);
            let owner = owner.as_deref();
            let flags = item["prohibit"].as_object().ok_or(Error::Integrity("KiCad 금지 영역의 원래 규칙이 필요합니다."))?;
            if flags.keys().any(|name| !matches!(name.as_str(),"tracks" | "vias" | "pads" | "copperpour" | "copper_pours" | "footprints"))
                || flags.values().any(|value| !value.is_boolean())
            {
                return Err(Error::Unsupported("지원하지 않는 금지 영역 규칙입니다."));
            }
            let mut prohibit = json!({});
            for key in ["tracks","vias","pads","copper_pours","footprints"]
            {
                let value = if key == "copper_pours" {flags.get("copperpour").or_else(|| flags.get(key))} else {flags.get(key)};
                prohibit[key] = json!(value.and_then(Value::as_bool).unwrap_or(false));
            }
            let row = json!({"shape":self.polygon(item,owner,&reference)?,"frame_id":self.store.frame,
                "layer_ids":[self.copper_layer(field(&item["layer"])?,owner)?],"prohibit":prohibit});
            self.append_owned(Section::Keepout,&source,"",owner,row)?;
        }
        for (index,item) in record_rows(&self.data["artwork"])?.enumerate()
        {
            let source = self.source("artwork",index,item);
            let reference = model::reference(self.store.upload,&source);
            let owner = self.source_owner(item);
            let owner = owner.as_deref();
            let layer = field(&item["layer"])?;
            let shape = match item["kind"].as_str()
            {
                Some("circle") => json!({"kind":"circle","center":self.point(model::read_point(&item["center_mm"])?,owner,&reference)?,
                    "diameter":model::length(2.0*positive(&item["radius_mm"])?,&reference)}),
                Some("rect" | "poly") => self.polygon(item,owner,&reference)?,
                _ => return Err(Error::Unsupported("열린 선·원호 이미지를 닫힌 제조 개구로 추정하지 않습니다.")),
            };
            if layer.ends_with(".CrtYd")
            {
                let id = self.owner(owner)?.and_then(|owner| owner.id)
                    .ok_or(Error::Unsupported("배치 외곽은 명시 풋프린트 하나에 속해야 합니다."))?;
                let record = self.store.row(Section::Footprint,id)?;
                if !record["placement_envelope"].is_null()
                {
                    return Err(Error::Unsupported("풋프린트의 단일 닫힌 배치 외곽만 적용합니다."));
                }
                record["placement_envelope"] = shape;
                self.store.bind(&source,Section::Footprint.collection(),id);
                continue;
            }
            if item["fill"] != "solid" || item["width_mm"].as_f64() != Some(0.0)
            {
                return Err(Error::Unsupported("획 폭이 있는 제조 이미지의 채움은 현재 적용하지 않습니다."));
            }
            let layer = self.artwork_layer(layer,owner)?;
            let row = json!({"artwork_layer_id":layer["id"],"definition":{"mode":"explicit_shape","shape":shape}});
            self.append_owned(Section::Aperture,&source,"",owner,row)?;
        }
        Ok(())
    }

    fn artwork_layer(&self, source: &str, owner: Option<&str>) -> Result<&'b Value>
    {
        let error = || Error::Conflict("제조 개구에는 원문의 역할·면과 대응하는 기존 사용 층이 필요합니다.");
        let target = self.mapping.layer(source)?;
        let mut layers = record_rows(&self.before["pcb"]["artwork_layers"])?;
        let layer = layers.by_ref().find(|row| row["id"] == target && row["use_state"] == "used").ok_or_else(error)?;
        let (role,side) = match source
        {
            "F.Mask" => ("solder_mask","top"),
            "B.Mask" => ("solder_mask","bottom"),
            "F.Paste" => ("solder_paste","top"),
            "B.Paste" => ("solder_paste","bottom"),
            _ => return Err(error()),
        };
        if layer["role"] != role || layer["side"] != side
        {
            return Err(error());
        }
        if self.placement(owner)?.is_some_and(Placement::flip)
        {
            let opposite = if side == "top" {"bottom"} else {"top"};
            return record_rows(&self.before["pcb"]["artwork_layers"])?
                .find(|row| row["role"] == role && row["side"] == opposite && row["use_state"] == "used")
                .ok_or(Error::Conflict("반대면의 실제 사용하는 제조 이미지 층이 필요합니다."));
        }
        Ok(layer)
    }
}
