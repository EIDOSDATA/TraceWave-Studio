//! @brief 사용자 필드 기록을 E·H의 실제 격자와 CSXCAD HDF5 기록으로 변환한다.

use super::boundary::{Boundary, PML_CELLS};
use super::{comma, xml_plain_box};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write;

mod view;
pub(crate) use view::{FieldMonitor, FieldPage, FieldSamples};

const ELECTRIC_FILE: &str = "pcb_probe_E.h5";
const MAGNETIC_FILE: &str = "pcb_probe_H.h5";
const REGION_SCHEMA: &str = "rfad.pcb-field-region/0.1";
const LEGACY_PLANE_SCHEMA: &str = "rfad.pcb-electric-plane/0.1";
const MAX_FIELD_POINTS: usize = 4096;

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Span
{
    Plane(f64),
    Range([f64; 2]),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request
{
    frequency_hz: f64,
    x_mm: Span,
    y_mm: Span,
    z_mm: Span,
    #[serde(default)]
    magnetic: bool,
}

pub(super) struct Recording
{
    frequency_hz: f64,
    electric: Region,
    magnetic: Option<Region>,
    legacy_plane: bool,
}

struct Region
{
    start_indices: [usize; 3],
    stop_indices: [usize; 3],
    start_mm: [f64; 3],
    stop_mm: [f64; 3],
    primitive_start_mm: [f64; 3],
    primitive_stop_mm: [f64; 3],
    point_count: usize,
}

impl Request
{
    /** @brief 요청을 검증하고 E 기본 격자와 H 쌍대 격자의 기록 범위를 각각 구한다. */
    pub(super) fn resolve(&self, mesh: &[Vec<f64>; 3], boundaries: [Boundary; 6], band: [f64; 2]) -> Result<Recording>
    {
        let spans = [&self.x_mm, &self.y_mm, &self.z_mm];
        if !(band[0]..=band[1]).contains(&self.frequency_hz)
            || spans.iter().filter(|span| matches!(span, Span::Range(_))).count() < 2
        {
            return Err(Error::Schema("필드 주파수는 해석 대역 안에 있어야 하고 두 축 이상의 범위를 지정해야 합니다."));
        }
        let pml = boundaries.map(|face| if face == Boundary::Pml8 {PML_CELLS} else {0});
        let electric = Region::resolve(spans, mesh, pml, false)?;
        let magnetic = self.magnetic.then(|| Region::resolve(spans, mesh, pml, true)).transpose()?;
        Ok(Recording {frequency_hz:self.frequency_hz, electric, magnetic,
            legacy_plane:!self.magnetic && matches!(self.z_mm, Span::Plane(_))})
    }
}

impl Recording
{
    pub(super) fn report(&self) -> Value
    {
        let schema = if self.legacy_plane {LEGACY_PLANE_SCHEMA} else {REGION_SCHEMA};
        let mut result = self.electric.report(schema, self.frequency_hz, 10);
        if let Some(magnetic) = &self.magnetic
        {
            result["magnetic"] = magnetic.report(REGION_SCHEMA, self.frequency_hz, 11);
        }
        result
    }

    pub(super) fn files(&self) -> impl Iterator<Item = &'static str>
    {
        std::iter::once(ELECTRIC_FILE).chain(self.magnetic.as_ref().map(|_| MAGNETIC_FILE))
    }

    pub(super) fn write_xml(&self, xml: &mut String)
    {
        self.electric.write_xml(xml, "pcb_probe_E", self.frequency_hz, 10);
        if let Some(magnetic) = &self.magnetic
        {
            magnetic.write_xml(xml, "pcb_probe_H", self.frequency_hz, 11);
        }
    }
}

impl Region
{
    fn resolve(spans: [&Span; 3], mesh: &[Vec<f64>; 3], pml: [usize; 6], magnetic: bool) -> Result<Self>
    {
        let mut result = Self {start_indices:[0;3],stop_indices:[0;3],start_mm:[0.;3],stop_mm:[0.;3],
            primitive_start_mm:[0.;3],primitive_stop_mm:[0.;3],point_count:1};
        for (index, span) in spans.into_iter().enumerate()
        {
            let primary = &mesh[index];
            let dual: Vec<f64>;
            let nodes = if magnetic
            {
                dual = primary.windows(2).map(|lines| (lines[0] + lines[1]) * 0.5).collect();
                &dual
            }
            else
            {
                primary
            };
            let low = pml[2 * index] + 1;
            let high = primary.len().checked_sub(pml[2 * index + 1] + 2).filter(|last| *last >= low && *last < nodes.len())
                .ok_or(Error::Geometry("필드를 기록할 흡수층 안쪽 격자가 없습니다."))?;
            let [left,right] = span.indices(nodes, low, high)?;
            let [start,stop] = [nodes[left],nodes[right]];
            result.point_count *= right - left + 1;
            result.start_indices[index] = left;
            result.stop_indices[index] = right;
            result.start_mm[index] = start;
            result.stop_mm[index] = stop;
            result.primitive_start_mm[index] = start;
            result.primitive_stop_mm[index] = stop;
            if left < right
            {
                result.primitive_start_mm[index] += (nodes[left + 1] - start) * 0.25;
                result.primitive_stop_mm[index] -= (stop - nodes[right - 1]) * 0.25;
            }
        }
        if result.point_count > MAX_FIELD_POINTS
        {
            return Err(Error::Resource("한 필드는 최대 4096개 격자점을 기록할 수 있습니다."));
        }
        Ok(result)
    }

    fn report(&self, schema: &str, frequency_hz: f64, dump_type: u8) -> Value
    {
        json!({"schema":schema,"start_indices":self.start_indices,"stop_indices":self.stop_indices,
            "start_mm":self.start_mm,"stop_mm":self.stop_mm,
            "primitive_start_mm":self.primitive_start_mm,"primitive_stop_mm":self.primitive_stop_mm,
            "frequency_hz":[frequency_hz],"dump_mode":0,"dump_type":dump_type,"point_count":self.point_count})
    }

    fn write_xml(&self, xml: &mut String, name: &str, frequency_hz: f64, dump_type: u8)
    {
        write_dump(xml, name, dump_type, 0, &[frequency_hz], [[self.primitive_start_mm,self.primitive_stop_mm]]);
    }
}

impl Span
{
    fn indices(&self, nodes: &[f64], low: usize, high: usize) -> Result<[usize; 2]>
    {
        let allowed = nodes[low]..=nodes[high];
        match *self
        {
            Self::Plane(value) =>
            {
                if !(-1e6..=1e6).contains(&value)
                {
                    return Err(Error::Schema("필드 단면 좌표가 유한 범위를 벗어났습니다."));
                }
                if !allowed.contains(&value)
                {
                    return Err(Error::Geometry("필드 단면 좌표가 해석 내부 격자를 벗어났습니다."));
                }
                let index = (low..=high).min_by(|a,b| (nodes[*a] - value).abs().total_cmp(&(nodes[*b] - value).abs()))
                    .ok_or(Error::Geometry("필드 단면이 놓일 격자선이 없습니다."))?;
                Ok([index,index])
            }
            Self::Range([start,stop]) =>
            {
                if !(-1e6..=1e6).contains(&start) || !(-1e6..=1e6).contains(&stop) || start >= stop
                {
                    return Err(Error::Schema("필드 범위의 양끝은 유한하고 증가해야 합니다."));
                }
                if !allowed.contains(&start) || !allowed.contains(&stop)
                {
                    return Err(Error::Geometry("필드 기록 범위가 해석 내부 격자를 벗어났습니다."));
                }
                let left = nodes.partition_point(|line| *line < start);
                let right = nodes.partition_point(|line| *line <= stop) - 1;
                if right <= left
                {
                    return Err(Error::Geometry("필드 범위의 각 축에 실제 격자선이 두 개 이상 있어야 합니다."));
                }
                Ok([left,right])
            }
        }
    }
}

/// @brief 주파수 영역 HDF5 기록 속성에 하나 이상의 격자 상자를 연결한다.
pub(super) fn write_dump(xml: &mut String, name: &str, dump_type: u8, dump_mode: u8, frequency_hz: &[f64],
    boxes: impl IntoIterator<Item = [[f64; 3]; 2]>)
{
    let _ = write!(xml, "<DumpBox Name=\"{name}\" Type=\"0\" Weight=\"1\" NormDir=\"-1\" DumpType=\"{dump_type}\" DumpMode=\"{dump_mode}\" FileType=\"1\"><Primitives>");
    for [start,stop] in boxes
    {
        xml.push_str(&xml_plain_box(start, stop, 0));
    }
    let _ = writeln!(xml, "</Primitives><FD_Samples>{}</FD_Samples></DumpBox>", comma(frequency_hz));
}

/// @brief 엔진의 HDF5 원시 형식 식별자를 검사한다.
pub(super) fn check_raw(name: &str, bytes: &[u8]) -> Result<()>
{
    if name.ends_with(".h5") && !bytes.starts_with(b"\x89HDF\r\n\x1a\n")
    {
        return Err(Error::Integrity("openEMS 필드 원시 파일의 HDF5 형식 식별자가 다릅니다."));
    }
    Ok(())
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn electric_and_magnetic_planes_use_different_yee_nodes()
    {
        let mesh = [0,1,2].map(|_| vec![0.,1.,2.,3.,4.,5.]);
        let mut request = Request {frequency_hz:2.5e9, x_mm:Span::Range([1.5,3.5]),
            y_mm:Span::Range([1.5,3.5]), z_mm:Span::Plane(2.), magnetic:true};
        let recording = request.resolve(&mesh, [Boundary::Mur;6], [2e9,4e9]).unwrap();
        let report = recording.report();
        assert_eq!(report["start_mm"], json!([2.,2.,2.]));
        assert_eq!(report["point_count"], 4);
        assert_eq!(report["magnetic"]["start_mm"], json!([1.5,1.5,1.5]));
        assert_eq!(report["magnetic"]["point_count"], 9);
        assert!(check_raw("excitation-1/pcb_probe_H.h5", "잘못된 파일".as_bytes()).is_err());
        request.magnetic = false;
        let electric = request.resolve(&mesh, [Boundary::Mur;6], [2e9,4e9]).unwrap();
        assert_eq!(electric.report()["schema"], LEGACY_PLANE_SCHEMA);
        assert_eq!(electric.files().collect::<Vec<_>>(), [ELECTRIC_FILE]);
    }
}
