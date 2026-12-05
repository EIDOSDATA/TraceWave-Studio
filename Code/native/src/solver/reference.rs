//! @brief 사용자 설계에 의존하지 않는 고정 PEC 다이폴과 네이티브 준비 입력이다.

use std::{collections::BTreeSet, fmt::Write};

use serde_json::{Value, json};
use uuid::Uuid;

use super::{comma, radiation, xml_box};
use crate::{Error, Result, canonical_hash};

mod plan;
mod result;
mod run;

pub(crate) use plan::{make_plan, prepare_plan, validate_source};
pub(super) use run::execute;

const CASE: &str = "pec-dipole-nf2ff";
pub(crate) const PROFILE: &str = "rfad.openems.reference-benchmark/0.1";
const RECORDING: &str = "reference_nf2ff";
const FREQUENCY_HZ: f64 = 2.4e9;
const BANDWIDTH_HZ: f64 = 0.4e9;
const END_CRITERION: f64 = 1e-5;
const MAX_TIMESTEPS: u32 = 30_000;
const GRIDS_MM: [f64; 3] = [3.0, 2.5, 2.0];
const AXES: [&str; 3] = ["X", "Y", "Z"];
const PML_OUTER_MM: f64 = 90.0;
const PML_INNER_MM: f64 = 74.0;
const NF2FF_FACE_MM: f64 = 60.0;
const METAL_PRIORITY: u8 = 10;
const PORT_PRIORITY: u8 = 20;
const ARM_END_MM: f64 = 30.0;
const GAP_HALF_MM: f64 = 0.5;
const RADIUS_MM: f64 = 1.0;
const Z0_OHM: f64 = 50.0;
const REFERENCE_PLANE: &str = "ideal_lumped_gap_terminals";
const ARMS_MM: [[f64; 2]; 2] = [[-ARM_END_MM, -GAP_HALF_MM], [GAP_HALF_MM, ARM_END_MM]];
const PORT_START_MM: [f64; 3] = [-RADIUS_MM, -RADIUS_MM, -GAP_HALF_MM];
const PORT_STOP_MM: [f64; 3] = [RADIUS_MM, RADIUS_MM, GAP_HALF_MM];

/// @brief 공통 격자, 좌표, 각도, 포트로부터 공개 사례와 실제 XML을 함께 만든다.
struct FixedDipole
{
    grid_mm: f64,
    lines_mm: Vec<f64>,
    theta_deg: Vec<usize>,
    phi_deg: Vec<usize>,
    port_id: Uuid,
}

/// @brief 세 고정 PEC 격자의 계획과 CSXCAD·NF2FF 입력을 읽기 전용으로 검토한다.
pub(crate) fn prepare_reference_dipole(input: &Value) -> Result<Value>
{
    let fields = input.as_object().filter(|obj| obj.len() == 3
        && ["project_id", "case", "grid_mm"].into_iter().all(|name| obj.contains_key(name)))
        .ok_or(Error::Schema("고정 PEC 준비에는 project_id, case, grid_mm 세 필드가 필요합니다."))?;
    let project_id = fields["project_id"].as_str()
        .and_then(|value| Uuid::parse_str(value).ok().filter(|id| id.to_string() == value))
        .ok_or(Error::Schema("고정 PEC 준비에는 정규 프로젝트 UUID가 필요합니다."))?;
    let dipole = FixedDipole::from_settings(project_id, &json!({
        "case": fields["case"], "grid_mm": fields["grid_mm"]
    }))?;
    let fixture = dipole.fixture();
    Ok(json!({
        "profile": PROFILE,
        "fixture": fixture,
        "fixture_hash": canonical_hash(&fixture)?,
        "mesh_statistics": dipole.mesh_statistics(),
        "normalization": FixedDipole::normalization(),
        "openems_xml": dipole.openems_xml(),
        "nf2ff_xml": radiation::transform_xml(RECORDING, &[FREQUENCY_HZ], &dipole.theta_deg, &dipole.phi_deg, [0.0; 3]),
        "consumption": {"project_geometry_consumed": false, "project_materials_consumed": false},
        "fdtd_executed": false,
        "physics_validated": false
    }))
}

/// @brief 캠페인의 검토 해시에 반영할 정확한 고정 입력을 반환한다.
pub(crate) fn reference_fixture(project_id: Uuid, settings: &Value) -> Result<Value>
{
    Ok(FixedDipole::from_settings(project_id, settings)?.fixture())
}

