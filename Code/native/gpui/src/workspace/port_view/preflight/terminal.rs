//! @brief 급전 공통 경로와 실제 단자 경로를 구분하고 전자기 모델에서 빠진 도체만 연결한다.

use super::{Preflight, rows, uuid};
use serde_json::Value;
use uuid::Uuid;

/// @brief 두 급전이 반환 도체를 공유해도 현재 급전의 정확한 신호·반환 경로를 먼저 쓴다.
pub(super) fn side(row: &Value, id: Uuid) -> Option<usize>
{
    if row["code"] != "E_PORT"
    {
        return None;
    }
    let prefix = format!("ports.{id}.");
    rows(&row["field_paths"]).iter().filter_map(Value::as_str).find_map(|path|
    {
        match path.strip_prefix(&prefix)?
        {
            "positive_geometry_id" => Some(0),
            "reference_geometry_id" => Some(1),
            _ => None,
        }
    })
}

/// @brief 누락 단자나 다른 도체의 경로로 임의의 위치를 만들지 않는다.
pub(super) fn excluded(port: &Value, row: &Value) -> Option<(usize, Uuid)>
{
    let side = side(row, uuid(&port["id"])?)?;
    let terminal = &port["terminals"][side];
    let id = uuid(&terminal["id"])?;
    let path = format!("geometry.{id}.include_in_em");
    let exact = terminal["included_in_em"] == false && terminal["name"].is_string()
        && rows(&row["entity_ids"]).contains(&terminal["id"])
        && rows(&row["field_paths"]).iter().any(|field| field == &path);
    exact.then_some((side, id))
}

impl Preflight
{
    /// @brief 진단을 바꾼 뒤에는 이전 진단의 위치 이동과 초점 복귀를 차단한다.
    pub(in super::super) fn matches_location(&self, port: &Value, revision: Uuid, index: usize, side: usize) -> bool
    {
        let Some(report) = uuid(&port["id"]).and_then(|port| self.reports.get(&port)) else
        {
            return false;
        };
        uuid(&report["revision_id"]) == Some(revision) && report["port_id"] == port["id"]
            && self.selected.unwrap_or(self.offset) == index
            && excluded(port, &report["diagnostics"][index]).is_some_and(|(actual, _)| actual == side)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 급전 공통 경로가 앞서도 반환 진단을 신호 단자나 이웃 급전으로 보내지 않는다.
    #[test]
    fn reference_path_wins_over_port_root_and_shared_conductor()
    {
        let port = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let row = json!({"code":"E_PORT", "field_paths":[format!("ports.{port}"),
            format!("ports.{port}.reference_geometry_id")]});
        assert_eq!(side(&row, port), Some(1));
        assert_eq!(side(&row, other), None);
        assert!(matches!(super::super::input_for(&Value::Null, &row, port),
            Some(super::super::Input::Terminals(1))));
    }

    /// @brief 제외 도체 ID와 필드가 모두 맞을 때만 이동하고, 다른 도체·누락·미지원 진단은 차단한다.
    #[test]
    fn exact_exclusion_requires_present_conductor_and_matching_field()
    {
        let id = Uuid::from_u128(1);
        let signal = Uuid::from_u128(2);
        let mut port = json!({"id":id, "terminals":[{"id":signal, "name":"신호", "included_in_em":false}]});
        let mut row = json!({"code":"E_PORT", "entity_ids":[signal],
            "field_paths":[format!("ports.{id}.positive_geometry_id"), format!("geometry.{signal}.include_in_em")]});
        assert_eq!(excluded(&port, &row), Some((0, signal)));
        row["entity_ids"] = json!([id]);
        assert_eq!(excluded(&port, &row), None);
        row["entity_ids"] = json!([signal]);
        row["code"] = json!("E_UNSUPPORTED");
        assert_eq!(excluded(&port, &row), None);
        row["code"] = json!("E_PORT");
        port["terminals"][0]["name"] = Value::Null;
        assert_eq!(excluded(&port, &row), None);
        port["terminals"][0]["name"] = json!("신호");
        row["field_paths"][1] = json!(format!("geometry.{id}.include_in_em"));
        assert_eq!(excluded(&port, &row), None);
    }
}
