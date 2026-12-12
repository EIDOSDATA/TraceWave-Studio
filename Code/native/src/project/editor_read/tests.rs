//! @brief 급전 편집·판정 시험용 원본에 공통 반환 단자와 독립 신호 단자를 배치한다.

mod ports;
mod terminals;

use serde_json::{Value, json};
use uuid::Uuid;

const RETURN: Uuid = Uuid::from_u128(3);
const FIRST: Uuid = Uuid::from_u128(4);
const SECOND: Uuid = Uuid::from_u128(5);
const MATERIAL: Uuid = Uuid::from_u128(6);
const P1: Uuid = Uuid::from_u128(31);
const P2: Uuid = Uuid::from_u128(32);

/// @brief 표시 단위를 바꾸어도 비교할 수 있도록 원본 수량은 SI로 기록한다.
fn quantity(value: f64, dimension: &str, unit: &str) -> Value
{
    json!({"value_si":value,"dimension":dimension,"display_unit":unit,
        "status":"user_entered","source_refs":["급전 대조 원본"]})
}

/// @brief 재료와 포트의 주파수 입력을 같은 차원으로 구성한다.
fn band(lower: f64, upper: f64) -> Value
{
    json!({"min":quantity(lower, "frequency", "GHz"),"max":quantity(upper, "frequency", "GHz")})
}

/// @brief 프로젝트의 과거 S11 등록 자료를 유지한 채 세 도체의 네트와 재료를 지정한다.
fn conductors() -> Value
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    let mut nets = Vec::new();
    let mut geometry = Vec::new();
    for (id, net, name, y) in [(RETURN, 11, "반환", 0.002), (FIRST, 12, "신호 1", 0.004), (SECOND, 13, "신호 2", 0.006)]
    {
        let net = Uuid::from_u128(net);
        nets.push(json!({"id":net,"name":name}));
        let mut line = document["geometry"][0].clone();
        line["id"] = json!(id);
        line["name"] = json!(name);
        line["net_id"] = json!(net);
        line["start"][1]["value_si"] = json!(y);
        line["end"][1]["value_si"] = json!(y);
        geometry.push(line);
    }
    document["nets"] = json!(nets);
    document["geometry"] = json!(geometry);
    document["stackup"][0]["z_min"] = quantity(0.0, "length", "mm");
    document["stackup"][0]["thickness"] = quantity(0.000035, "length", "um");
    document["stackup"][0]["material_id"] = json!(MATERIAL);
    document["materials"] = json!([{"id":MATERIAL,"name":"도체 재료","model":"isotropic_constant",
        "conductivity":quantity(5.8e7, "conductivity", "S/m"),"epsilon_r":quantity(1.0, "dimensionless", "1"),
        "tan_delta":quantity(0.0, "dimensionless", "1"),"validity_hz":band(1e9, 4e9),
        "source_refs":["재료 유효 대역"],"assumptions":[]}]);
    document
}

/// @brief 두 입력의 유효 대역과 저항이 서로 다른 저장본을 만든다.
fn two_ports() -> Value
{
    let mut document = conductors();
    let point = |y: f64| [quantity(0.002, "length", "mm"), quantity(y, "length", "mm"), quantity(0.0, "length", "mm")];
    let port = |id: Uuid, name: &str, signal: Uuid, y: f64, resistance: f64, frequency: Value|
    {
        json!({"id":id,"name":name,"kind":"lumped","positive_geometry_id":signal,"reference_geometry_id":RETURN,
            "resistance":quantity(resistance, "impedance", "ohm"),"reference_plane":"도체 접면",
            "polarity":1,"direction":[0.0,0.0,1.0],"validity_hz":frequency,
            "excitation_box":{"start":point(0.002),"stop":point(y)}})
    };
    document["ports"] = json!([
        port(P1, "P1", FIRST, 0.004, 50.0, band(1e9, 4e9)),
        port(P2, "P2", SECOND, 0.006, 75.0, band(0.5e9, 5e9))
    ]);
    document
}
