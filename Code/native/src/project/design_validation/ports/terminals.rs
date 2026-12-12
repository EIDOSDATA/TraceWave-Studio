//! @brief 급전 단자의 EM 포함 누락을 한 포트의 차단 한 건에 연결한다.

use super::{blocking_input, rows};
use serde_json::{Value, json};

/// @brief 선택 급전에만 신호·반환 입력과 실제 제외된 도체의 경로를 보탠다.
/// @param included 현재 검사 범위에 들어온 도체 목록이다.
/// @param selected 데스크톱에서 해당 급전을 직접 검사한 경우에만 참이다.
pub(super) fn missing(document: &Value, included: &[&Value], port: &Value, prefix: &str, selected: bool) -> Option<Value>
{
    let mut fields = ["positive_geometry_id", "reference_geometry_id"].into_iter()
        .filter(|field| !included.iter().any(|row| row["id"] == port[*field])).peekable();
    fields.peek()?;
    let mut diagnostic = blocking_input("E_PORT", prefix, "포트의 두 도체를 EM 모델에 포함해야 합니다.");
    if selected
    {
        let mut paths = vec![prefix.to_owned()];
        let mut ids = Vec::new();
        for field in fields
        {
            paths.push(format!("{prefix}.{field}"));
            let Some(id) = port[field].as_str() else
            {
                continue;
            };
            if rows(&document["geometry"]).iter().any(|row| row["id"] == id && row["include_in_em"] == false)
            {
                ids.push(id);
                paths.push(format!("geometry.{id}.include_in_em"));
            }
        }
        diagnostic["entity_ids"] = json!(ids);
        diagnostic["field_paths"] = json!(paths);
    }
    Some(diagnostic)
}
