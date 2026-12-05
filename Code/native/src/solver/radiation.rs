//! @brief 기판과 PML 사이의 NF2FF 폐곡면과 면별 E·H 파일을 고정한다.

use super::{boundary::{Boundary, PML_CELLS}, comma, field::write_dump, increasing, solver_digest};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Write;
use std::path::{Path, PathBuf};

mod view;
pub(crate) use view::{RadiationFrame, RadiationObservations, RadiationPage, radiation_chart, radiation_observations};

const NAME: &str = "pcb_nf2ff";
const PML_SEPARATION: usize = 2;
pub(super) const SURFACE_FILES: [&str; 12] = [
    "pcb_nf2ff_E_0.h5", "pcb_nf2ff_E_1.h5", "pcb_nf2ff_E_2.h5",
    "pcb_nf2ff_E_3.h5", "pcb_nf2ff_E_4.h5", "pcb_nf2ff_E_5.h5",
    "pcb_nf2ff_H_0.h5", "pcb_nf2ff_H_1.h5", "pcb_nf2ff_H_2.h5",
    "pcb_nf2ff_H_3.h5", "pcb_nf2ff_H_4.h5", "pcb_nf2ff_H_5.h5",
];
pub(super) const TRANSFORM_INPUT: &str = "nf2ff.xml";
pub(super) const TRANSFORM_LOG: &str = "nf2ff.log";
pub(super) const FAR_FIELD_FILE: &str = "pcb_nf2ff.h5";
pub(super) const TRANSFORM_FILES: [&str; 3] = [TRANSFORM_INPUT, TRANSFORM_LOG, FAR_FIELD_FILE];

pub(super) fn executable(openems: &Path) -> Result<PathBuf>
{
    let name = format!("nf2ff{}", std::env::consts::EXE_SUFFIX);
    openems.with_file_name(name).canonicalize().map_err(|error| match error.kind()
    {
        std::io::ErrorKind::NotFound => Error::Unsupported("openEMS와 같은 설치 폴더에 공식 네이티브 nf2ff가 필요합니다."),
        _ => error.into(),
    })
}

