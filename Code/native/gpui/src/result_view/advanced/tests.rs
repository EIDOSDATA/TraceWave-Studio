//! @brief 고급 분석의 원본 대조와 등록 자료 복귀, 설명 선택의 경계를 검사한다.

use super::{conditions::{linked, matches_detail}, navigation::same_calculation, support::{ANALYSES, toggle}, validation_state};
use serde_json::{Value, json};

/// @brief 동일 계산의 단일 포트 자료를 서로 다른 조회 개정과 봉인으로 구성한다.
fn records() -> (Value, Value)
{
    let mut library = json!({
        "source":{"kind":"network","revision_id":"lookup","dataset_id":"registered","snapshot_id":null},
        "pin":{"identity_hash":"record","dataset_sha256":"first"},
        "source_document_role":"library_anchor","lookup_revision":"lookup","current_revision":"lookup",
        "input_revision":"input","input_snapshot":"fixed","run_id":"run",
        "parameter_kind":"S","sample_count":5,"invalid_value_count":0,
        "port_ids":["P1"],"reference_planes":["x=5.0 mm"],"z0_ohm":[[50.,0.]],"z0_frequency_dependent":false,
        "views":{"network":true,"smith":true,"radiation":false,"field":false}
    });
    let mut calculation = library.clone();
    calculation["source"] = json!({"kind":"solver","artifact_id":"run"});
    calculation["pin"] = json!({"identity_hash":"simulation","dataset_sha256":"second"});
    calculation["source_document_role"] = json!("calculation_snapshot");
    calculation["lookup_revision"] = json!("input");
    calculation["views"]["radiation"] = json!(true);
    library["input_matches_current"] = json!(false);
    (library, calculation)
}

/// @brief 화면에 고정한 결과 설명을 코어의 별도 조건 보고서와 대조한다.
fn description(report: &Value) -> Value
{
    let mut descriptor = report.clone();
    descriptor["source_snapshot"] = json!({"revision_id":report["input_revision"],"snapshot_id":report["input_snapshot"]});
    json!({"source":report["source"],"pin":report["pin"],"source_document_role":report["source_document_role"],
        "source_revision":{"id":report["lookup_revision"]},"descriptor":descriptor,"available_views":report["views"]})
}

/// @brief 등록 개정이 현재 개정이어도 실행 당시의 입력과 스냅샷으로 같은 계산을 찾는다.
#[test]
fn matches_original_in_both_directions()
{
    let (library, calculation) = records();
    assert!(linked(&library));
    assert!(!linked(&calculation));
    assert_ne!(library["lookup_revision"], library["input_revision"]);
    assert!(same_calculation(&library, &calculation));
    assert!(same_calculation(&calculation, &library));
    assert!(!same_calculation(&library, &library));
    assert!(matches_detail(&description(&library), &library));
    assert!(matches_detail(&description(&calculation), &calculation));
}

/// @brief 자료 ID와 각 해시, 조회 개정 또는 선택 기준면이 달라지면 이전 조건을 버린다.
#[test]
fn rejects_a_different_selection_or_pin()
{
    let (library, calculation) = records();
    let detail = description(&library);
    assert!(!matches_detail(&detail, &calculation));
    for key in ["/source/dataset_id", "/pin/identity_hash", "/pin/dataset_sha256", "/lookup_revision",
        "/input_revision", "/input_snapshot", "/reference_planes/0"]
    {
        let mut changed = library.clone();
        *changed.pointer_mut(key).unwrap() = json!("different");
        assert!(!matches_detail(&detail, &changed));
    }
    assert!(!matches_detail(&Value::Null, &library));
}

/// @brief 실행에만 있는 방사·필드 표본을 등록 자료에서 제공한다고 표시하지 않는다.
#[test]
fn never_borrows_solver_views_for_a_network()
{
    let (registered, _) = records();
    for key in ["radiation", "field"]
    {
        let mut invalid = registered.clone();
        invalid["views"][key] = json!(true);
        assert!(!matches_detail(&description(&invalid), &invalid));
    }
}

/// @brief 실행 번호가 같더라도 포트·입력·스냅샷이 다르면 이동을 거절한다.
#[test]
fn rejects_changed_origin_and_port_conditions()
{
    let (library, calculation) = records();
    for key in ["run_id", "input_revision", "input_snapshot", "port_ids", "z0_ohm", "sample_count"]
    {
        let mut changed = calculation.clone();
        changed[key] = Value::Null;
        assert!(!same_calculation(&library, &changed));
    }
    let mut imported = library;
    imported["run_id"] = Value::Null;
    assert!(!linked(&imported));
}

/// @brief 설명을 하나씩 펼치고 같은 행으로 닫으며 잘못된 초점 순번을 만들지 않는다.
#[test]
fn opens_one_explanation_at_a_time()
{
    assert_eq!(ANALYSES.len(), 5);
    assert_eq!(toggle(None, 0), Some(0));
    assert_eq!(toggle(Some(0), 4), Some(4));
    assert_eq!(toggle(Some(4), 4), None);
    assert_eq!(toggle(None, ANALYSES.len()), None);
    assert_eq!(validation_state(&json!("not_established")), "미확립");
    assert_eq!(validation_state(&json!("unknown")), "미정");
}
