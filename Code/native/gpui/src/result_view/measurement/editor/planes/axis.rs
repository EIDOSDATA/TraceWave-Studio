//! @brief 자료의 포트 순서로만 대조하며 현재 급전과 교정 기록을 서로 덮어쓰지 않는다.

use super::array;
use serde_json::Value;

/// @brief 자료와 같은 ID인 설계 급전만 찾아 파일 임피던스와 설계 저항을 구분한다.
pub(super) fn design_feed(document: &Value, id: &Value) -> Option<String>
{
    let key = id.as_str().filter(|key| !key.trim().is_empty())?;
    let port = array(&document["ports"]).iter().find(|port| port["id"] == *id)?;
    let name = port["name"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or(key);
    Some(match port["resistance"]["value_si"].as_f64()
    {
        Some(ohms) => format!("{name} (설계 {ohms} Ω)"),
        None => name.to_owned(),
    })
}

/// @brief 현재 편집 개정에서 동일 식별자의 급전만 찾는다. 이름·순번을 대응 근거로 쓰지 않는다.
pub(super) fn feed(document: &Value, id: &Value) -> String
{
    let Some(key) = id.as_str().filter(|value| !value.trim().is_empty()) else
    {
        return "자료 포트 ID 미정 · 현재 급전 대조 불가".to_owned();
    };
    let Some(port) = array(&document["ports"]).iter().find(|port| port["id"] == *id) else
    {
        return format!("자료 포트 ID {key} · 현재 급전과 ID 일치 없음");
    };
    let name = port["name"].as_str().unwrap_or("이름 미정");
    let plane = port["reference_plane"].as_str().filter(|text| !text.trim().is_empty()).unwrap_or("미정");
    format!("현재 급전 {name} · 설계 기준면 {plane} · ID {key}")
}

/// @brief 실제 기록의 교정 순서와 원래 문자열은 그대로 두고 같은 자료 포트의 면을 조회한다.
pub(super) fn plane<'a>(planes: &'a [Value], id: &Value) -> Option<&'a str>
{
    planes.iter().find(|item| item["port_id"] == *id)
        .and_then(|item| item["reference_plane"].as_str()).filter(|name| !name.trim().is_empty())
}

/// @brief 기준면 문자열의 대조는 물리적 등가성이나 교정의 합격을 의미하지 않는다.
pub(super) fn comparison(source: Option<&str>, calibrated: Option<&str>) -> &'static str
{
    match (source, calibrated)
    {
        (Some(left), Some(right)) if left == right => "기준면 표기 일치",
        (Some(_), Some(_)) => "기준면 표기 다름",
        _ => "기준면 대조 보류",
    }
}

#[cfg(test)]
mod tests
{
    use super::{comparison, design_feed, feed, plane};
    use serde_json::json;

    /// @brief 순번이 바뀐 설계와 미정 저항에 파일 임피던스를 끼워 넣지 않는다.
    #[test]
    fn feed_name_and_resistance_follow_the_saved_identifier()
    {
        let design = json!({"ports":[
            {"id":"b","name":"P1"},
            {"id":"a","name":"P2","resistance":{"value_si":50.0}}
        ]});
        assert_eq!(design_feed(&design, &json!("a")).as_deref(), Some("P2 (설계 50 Ω)"));
        assert_eq!(design_feed(&design, &json!("b")).as_deref(), Some("P1"));
        assert_eq!(design_feed(&design, &json!("P1")), None);
    }

    /// @brief 급전 목록과 교정 면 목록의 순서가 다르더라도 UUID 순서와 원문 공백을 보존한다.
    #[test]
    fn calibration_axis_uses_ids_without_positional_fallback()
    {
        let a = "00000000-0000-0000-0000-000000000001";
        let b = "00000000-0000-0000-0000-000000000002";
        let document = json!({"ports":[
            {"id":b,"name":"P1","reference_plane":"설계 2"},
            {"id":a,"name":"P2","reference_plane":"설계 1"}
        ]});
        let planes = [json!({"port_id":b,"reference_plane":"교정 2"}),
            json!({"port_id":a,"reference_plane":"교정 1 "})];
        assert_eq!(feed(&document, &json!(a)), format!("현재 급전 P2 · 설계 기준면 설계 1 · ID {a}"));
        assert_eq!(feed(&document, &json!(b)), format!("현재 급전 P1 · 설계 기준면 설계 2 · ID {b}"));
        let unknown = json!("00000000-0000-0000-0000-000000000003");
        assert!(feed(&document, &unknown).contains("ID 일치 없음"));
        assert_eq!(plane(&planes, &unknown), None);
        assert_eq!(plane(&planes, &json!(a)), Some("교정 1 "));
        assert_eq!(comparison(Some("교정 1"), plane(&planes, &json!(a))), "기준면 표기 다름");
        assert_eq!(comparison(Some("교정 2"), plane(&planes, &json!(b))), "기준면 표기 일치");
        assert_eq!(comparison(None, plane(&planes, &json!(a))), "기준면 대조 보류");
        assert_eq!(comparison(Some("교정 2"), None), "기준면 대조 보류");
    }
}