impl FixedDipole
{
    /// @brief 공개 절차의 고정 사례명과 세 격자 값만 계획으로 변환한다.
    fn from_settings(project_id: Uuid, settings: &Value) -> Result<Self>
    {
        let fields = settings.as_object().filter(|fields| fields.len() == 2
            && fields.contains_key("case") && fields.contains_key("grid_mm"))
            .ok_or(Error::Schema("RF 참조 설정은 case와 grid_mm 두 필드가 필요합니다."))?;
        if fields["case"] != CASE
        {
            return Err(Error::Unsupported("이 참조 사례의 형상/급전/독립 기준이 확정되지 않아 실행을 지원하지 않습니다."));
        }
        let grid_mm = fields["grid_mm"].as_f64().filter(|grid| GRIDS_MM.contains(grid))
            .ok_or(Error::Unsupported("PEC 다이폴 참조의 내부 격자는 3, 2.5, 2 mm만 지원합니다."))?;
        Ok(Self::new(project_id, grid_mm))
    }

    /// @brief 반 mm 단위의 정수 집합에서 세 수준의 PML 계면과 중요 좌표를 고정한다.
    fn new(project_id: Uuid, grid_mm: f64) -> Self
    {
        let step = (grid_mm * 2.0) as i32;
        let outer = (PML_OUTER_MM * 2.0) as i32;
        let inner = (PML_INNER_MM * 2.0) as i32;
        let significant = [-NF2FF_FACE_MM, -ARM_END_MM, -RADIUS_MM, -GAP_HALF_MM, 0.0,
            GAP_HALF_MM, RADIUS_MM, ARM_END_MM, NF2FF_FACE_MM].map(|point| (point * 2.0) as i32);
        let points: BTreeSet<_> = (1 - inner..inner).filter(|index| index % step == 0)
            .chain((-outer..=-inner).step_by(4)).chain((inner..=outer).step_by(4))
            .chain(significant).collect();
        Self {
            grid_mm,
            lines_mm: points.into_iter().map(|point| f64::from(point) / 2.0).collect(),
            theta_deg: (0..=180).step_by(5).collect(),
            phi_deg: (0..360).step_by(5).collect(),
            port_id: Uuid::new_v5(&project_id, b"reference:pec-dipole-nf2ff:port1"),
        }
    }

    /// @brief 같은 세 축의 mm 배열을 기존 공개 필드 이름으로 돌려준다.
    fn axes_mm(&self) -> Value
    {
        json!({"x": self.lines_mm, "y": self.lines_mm, "z": self.lines_mm})
    }

    /// @brief 공개 봉인에서 정수로 보관한 PML 및 삽입 격자선의 JSON 표기를 유지한다.
    fn fixture_axes_mm(&self) -> Value
    {
        let lines: Vec<_> = self.lines_mm.iter().map(|&point|
        {
            if point.abs() >= PML_INNER_MM || (point.fract() == 0.0 && point % self.grid_mm != 0.0)
            {
                return json!(point as i32);
            }
            json!(point)
        }).collect();
        json!({"x": lines, "y": lines, "z": lines})
    }

    /// @brief 사용자 기판이나 물성을 소비하지 않는 참조 정의의 전체 JSON을 만든다.
    fn fixture(&self) -> Value
    {
        let separation = self.lines_mm.iter().filter(|&&x| NF2FF_FACE_MM < x && x <= PML_INNER_MM).count();
        let boundary = ["PML_8"; 6];
        let recording_start = [-NF2FF_FACE_MM; 3];
        let recording_stop = [NF2FF_FACE_MM; 3];
        let cylinders = ARMS_MM.map(|[start, stop]| json!({
            "start_mm": [0.0, 0.0, start], "stop_mm": [0.0, 0.0, stop]
        }));
        json!({
            "case_id": "rfad.reference.pec-dipole/0.1", "source": "explicit_reference_case", "reference_case": CASE,
            "native_length_unit": "mm", "delta_unit_m": 0.001,
            "medium": {"kind": "vacuum", "epsilon_r": 1.0, "mu_r": 1.0, "electric_conductivity_s_per_m": 0.0},
            "boundary_conditions": boundary,
            "geometry": {"material": "PEC", "priority": METAL_PRIORITY, "radius_mm": RADIUS_MM, "cylinders": cylinders},
            "port": {"id": self.port_id, "number": 1, "start_mm": PORT_START_MM, "stop_mm": PORT_STOP_MM,
                "axis": "z", "resistance_ohm": Z0_OHM, "excite": 1, "priority": PORT_PRIORITY,
                "reference_plane": REFERENCE_PLANE},
            "mesh": {"interior_grid_mm": self.grid_mm, "lines_mm": self.fixture_axes_mm(),
                "pml_outer_mm": [-PML_OUTER_MM, PML_OUTER_MM], "pml_inner_mm": [-PML_INNER_MM, PML_INNER_MM],
                "pml_cells_per_side": 8, "pml_cell_width_mm": 2.0,
                "method": "fixed_pml_and_critical_lines_union_interior_integer_multiples"},
            "frequency_hz": {"start": FREQUENCY_HZ, "stop": FREQUENCY_HZ, "count": 1},
            "excitation": {"kind": "gaussian", "center_hz": FREQUENCY_HZ, "width_hz": BANDWIDTH_HZ},
            "settings": {"max_timesteps": MAX_TIMESTEPS, "end_criterion": END_CRITERION, "exact_end_criteria": true},
            "num_threads": 2,
            "radiation_recording": {"schema": "rfad.nf2ff-recording/0.1", "name": RECORDING,
                "start_mm": recording_start, "stop_mm": recording_stop, "center_m": [0.0, 0.0, 0.0],
                "radius_m": 1.0, "frequency_hz": [FREQUENCY_HZ], "theta_deg": self.theta_deg, "phi_deg": self.phi_deg,
                "pml_separation_cells": separation, "surrounding_medium": "vacuum",
                "field_recording": "frequency_domain", "physics_validated": false},
            "manufacturing": null,
            "measurement": null
        })
    }

