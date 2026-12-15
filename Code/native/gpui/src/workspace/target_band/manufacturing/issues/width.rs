//! @brief 모든 폭 검사를 통과한 경우 한계에 가장 가까운 도체와 비교 수치를 함께 보여 준다.

use super::{Value, rows};

/// @brief 검사 범위에서 통과한 폭 수치가 빠짐없이 있을 때만 최소값을 표시한다.
pub(super) fn narrowest(report: &Value, passed: u64) -> Option<(&Value, &str)>
{
    if report["checks_truncated"] == true || passed == 0
    {
        return None;
    }
    let mut selected = None;
    let mut minimum = f64::INFINITY;
    let mut count = 0;
    for row in rows(&report["checks"]).iter().filter(|row| row["rule"] == "minimum_width")
    {
        if row["status"] == "not_applicable"
        {
            continue;
        }
        if row["status"] != "passed" || row["unit"] != "mm"
        {
            return None;
        }
        let measured = row["measured"].as_f64()?;
        count += 1;
        if measured < minimum
        {
            minimum = measured;
            selected = Some(row);
        }
    }
    if count != passed
    {
        return None;
    }
    let row = selected?;
    let id = row["object_ids"][0].as_str()?;
    let name = report["conductor_labels"][id].as_str().filter(|name| !name.is_empty()).unwrap_or(id);
    Some((row, name))
}

#[cfg(test)]
mod tests
{
    use super::narrowest;
    use serde_json::json;

    /// @brief 첫 행이 더 넓어도 한계와 같은 도체를 표시하고 원래 행과 목록 순서를 보존한다.
    #[test]
    fn closest_passed_width_keeps_the_recorded_conductor()
    {
        let report = json!({
            "conductor_labels":{"b":"신호선"},
            "checks":[
                {"rule":"minimum_width","status":"passed","measured":1.0,"unit":"mm","object_ids":["a"]},
                {"rule":"minimum_clearance","status":"failed","measured":0.0,"unit":"mm"},
                {"rule":"minimum_width","status":"passed","measured":0.125,"limit":0.125,"unit":"mm","object_ids":["b"]}
            ]
        });
        let (selected, name) = narrowest(&report, 2).unwrap();
        assert_eq!(selected, &report["checks"][2]);
        assert_eq!(name, "신호선");
        assert!(narrowest(&report, 3).is_none());
    }

    /// @brief 폭 검사 원문이 잘렸거나 단위와 측정값이 맞지 않으면 최소 폭으로 단정하지 않는다.
    #[test]
    fn incomplete_width_checks_do_not_claim_a_minimum()
    {
        let mut report = json!({"checks":[
            {"rule":"minimum_width","status":"passed","measured":1.0,"unit":"mm","object_ids":["a"]}
        ]});
        assert_eq!(narrowest(&report, 1).unwrap().1, "a");
        report["checks_truncated"] = json!(true);
        assert!(narrowest(&report, 1).is_none());
        report["checks_truncated"] = json!(false);
        report["checks"][0]["unit"] = json!("um");
        assert!(narrowest(&report, 1).is_none());
        report["checks"][0]["unit"] = json!("mm");
        report["checks"][0]["measured"] = json!(null);
        assert!(narrowest(&report, 1).is_none());
    }
}
