//! @brief 원문 객체의 결정적 UUID·출처 참조와 기존 PCB 저장 레코드를 구성한다.

use super::*;
use crate::project::network_import::quantity::unit_scale;
use crate::project::pcb_import::manufacturing::Point;

#[derive(Clone,Copy)]
pub(super) enum Section
{
    Geometry,
    Cutout,
    Hole,
    Footprint,
    Aperture,
    Keepout,
}

impl Section
{
    fn command_name(self) -> &'static str
    {
        match self
        {
            Self::Geometry => "geometry",
            Self::Cutout => "cutout",
            Self::Hole => "hole",
            Self::Footprint => "footprint",
            Self::Aperture => "aperture",
            Self::Keepout => "keepout",
        }
    }

    pub(super) fn collection(self) -> &'static str
    {
        match self
        {
            Self::Geometry => "geometry",
            Self::Cutout => "board.cutouts",
            Self::Hole => "pcb.holes",
            Self::Footprint => "pcb.footprints",
            Self::Aperture => "pcb.apertures",
            Self::Keepout => "pcb.keepouts",
        }
    }

    fn name(self) -> &'static str
    {
        match self
        {
            Self::Geometry => "수입 도체",
            Self::Cutout => "기판 내부 절삭",
            Self::Hole => "관통 홀과 슬롯",
            Self::Footprint => "풋프린트",
            Self::Aperture => "마스크 및 페이스트 개구",
            Self::Keepout => "금지 영역",
        }
    }

    fn limit(self) -> usize
    {
        match self
        {
            Self::Geometry => 10_000,
            Self::Cutout => 16,
            Self::Hole | Self::Keepout => 64,
            Self::Footprint => 32,
            Self::Aperture => 128,
        }
    }
}

pub(super) struct Store<'a>
{
    pub document: &'a mut Value,
    pub upload: Uuid,
    pub frame: Uuid,
    pub bindings: Vec<Value>,
}

impl Store<'_>
{
    /// @brief 원문 하나의 안정적인 ID와 수량의 출처가 같은 봉인 기록을 가리킨다.
    pub(super) fn append(&mut self, section: Section, source: &str, suffix: &str, row: Value) -> Result<Uuid>
    {
        self.append_with_source(section,source,suffix,source,row)
    }

    /// @brief CAM의 원본 태그는 편집 UUID를 바꾸지 않고 출처 참조를 더 정확히 가리킨다.
    pub(super) fn append_with_source(&mut self, section: Section, source: &str, suffix: &str, reference_id: &str,
        mut row: Value) -> Result<Uuid>
    {
        let upload = self.upload;
        let id = Uuid::new_v5(&upload,format!("{source}:{}{suffix}",section.command_name()).as_bytes());
        let reference = reference(upload,reference_id);
        let records = self.records(section)?;
        if records.len() >= section.limit()
        {
            return Err(Error::Resource("가져오기의 PCB 레코드가 저장 한도를 초과했습니다."));
        }
        if records.iter().any(|row| row["id"] == json!(id))
        {
            return Err(Error::Conflict("같은 PCB 원문 객체 ID가 중복됐습니다."));
        }
        row["id"] = json!(id);
        row["name"] = json!(record_name(records,section,row["name"].as_str()));
        if matches!(section,Section::Geometry)
        {
            row["source_ref"] = json!(reference);
        }
        else
        {
            row["origin"] = json!({"import_id":upload,"source_object_id":reference_id});
            row["source_refs"] = json!([reference]);
        }
        records.push(row);
        self.bind(reference_id,section.collection(),id);
        Ok(id)
    }

    pub(super) fn bind(&mut self, source: &str, collection: &str, id: Uuid)
    {
        self.bindings.push(json!({"source_object_id":source,"collection":collection,"id":id}));
    }

    pub(super) fn row(&mut self, section: Section, id: Uuid) -> Result<&mut Value>
    {
        self.records(section)?.iter_mut().find(|row| row["id"] == json!(id))
            .ok_or(Error::Integrity("새 PCB 원문의 객체를 찾지 못했습니다."))
    }

    /// @brief 이번 후보가 바꾼 컬렉션만 교체 명령의 UUID 순서에 맞춘다.
    pub(super) fn sort_changed(&mut self) -> Result<()>
    {
        for section in [Section::Geometry,Section::Cutout,Section::Hole,Section::Footprint,Section::Aperture,Section::Keepout]
        {
            if self.bindings.iter().any(|row| row["collection"] == section.collection())
            {
                self.records(section)?.sort_by(|first,second| first["id"].as_str().cmp(&second["id"].as_str()));
            }
        }
        Ok(())
    }

    fn records(&mut self, section: Section) -> Result<&mut Vec<Value>>
    {
        let path = section.collection();
        let value = if let Some((name,key)) = path.split_once('.')
        {
            &mut self.document[name][key]
        }
        else
        {
            &mut self.document[path]
        };
        if value.is_null() && matches!(section,Section::Cutout)
        {
            *value = json!([]);
        }
        value.as_array_mut().ok_or(Error::Schema("PCB 원문 반영의 대상 레코드 목록이 필요합니다."))
    }
}

fn record_name(rows: &[Value], section: Section, explicit: Option<&str>) -> String
{
    let base = explicit.filter(|value| !value.is_empty()).map(str::to_owned).unwrap_or_else(|| {
        if matches!(section,Section::Geometry)
        {
            return section.name().to_owned();
        }
        (1..=rows.len()+1).map(|number| format!("{} {number:02}",section.name()))
            .find(|name| rows.iter().all(|row| row["name"] != name.as_str())).expect("PCB 객체의 새 이름")
    });
    std::iter::once(base.clone()).chain((1..=rows.len()+1).map(|number| format!("{base} {number:02}")))
        .find(|name| rows.iter().all(|row| row["name"] != name.as_str())).expect("PCB 객체의 중복 없는 이름")
}

pub(super) fn reference(upload: Uuid, source: &str) -> String
{
    format!("pcb-import:{upload}#{source}")
}

pub(super) fn geometry(frame: Uuid, kind: &str, layer: &str, net: Option<&str>) -> Value
{
    json!({"kind":kind,"role":"conductor","frame_id":frame,"layer_id":layer,"net_id":net,"material_ref":null,
        "include_in_em":true,"include_in_export":true})
}

pub(super) fn quantity(number: Option<f64>, dimension: &str, unit: &str, reference: &str) -> Value
{
    let scale = unit_scale(unit,dimension).expect("등록된 PCB 수량 표기 단위");
    json!({"value_si":number.map(|number| number*scale),"dimension":dimension,"display_unit":unit,
        "status":if number.is_some() {"source_default"} else {"missing"},"source_refs":[reference]})
}

pub(super) fn length(number: f64, reference: &str) -> Value
{
    quantity(Some(number),"length","mm",reference)
}

pub(super) fn angle(number: f64, reference: &str) -> Value
{
    quantity(Some(number),"angle","deg",reference)
}

pub(super) fn point([x,y]: Point, reference: &str) -> Value
{
    json!([length(x,reference),length(y,reference)])
}

pub(super) fn read_point(value: &Value) -> Result<Point>
{
    if value.as_array().is_none_or(|array| array.len() != 2)
    {
        return Err(Error::Integrity("봉인 PCB 도형의 mm 평면 좌표가 필요합니다."));
    }
    Ok([number(&value[0])?,number(&value[1])?])
}

pub(super) fn number(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|number| number.is_finite() && number.abs() <= 1e6)
        .ok_or(Error::Integrity("봉인 PCB의 도형 수치가 유한 범위를 벗어났습니다."))
}