    /// @brief 준비 격자 점과 Yee 구간을 계산하고 해석 실행 상태는 준비로 남긴다.
    fn mesh_statistics(&self) -> Value
    {
        let count = self.lines_mm.len();
        let lines = [count; 3];
        let intervals = [count - 1; 3];
        json!({
            "schema": "rfad.openems-reference-mesh/0.1", "grid_mm": self.grid_mm,
            "native_length_unit": "mm", "delta_unit_m": 0.001, "lines_mm": self.axes_mm(),
            "line_counts": lines, "interval_counts": intervals, "native_grid_points": count.pow(3),
            "yee_interval_cells": (count - 1).pow(3), "pml_cells_per_end": 8,
            "native_preprocessing_executed": false, "fdtd_executed": false
        })
    }

    /// @brief 이상 급전 단자의 기준면, 전류 부호와 펄스 Fourier 단위를 보존한다.
    fn normalization() -> Value
    {
        json!({
            "schema": "rfad.normalization.reference-dipole/0.1",
            "wave_definition": "voltage_wave_real_lumped_resistance",
            "reference_impedance_ohm": Z0_OHM, "reference_plane": REFERENCE_PLANE, "reference_plane_shift_mm": 0.0,
            "start_terminal": "negative_z_PEC_cylinder", "stop_terminal": "positive_z_PEC_cylinder", "polarity": 1,
            "fourier_convention": "exp(-j*2*pi*f*t)", "native_fourier_scale": "2*dt*sum(value*exp(-j*2*pi*f*t))",
            "native_voltage_unit": "V*s", "native_current_unit": "A*s", "vswr_invalid_when_reflection_ge_one": true,
            "radiation_center_unit": "m", "radiation_electric_field_unit": "V*s/m", "radiation_power_unit": "W*s^2",
            "radiation_radius_m": 1.0, "absolute_power_gain_efficiency": "absolute_power_not_evaluated_gain_efficiency_from_nf2ff_ratios"
        })
    }

