//! @brief 방사와 내부 필드의 주파수 목록은 독립적으로 검증하고 정확히 일치하는 값만 공유한다.

use super::{InstallationComparison, Value, array};

pub(super) fn radiation(report: &InstallationComparison, index: usize) -> Option<f64>
{
    let row = report.common.get(index)?[0];
    report.observations[0]["rows"][row]["frequency_hz"].as_f64()
}

fn recorded(view: &Value) -> impl Iterator<Item = (&Value, f64)>
{
    array(&view["monitors"]).iter().filter_map(|monitor|
    {
        let [value] = array(&monitor["frequency_hz"]) else
        {
            return None;
        };
        let hz = value.as_f64().filter(|hz| hz.is_finite() && *hz > 0.)?;
        Some((monitor, hz))
    })
}

/// @brief 공통 방사 주파수에서는 한쪽 필드가 미기록이어도 두 실행의 상태를 함께 보여 준다.
pub(super) fn frequencies(report: &InstallationComparison, pair: &[Value; 2]) -> Vec<f64>
{
    let mut list = (0..report.common.len()).filter_map(|i| radiation(report, i)).collect::<Vec<_>>();
    for (_, hz) in recorded(&pair[0])
    {
        if recorded(&pair[1]).any(|(_, other)| hz == other)
        {
            list.push(hz);
        }
    }
    list.sort_by(f64::total_cmp);
    list.dedup();
    list
}

pub(super) fn component<'a>(view: &'a Value, frequency: f64, label: &str) -> Option<&'a Value>
{
    recorded(view).find_map(|(monitor, hz)|
    {
        (hz == frequency && array(&monitor["components"]).iter().any(|item| item["label"] == label))
            .then_some(monitor)
    })
}

/// @brief 기록 자체가 없는 상태와 선택한 주파수에만 없는 상태를 구분한다.
pub(super) fn other_frequency(view: &Value, id: &str) -> Option<f64>
{
    recorded(view).find_map(|(monitor, hz)| (monitor["monitor_id"] == id).then_some(hz))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 1 Hz 차이, 한쪽 성분 누락, 두 모니터의 같은 주파수와 내부 필드 전용 실행을 구별한다.
    #[test]
    fn keeps_exact_common_frequencies_and_never_borrows_the_other_component()
    {
        let monitor = |hz: f64, label: &str| json!({"frequency_hz":[hz],"components":[{"label":label}]});
        let a = json!({"monitors":[monitor(2.5e9,"Ex"),monitor(2.5e9,"Hx"),monitor(2.8e9,"Ex")]});
        let b = json!({"monitors":[monitor(2.5e9,"Ex"),monitor(2.8e9+1.,"Ex")]});
        let mut report = InstallationComparison
        {
            inputs: [Value::Null, Value::Null],
            observations: [json!({"rows":[{"frequency_hz":2.8e9}]}), Value::Null],
            common: vec![[0, 0]],
            same_coordinates: None,
        };
        assert!(component(&a, 2.5e9, "Hx").is_some());
        assert!(component(&a, 2.8e9, "Hx").is_none());
        assert!(component(&b, 2.8e9, "Ex").is_none());
        let pair = [a, b];
        assert_eq!(frequencies(&report, &pair), [2.5e9, 2.8e9]);
        report.common.clear();
        assert_eq!(frequencies(&report, &pair), [2.5e9]);
    }
}