pub(crate) fn verify_transform(openems: &Path, identity: &Value) -> Result<()>
{
    if let Some(pinned) = identity["nf2ff_sha256"].as_str()
        && solver_digest(&executable(openems)?)? != pinned
    {
        return Err(Error::Version("봉인한 NF2FF 프로그램과 현재 파일이 다릅니다."));
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request
{
    frequency_hz: Vec<f64>,
    theta_step_deg: usize,
    phi_step_deg: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    box_clearance_mm: Option<f64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input
{
    pub request: Request,
    pub physical_board_bounds_mm: [[f64; 2]; 3],
}

pub(super) struct Recording<'a>
{
    frequency_hz: &'a [f64],
    theta_deg: Vec<usize>,
    phi_deg: Vec<usize>,
    physical_mm: [[f64; 2]; 3],
    pml_mm: [[f64; 2]; 3],
    start_mm: [f64; 3],
    stop_mm: [f64; 3],
    clearance_mm: Option<f64>,
}

impl Input
{
    /// @brief 여섯 PML8 면 안에서 물리 기판 전체를 감싸는 기록 상자를 격자에 놓는다.
    pub(super) fn resolve(&self, mesh: &[Vec<f64>; 3], faces: [Boundary; 6], band: [f64; 2]) -> Result<Recording<'_>>
    {
        let request = &self.request;
        if faces != [Boundary::Pml8;6]
        {
            return Err(Error::Unsupported("NF2FF 폐곡면에는 여섯 면의 PML8 경계가 필요합니다."));
        }
        if !(1..=3).contains(&request.frequency_hz.len()) || !increasing(&request.frequency_hz)
            || request.frequency_hz.iter().any(|f| !(band[0]..=band[1]).contains(f))
        {
            return Err(Error::Schema("NF2FF는 해석 대역 안에 있는 증가하는 주파수 1~3개를 기록합니다."));
        }
        if ![5,10,15,30].contains(&request.theta_step_deg) || ![5,10,15,30].contains(&request.phi_step_deg)
            || request.box_clearance_mm.is_some_and(|value| !value.is_finite() || value <= 0. || value > 150.)
        {
            return Err(Error::Resource("NF2FF 각도 간격은 5·10·15·30도이며, 지정한 폐곡면 간격은 150 mm 이하여야 합니다."));
        }
        let mut start_mm = [0.;3];
        let mut stop_mm = [0.;3];
        let mut pml_mm = [[0.;2];3];
        for (axis, values) in mesh.iter().enumerate()
        {
            let [min,max] = self.physical_board_bounds_mm[axis];
            let inner = PML_CELLS + PML_SEPARATION;
            if values.len() <= 2 * inner + 2 || !min.is_finite() || !max.is_finite() || min >= max
            {
                return Err(Error::Geometry("NF2FF 폐곡면의 물리 기판 또는 흡수층 주변 공기 격자가 유효하지 않습니다."));
            }
            let (first, last) = if let Some(clearance) = request.box_clearance_mm
            {
                let lower = rounded(min - clearance);
                let upper = rounded(max + clearance);
                (values.partition_point(|line| *line <= lower).checked_sub(1),
                    values.partition_point(|line| *line < upper))
            }
            else
            {
                (Some(inner), values.len() - 1 - inner)
            };
            let Some(first) = first.filter(|first| *first >= inner && *first < last) else
            {
                return Err(Error::Geometry("NF2FF 폐곡면과 흡수층 사이에 두 개 이상의 공기 셀이 필요합니다."));
            };
            if last > values.len() - 1 - inner || values[first] >= min || values[last] <= max
            {
                return Err(Error::Geometry("NF2FF 폐곡면은 기판과 흡수층 사이의 공기 격자에 있어야 합니다."));
            }
            start_mm[axis] = values[first];
            stop_mm[axis] = values[last];
            pml_mm[axis] = [values[PML_CELLS],values[values.len() - 1 - PML_CELLS]];
        }
        Ok(Recording {frequency_hz:&request.frequency_hz,
            theta_deg:(0..=180).step_by(request.theta_step_deg).collect(), phi_deg:(0..360).step_by(request.phi_step_deg).collect(),
            physical_mm:self.physical_board_bounds_mm, pml_mm, start_mm, stop_mm, clearance_mm:request.box_clearance_mm})
    }
}

impl Recording<'_>
{
    fn center_m(&self) -> [f64; 3]
    {
        if self.clearance_mm.is_some()
        {
            self.physical_mm.map(|[lo,hi]| (lo + hi) * 0.0005)
        }
        else
        {
            std::array::from_fn(|axis| (self.start_mm[axis] + self.stop_mm[axis]) * 0.0005)
        }
    }

    pub(super) fn report(&self) -> Value
    {
        let mut value = json!({"schema":"rfad.nf2ff-recording/0.1","name":NAME,"start_mm":self.start_mm,"stop_mm":self.stop_mm,
            "center_m":self.center_m(),"radius_m":1.,"frequency_hz":self.frequency_hz,"theta_deg":self.theta_deg,"phi_deg":self.phi_deg,
            "pml_separation_cells":PML_SEPARATION,"surrounding_medium":"vacuum","field_recording":"frequency_domain","physics_validated":false});
        if let Some(clearance) = self.clearance_mm
        {
            let board: [[f64; 2]; 3] = std::array::from_fn(|axis|
                [self.physical_mm[axis][0] - self.start_mm[axis], self.stop_mm[axis] - self.physical_mm[axis][1]]);
            let pml: [[f64; 2]; 3] = std::array::from_fn(|axis|
                [self.start_mm[axis] - self.pml_mm[axis][0], self.pml_mm[axis][1] - self.stop_mm[axis]]);
            value["box_clearance_request_mm"] = json!(clearance);
            value["phase_center_policy"] = json!("physical_board_center");
            value["actual_clearance_mm"] = json!(board);
            value["pml_clearance_mm"] = json!(pml);
        }
        value
    }

    /// @brief 봉인된 각도와 위상 중심 및 여섯 면 파일에서 원거리장 변환 입력을 만든다.
    pub(super) fn transform_xml(&self) -> String
    {
        transform_xml(NAME, self.frequency_hz, &self.theta_deg, &self.phi_deg, self.center_m())
    }

    /// @brief 확인한 폐곡면의 여섯 면에 전계와 자계 기록을 추가한다.
    pub(super) fn write_xml(&self, xml: &mut String)
    {
        write_surface_xml(xml, NAME, self.frequency_hz, self.start_mm, self.stop_mm);
    }
}

/// @brief 지정한 폐곡면과 각도 표본의 공식 nf2ff 실행 입력을 만든다.
pub(super) fn transform_xml(name: &str, frequency_hz: &[f64], theta_deg: &[usize], phi_deg: &[usize],
    center_m: [f64; 3]) -> String
{
    let angles = |values: &[usize]| comma(&values.iter().map(|angle| (*angle as f64).to_radians()).collect::<Vec<_>>());
    let mut xml = format!("<nf2ff Outfile=\"{name}.h5\" freq=\"{}\" Radius=\"1\" Center=\"{}\" LegacyHDF5=\"0\">\n",
        comma(frequency_hz), comma(&center_m));
    let _ = writeln!(xml, "<theta>{}</theta>\n<phi>{}</phi>", angles(theta_deg), angles(phi_deg));
    for face in 0..6
    {
        let _ = writeln!(xml, "<Planes E_Field=\"{name}_E_{face}.h5\" H_Field=\"{name}_H_{face}.h5\"/>");
    }
    xml.push_str("</nf2ff>\n");
    xml
}

/// @brief 직육면체 여섯 면에 주파수 영역 전계와 자계를 보간해 기록한다.
pub(super) fn write_surface_xml(xml: &mut String, name: &str, frequency_hz: &[f64], start_mm: [f64; 3],
    stop_mm: [f64; 3])
{
    let boxes: [_; 6] = std::array::from_fn(|face|
    {
        let axis = face / 2;
        let (mut start, mut stop) = (start_mm, stop_mm);
        if face % 2 == 0
        {
            stop[axis] = start[axis];
        }
        else
        {
            start[axis] = stop[axis];
        }
        [start, stop]
    });
    for (field, dump_type) in [("E", 10), ("H", 11)]
    {
        write_dump(xml, &format!("{name}_{field}"), dump_type, 1, frequency_hz, boxes);
    }
}

fn rounded(value: f64) -> f64
{
    (value * 1e12).round_ties_even() / 1e12
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn surface_encloses_board_and_reserves_two_pml_cells()
    {
        let mesh = [0,1,2].map(|_| (-20..=20).map(f64::from).collect());
        let input = Input {
            request:Request {frequency_hz:vec![2.5e9], theta_step_deg:30, phi_step_deg:30, box_clearance_mm:Some(2.)},
            physical_board_bounds_mm:[[-3.,4.],[-2.,3.],[-0.035,1.035]],
        };
        let surface = input.resolve(&mesh, [Boundary::Pml8;6], [2e9,4e9]).unwrap();
        assert_eq!(surface.start_mm, [-5.,-4.,-3.]);
        assert_eq!(surface.stop_mm, [6.,5.,4.]);
        assert_eq!(surface.report()["phase_center_policy"], "physical_board_center");
        let mut xml = String::new();
        surface.write_xml(&mut xml);
        assert_eq!(xml.matches("<Box ").count(), 12);
        assert!(matches!(input.resolve(&mesh, [Boundary::Mur;6], [2e9,4e9]), Err(Error::Unsupported(_))));
    }
}