    /// @brief 공개 RC10의 급전 우선순위와 FDTD 표본화 및 PML 조건으로 직접 CSXCAD XML을 만든다.
    fn openems_xml(&self) -> String
    {
        let mut xml = format!(concat!(
            "<openEMS><FDTD NumberOfTimesteps=\"{}\" endCriteria=\"{}\" OverSampling=\"4\" TimeStepMethod=\"3\">\n",
            "<Excitation Type=\"0\" f0=\"{}\" fc=\"{}\"/>\n",
            "<BoundaryCond xmin=\"PML_8\" xmax=\"PML_8\" ymin=\"PML_8\" ymax=\"PML_8\" zmin=\"PML_8\" zmax=\"PML_8\"/>\n",
            "</FDTD><ContinuousStructure CoordSystem=\"0\"><RectilinearGrid DeltaUnit=\"0.001\" CoordSystem=\"0\">\n"),
            MAX_TIMESTEPS, END_CRITERION, FREQUENCY_HZ, BANDWIDTH_HZ);
        let lines = comma(&self.lines_mm);
        for axis in AXES
        {
            let _ = writeln!(xml, "<{axis}Lines Qty=\"{}\">{lines}</{axis}Lines>", self.lines_mm.len());
        }
        xml.push_str(concat!(
            "</RectilinearGrid><BackgroundMaterial Epsilon=\"1\" Mue=\"1\" Kappa=\"0\" Sigma=\"0\"/>\n",
            "<Properties><Metal Name=\"reference_PEC\"><Primitives>"));
        for [start, stop] in ARMS_MM
        {
            let _ = write!(xml, concat!("<Cylinder Priority=\"{}\" Radius=\"{}\">",
                "<P1 X=\"0\" Y=\"0\" Z=\"{}\"/><P2 X=\"0\" Y=\"0\" Z=\"{}\"/></Cylinder>"),
                METAL_PRIORITY, RADIUS_MM, start, stop);
        }
        xml.push_str("</Primitives></Metal>\n");
        let port = xml_box(PORT_START_MM, PORT_STOP_MM, PORT_PRIORITY);
        let voltage = xml_box([0.0, 0.0, -GAP_HALF_MM], [0.0, 0.0, GAP_HALF_MM], 0);
        let current = xml_box([-RADIUS_MM, -RADIUS_MM, 0.0], [RADIUS_MM, RADIUS_MM, 0.0], 0);
        let _ = writeln!(xml, "<LumpedElement Name=\"port_resist_1\" Direction=\"2\" Caps=\"1\" R=\"{Z0_OHM}\" LEtype=\"0\">{port}</LumpedElement>");
        let _ = writeln!(xml, "<Excitation Name=\"port_excite_1\" Enabled=\"1\" Type=\"0\" Excite=\"0,0,-1\">{port}</Excitation>");
        let _ = writeln!(xml, "<ProbeBox Name=\"port_ut_1\" Type=\"0\" Weight=\"-1\">{voltage}</ProbeBox>");
        let _ = writeln!(xml, "<ProbeBox Name=\"port_it_1\" Type=\"1\" Weight=\"1\" NormDir=\"2\">{current}</ProbeBox>");
        radiation::write_surface_xml(&mut xml, RECORDING, &[FREQUENCY_HZ], [-NF2FF_FACE_MM; 3], [NF2FF_FACE_MM; 3]);
        xml.push_str("</Properties></ContinuousStructure></openEMS>");
        xml
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 세 준비 수준의 고정 계면과 급전, 원거리장 입력, 미실행 상태를 확인한다.
    #[test]
    fn fixed_levels_keep_interfaces_and_critical_coordinates()
    {
        for (grid, points) in [(3.0, 357_911), (2.5, 531_441), (2.0, 857_375)]
        {
            let input = json!({"project_id": "d28c8068-1e61-5234-bd76-1a4d057a5d35", "case": CASE, "grid_mm": grid});
            let result = prepare_reference_dipole(&input).unwrap();
            let lines = result["fixture"]["mesh"]["lines_mm"]["x"].as_array().unwrap();
            assert_eq!(lines[8].as_i64(), Some(-74));
            assert_eq!(lines[lines.len() - 9].as_i64(), Some(74));
            let critical = [-60.0, -30.0, -1.0, -0.5, 0.0, 0.5, 1.0, 30.0, 60.0];
            assert!(critical.into_iter().all(|coordinate| lines.iter().any(|line| line.as_f64() == Some(coordinate))));
            assert_eq!(result["mesh_statistics"]["native_grid_points"], points);
            assert_eq!(result["mesh_statistics"]["native_preprocessing_executed"], false);
            assert_eq!(result["fdtd_executed"], false);
            let xml = roxmltree::Document::parse(result["openems_xml"].as_str().unwrap()).unwrap();
            assert_eq!(xml.descendants().filter(|n| n.has_tag_name("Cylinder")).count(), 2);
            assert_eq!(xml.descendants().find(|n| n.has_tag_name("LumpedElement")).unwrap()
                .descendants().find(|n| n.has_tag_name("Box")).unwrap().attribute("Priority"), Some("20"));
            let xml = roxmltree::Document::parse(result["nf2ff_xml"].as_str().unwrap()).unwrap();
            assert_eq!(xml.root_element().attribute("Outfile"), Some("reference_nf2ff.h5"));
            assert_eq!(xml.descendants().filter(|n| n.has_tag_name("Planes")).count(), 6);
        }
    }

    /// @brief 고정 사례, 세 격자 및 정규 프로젝트 식별자 외의 입력을 거절한다.
    #[test]
    fn unsupported_reference_inputs_are_rejected()
    {
        let mut input = json!({"project_id": "d28c8068-1e61-5234-bd76-1a4d057a5d35", "case": "sheet", "grid_mm": 3});
        assert!(matches!(prepare_reference_dipole(&input), Err(Error::Unsupported(_))));
        input["case"] = json!(CASE);
        input["grid_mm"] = json!(4);
        assert!(matches!(prepare_reference_dipole(&input), Err(Error::Unsupported(_))));
        input["grid_mm"] = json!(2.5);
        input["project_id"] = json!("d28c80681e615234bd761a4d057a5d35");
        assert!(matches!(prepare_reference_dipole(&input), Err(Error::Schema(_))));
    }
}
