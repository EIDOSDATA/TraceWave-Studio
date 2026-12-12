//! @brief 이름 변경의 객체별 식별자와 참조가 얽힌 고정 설계 사본을 구성한다.

use super::{Uuid, Value, View, json};

pub(super) const BOARD: Uuid = Uuid::from_u128(1);
pub(super) const LAYER: Uuid = Uuid::from_u128(2);
pub(super) const TRACE: Uuid = Uuid::from_u128(3);
pub(super) const PARAMETER: Uuid = Uuid::from_u128(2701);
pub(super) const NET: Uuid = Uuid::from_u128(2702);
pub(super) const MATERIAL: Uuid = Uuid::from_u128(2703);
pub(super) const RETURN: Uuid = Uuid::from_u128(2704);
pub(super) const PORT: Uuid = Uuid::from_u128(2705);

/// @brief 과거 S11 결과와 원본 출처를 가진 사본을 매번 독립적으로 읽는다.
pub(super) fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 공용 편집기의 미정 수량과 표시 단위를 그대로 사용해 시험 대상을 만든다.
fn record(document: &Value, kind: &str, id: Uuid, name: &str) -> Value
{
    let parts = View::new(document).unwrap().new_record_parts(kind, &id.to_string()).unwrap();
    let mut row = Value::Object(parts.into_iter().map(|(key, value)| (key.to_owned(), value)).collect());
    row["name"] = json!(name);
    row
}

/// @brief 매개변수로 정한 폭과 네트, 재료, 두 도체 단자를 가진 급전을 연결한다.
pub(super) fn connected() -> Value
{
    let mut document = initial();
    let mut width = document["geometry"][0]["width"].clone();
    width["source_refs"] = json!(["원본 선폭"]);
    document["parameters"][PARAMETER.to_string()] = json!({"id":PARAMETER,"name":"선폭","quantity":width});
    document["geometry"][0]["width"] = json!({"parameter_id":PARAMETER});
    let mut reference = document["geometry"][0].clone();
    reference["id"] = json!(RETURN);
    reference["name"] = json!("기준선");
    reference["start"][1]["value_si"] = json!(0.004);
    reference["end"][1]["value_si"] = json!(0.004);
    document["geometry"].as_array_mut().unwrap().push(reference);
    document["nets"] = json!([{"id":NET,"name":"신호"}]);
    document["geometry"][0]["net_id"] = json!(NET);

    let mut material = record(&document, "new_material", MATERIAL, "동박");
    material["source_refs"] = json!(["동박 원본 규격"]);
    document["materials"] = json!([material]);
    document["stackup"][0]["material_id"] = json!(MATERIAL);
    let mut port = record(&document, "new_port", PORT, "입력");
    port["positive_geometry_id"] = json!(TRACE);
    port["reference_geometry_id"] = json!(RETURN);
    document["ports"] = json!([port]);
    document
}
