//! @brief 고정 입력의 여섯 경계, 단위와 축 좌표가 바뀌는 경우를 검증한다.

use super::*;
use crate::canonical::sha256;
use crate::solver::plans::prepare_native_plan;
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf};

/// @brief 네이티브 모델은 만들지 않고 최소 직교 격자의 XML 판독만 검증한다.
#[test]
fn rejects_modified_rectilinear_grid_and_face()
{
    let xml = concat!(
        r#"<openEMS><FDTD><BoundaryCond xmin="PEC" xmax="MUR" ymin="PML_8" ymax="PML_8" zmin="PML_8" zmax="PMC"/>"#,
        r#"</FDTD><ContinuousStructure CoordSystem="0"><RectilinearGrid DeltaUnit="0.001" CoordSystem="0">"#,
        r#"<XLines Qty="3">-2,1,3</XLines><YLines Qty="3">0,2,3</YLines><ZLines Qty="3">0,1,4</ZLines>"#,
        "</RectilinearGrid></ContinuousStructure></openEMS>"
    );
    let axes = [vec![-2., 1., 3.], vec![0., 2., 3.], vec![0., 1., 4.]];
    let faces = [Boundary::Pec, Boundary::Mur, Boundary::Pml8, Boundary::Pml8, Boundary::Pml8, Boundary::Pmc];
    verify(xml, &axes, faces).unwrap();
    for (needle, replacement) in [
        ("0.001", "1"), ("CoordSystem=\"0\"", "CoordSystem=\"1\""), ("zmax=\"PMC\"", "zmax=\"PEC\""),
        ("Qty=\"3\"", "Qty=\"2\""), ("-2,1,3", "-2,1.0000000001,3"), ("0,2,3", "0,NaN,3"),
        ("0,1,4", "0,1"), ("0,1,4", "0,1,4,5"), ("</XLines>", "</XLines><XLines Qty=\"0\"/>"),
    ]
    {
        let changed = xml.replacen(needle, replacement, 1);
        assert!(matches!(verify(&changed, &axes, faces), Err(Error::Integrity(_))), "{needle}");
    }
}

/// @brief 실제 두 급전의 보존 계획을 다시 투영하고 201개 축 좌표와 여섯 경계를 각 입력과 대조한다.
#[test]
#[ignore = "TRACEWAVE_D20_GRID에 해석-Windows-격자경계-봉인-승인배치 폴더가 필요합니다."]
fn recorded_two_port_coordinates_match_both_inputs()
{
    let root = PathBuf::from(env::var_os("TRACEWAVE_D20_GRID").unwrap())
        .join("Windows 준비/두 포트/projects/두 포트/solver-artifacts");
    let bytes = fs::read(root.join("9e1cdb74-bdce-416b-af2a-a211acaa040b/analysis-plan.json")).unwrap();
    assert_eq!(sha256(&bytes), "dc5950919791507fc7dde3841963e4ef78ff84444a7e9ca28366be2abcbc485b");
    let plan: Value = serde_json::from_slice(&bytes).unwrap();
    let prepared = prepare_native_plan(&plan).unwrap();
    assert_eq!(prepared.mesh_statistics["grid_line_counts"], json!([78, 68, 55]));
    assert_eq!(prepared.mesh_statistics["cells"], 278586);
    assert_eq!(prepared.xml.len(), 2);
    let axes = serde_json::from_value(plan["case"]["native"]["mesh_mm"].clone()).unwrap();
    let faces = serde_json::from_value(plan["model_report"]["boundaries"].clone()).unwrap();
    let folder = root.join("bf97334a-da3e-493b-95cf-a95842566eb7");
    for (index, pin) in [
        "fa473b5017bd1d02f7c19a2d5564f69f09e1e574503cfa045a059afe64664dfb",
        "598febf6a987564cd8527bdc771d4ad51f6d4a6881bd0ddcf279e7f80c09c2f7",
    ].into_iter().enumerate()
    {
        let xml = fs::read_to_string(folder.join(format!("excitation-{}.xml", index + 1))).unwrap();
        assert_eq!(sha256(xml.as_bytes()), pin);
        verify(&xml, &axes, faces).unwrap();
        assert_eq!(prepared.xml[index], xml);
    }
}
