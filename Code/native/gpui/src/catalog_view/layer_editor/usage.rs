//! @brief 검토를 마친 후보의 키와 기존 층 ID로 다른 층의 연결 위치를 찾는다.

use serde_json::Value;

/// @brief 단면의 행은 초안 순서로 찾고 화면에는 제조사가 기록한 이름을 쓴다.
#[derive(Debug, PartialEq)]
pub(super) struct Usage
{
    pub(super) index: usize,
    pub(super) name: String,
}

impl Usage
{
    /// @brief 편집 중인 층의 기존 대응은 다시 선택할 수 있다. 재료 ID는 비교하지 않는다.
    pub(super) fn other(draft: &Value, mapping: &Value, editing: &str, id: &Value) -> Option<Self>
    {
        let id = id.as_str()?;
        let mapping = mapping.as_object()?;
        draft["layers"].as_array()?.iter().enumerate().find_map(|(index, layer)|
        {
            let key = layer["key"].as_str()?;
            if editing == key || mapping.get(key)?.as_str()? != id
            {
                return None;
            }
            let name = layer["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(key);
            Some(Self { index, name: name.to_owned() })
        })
    }

    /// @brief 다른 층을 자동으로 옮기지 않고 현재 입력에서 고칠 수 있는 두 경로를 안내한다.
    pub(super) fn warning(&self, editing: &str, existing: &str) -> String
    {
        format!("{editing} 중복 연결 · {existing}은 이미 {}에 연결됐습니다. 다른 층이나 새 층을 선택하세요.", self.name)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 표시 이름이 같더라도 키와 ID가 다른 경우만 구별해 원래 검토값을 유지한다.
    #[test]
    fn matching_uses_keys_and_ids_instead_of_labels_or_positions()
    {
        let draft = json!({"layers":[{"key":"dielectric"}, {"key":"bottom","name":"Cu"}, {"key":"top","name":"Cu"}]});
        let map = json!({"bottom":"a","top":"b"});
        assert_eq!(Usage::other(&draft, &map, "top", &json!("a")),
            Some(Usage { index: 1, name: "Cu".to_owned() }));
        assert_eq!(Usage::other(&draft, &map, "top", &json!("b")), None);
        assert_eq!(Usage::other(&draft, &map, "bottom", &json!("a")), None);
        assert_eq!(Usage::other(&draft, &map, "bottom", &json!("c")), None);
    }

    /// @brief 새 층 및 현재 초안에서 없어진 키에는 잘못된 기존 사용처를 붙이지 않는다.
    #[test]
    fn unmapped_or_absent_rows_have_no_owner()
    {
        let draft = json!({"layers":[{"key":"top"}]});
        assert_eq!(Usage::other(&draft, &Value::Null, "top", &json!("a")), None);
        assert_eq!(Usage::other(&draft, &json!({"old":"a"}), "top", &json!("a")), None);
        assert_eq!(Usage::other(&draft, &json!({"top":null}), "other", &Value::Null), None);
    }

    /// @brief 중복 진단은 선택한 층과 기존 연결, 사용자가 취할 수 있는 동작을 명시한다.
    #[test]
    fn guidance_names_both_ends_and_keeps_missing_labels_traceable()
    {
        let draft = json!({"layers":[{"key":"L4","name":""},{"key":"L1"}]});
        let owner = Usage::other(&draft, &json!({"L4":"lower"}), "L1", &json!("lower")).unwrap();
        let message = owner.warning("L1", "하부 도체 (1층)");
        for part in ["L1", "하부 도체 (1층)", "L4", "다른 층", "새 층"]
        {
            assert!(message.contains(part));
        }
    }
}
