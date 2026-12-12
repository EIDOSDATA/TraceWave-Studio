//! @brief 실제 XNC 입력에서 확인한 관통 범위를 편집 후보로 옮길 때의 거절 경계를 확인한다.

use super::super::append;
use crate::project::drawing::pcb_board::cam::input::{read_job_package, read_xnc_package};
use crate::project::pcb_import::adoption::Mapping;
use crate::{Error, Result};
use serde_json::{Value, json};
use uuid::Uuid;

mod recorded;

/// @brief 두 도체층 사이의 유전체는 XNC 층 번호에 포함하지 않는다.
fn board() -> Value
{
    json!({"board":{"id":Uuid::from_u128(1), "frame_id":Uuid::from_u128(2)},
        "stackup":[{"role":"conductor"}, {"role":"dielectric"}, {"role":"conductor"}],
        "pcb":{"holes":[]}})
}

/// @brief 원문이 가리키는 기판에 배치 변경 없이 드릴만 추가해 편집 후보를 확인한다.
fn adopt(document: &Value, records: &[Value]) -> Result<Value>
{
    let input = json!({"board_id":document["board"]["id"], "frame_id":document["board"]["frame_id"],
        "layers":[], "nets":[], "placement":null});
    let mapping = Mapping::parse(document, &input, false)?;
    let mut candidate = document.clone();
    let result = append(document, &mut candidate, &mapping, Uuid::new_v4(), records);
    if result.is_err()
    {
        assert_eq!(candidate, *document);
    }
    result?;
    Ok(candidate)
}

/// @brief 완성 지름과 좌표는 같고 도금·층 속성만 달리한 원문이다.
fn drill(role: &str) -> String
{
    format!("M48\n; #@! TF.FileFunction,{role}\nMETRIC\nT01C0.35\n%\nT01\nG05\nX1.0Y2.0\nM30\n")
}

/// @brief 정상 첫 파일 뒤의 부분 관통 한 건도 전체 적층의 홀로 적용되지 않는다.
#[test]
fn blind_and_buried_drills_never_become_through_holes()
{
    let document = board();
    let valid = read_xnc_package("전체.xnc", drill("NonPlated,1,2,NPTH").as_bytes(), 65536).unwrap();
    for role in ["Plated,1,2,Blind", "Plated,2,3,Buried", "Plated,2,2,PTH", "Plated,1,1,PTH"]
    {
        let blocked = read_xnc_package("부분.xnc", drill(role).as_bytes(), 65536).unwrap();
        let records = [valid["records"][0].clone(), blocked["records"][0].clone()];
        assert!(matches!(adopt(&document, &records), Err(Error::Unsupported(_))), "{role}");
    }
}

/// @brief 도금 역할·층 번호와 제조 Job에 명시한 전체 도체층 수를 독립적으로 검사한다.
#[test]
fn declared_plating_and_layer_counts_must_agree()
{
    let document = board();
    for role in ["NonPlated,1,2,PTH", "Plated,1,2,NPTH", "Plated,1,3,PTH"]
    {
        let package = read_xnc_package("가공.xnc", drill(role).as_bytes(), 65536).unwrap();
        assert!(matches!(adopt(&document, package["records"].as_array().unwrap()), Err(Error::Conflict(_))));
    }
    for role in ["Plated,0,2,PTH", "Plated,2,1,PTH", "Plated,1", "Plated,1,A,PTH"]
    {
        let package = read_xnc_package("가공.xnc", drill(role).as_bytes(), 65536).unwrap();
        assert!(matches!(adopt(&document, package["records"].as_array().unwrap()), Err(Error::Schema(_))));
    }
    let role = "Plated,1,2,PTH";
    let source = drill(role);
    let job = serde_json::to_vec(&json!({"GeneralSpecs":{"LayerNumber":4},
        "FilesAttributes":[{"Path":"drill.xnc", "FileFunction":role}]})).unwrap();
    let package = read_job_package(&[("index.gbrjob", &job), ("drill.xnc", source.as_bytes())], 65536).unwrap();
    assert!(matches!(adopt(&document, package["records"].as_array().unwrap()), Err(Error::Conflict(_))));
}

/// @brief 도금 선언 없는 기존 원문은 미정으로 유지하고 완성 치수를 공구 지름으로 채우지 않는다.
#[test]
fn an_untagged_slot_keeps_its_unknown_manufacturing_values()
{
    let raw = b"M48\nINCH\nT01C0.04\n%\nT01\nX1.0Y2.0G85X1.5\nM30\n";
    let package = read_xnc_package("미정.xnc", raw, 65536).unwrap();
    let candidate = adopt(&board(), package["records"].as_array().unwrap()).unwrap();
    let slot = &candidate["pcb"]["holes"][0];
    assert_eq!(slot["plating"]["state"], "unknown");
    assert_eq!(slot["tool_diameter"]["status"], "missing");
    assert_eq!(slot["plating"]["thickness"]["status"], "missing");
    assert!((slot["shape"]["finished_width"]["value_si"].as_f64().unwrap() - 0.001016).abs() < 1e-14);
    assert!((slot["shape"]["finished_length"]["value_si"].as_f64().unwrap() - 0.013716).abs() < 1e-14);
}
