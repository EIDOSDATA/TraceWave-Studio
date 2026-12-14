//! @brief 완료 해석 두 건의 설치 입력과 정확히 같은 주파수의 기록 표본을 연결한다.

use super::{Error, Project, Result, Value};
use std::collections::BTreeMap;

mod cuts;
mod fields;
mod targets;

/// @brief 고정 원본 순서대로 보관한 설계 조건과 관측 자료다.
/// @details 공통 주파수는 각 원본의 행 번호를 가리킨다. 방사 좌표가 다르면 패턴을 중첩하지 않는다.
pub struct InstallationComparison
{
    pub inputs: [Value; 2],
    pub observations: [Value; 2],
    pub common: Vec<[usize; 2]>,
    pub same_coordinates: Option<bool>,
}

impl Project
{
    /// @brief 화면에서 고정한 각 실행의 개정과 봉인을 검증한 뒤 읽기 전용 비교를 구성한다.
    pub fn compare_installation(&self, originals: &[Value; 2]) -> Result<InstallationComparison>
    {
        let read = |detail: &Value| -> Result<(Value, Value)>
        {
            let source = &detail["source"];
            let pin = &detail["pin"];
            if source["kind"] != "solver"
            {
                return Err(Error::Unsupported("설치 비교에는 완료 해석 두 건이 필요합니다."));
            }
            let inputs = self.installation_inputs(source, pin)?;
            let observations = self.installation_observations(source, pin)?;
            if [&inputs, &observations].iter().any(|data| data["source"] != *source || data["pin"] != *pin)
            {
                return Err(Error::Integrity("실행 원본과 방사 관측의 고정 식별자가 다릅니다."));
            }
            Ok((inputs, observations))
        };
        let (left, a) = read(&originals[0])?;
        let (right, b) = read(&originals[1])?;
        let common = common_rows(&a, &b)?;
        let same_coordinates = coordinates(&a, &b);
        Ok(InstallationComparison { inputs: [left, right], observations: [a, b], common, same_coordinates })
    }
}

/// @brief 양수인 기록 주파수의 비트가 완전히 같은 행만 연결하며 가장 가까운 표본을 대신 쓰지 않는다.
fn common_rows(a: &Value, b: &Value) -> Result<Vec<[usize; 2]>>
{
    let frequencies = |source: &Value| -> Result<BTreeMap<u64, usize>>
    {
        let rows = source["rows"].as_array().ok_or(Error::Integrity("방사 관측 표가 없습니다."))?;
        let mut indices = BTreeMap::new();
        for (index, row) in rows.iter().enumerate()
        {
            let hz = row["frequency_hz"].as_f64().filter(|hz| hz.is_finite() && *hz > 0.)
                .ok_or(Error::Integrity("방사 기록 주파수가 올바르지 않습니다."))?;
            if indices.insert(hz.to_bits(), index).is_some()
            {
                return Err(Error::Integrity("같은 방사 주파수가 두 번 기록됐습니다."));
            }
        }
        Ok(indices)
    };
    let left = frequencies(a)?;
    let right = frequencies(b)?;
    Ok(left.into_iter().filter_map(|(hz, i)| right.get(&hz).map(|&j| [i, j])).collect())
}

/// @brief 두 원점과 반경, 실제 각도 배열을 순서대로 확인한다. 자료가 없으면 일치 여부를 보류한다.
fn coordinates(a: &Value, b: &Value) -> Option<bool>
{
    for data in [a, b]
    {
        if data["center_m"].as_array()?.len() != 3 || data["radius_m"].as_f64()? <= 0.
            || data["theta_deg"].as_array()?.is_empty() || data["phi_deg"].as_array()?.is_empty()
        {
            return None;
        }
    }
    let mut equal = a["radius_m"].as_f64()? == b["radius_m"].as_f64()?;
    for key in ["center_m", "theta_deg", "phi_deg"]
    {
        let left = a[key].as_array()?;
        let right = b[key].as_array()?;
        equal &= left.len() == right.len();
        for (first, second) in left.iter().zip(right)
        {
            equal &= first.as_f64()? == second.as_f64()?;
        }
    }
    Some(equal)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 주파수가 1 Hz만 달라도 제외하며 주파수 순서가 다른 두 기록은 실제 행 번호로 연결한다.
    #[test]
    fn uses_exact_shared_samples_and_rejects_duplicate_frequencies()
    {
        let left = json!({"rows":[{"frequency_hz":2.8e9},{"frequency_hz":2.5e9}]});
        let mut right = json!({"rows":[{"frequency_hz":2.5e9},{"frequency_hz":2800000001.0}]});
        assert_eq!(common_rows(&left, &right).unwrap(), [[1, 0]]);
        right["rows"][1]["frequency_hz"] = json!(2.8e9);
        assert_eq!(common_rows(&left, &right).unwrap(), [[1, 0], [0, 1]]);
        right["rows"][1]["frequency_hz"] = json!(2.5e9);
        assert!(common_rows(&left, &right).is_err());
        assert!(common_rows(&left, &json!({"rows":[]})).unwrap().is_empty());
    }

    /// @brief 수치가 없는 두 기록은 미정이며 중심 1 mm와 같은 개수의 다른 각도도 구분한다.
    #[test]
    fn compares_physical_origin_radius_and_each_angle()
    {
        let data = json!({"center_m":[0.,0.,0.],"radius_m":1.,"theta_deg":[0,30,60],"phi_deg":[0,90]});
        let mut alternate = data.clone();
        alternate["center_m"][0] = json!(0);
        assert_eq!(coordinates(&data, &alternate), Some(true));
        assert_eq!(coordinates(&Value::Null, &Value::Null), None);
        for (key, value) in [("/center_m/1",0.001),("/radius_m",2.),("/theta_deg/1",31.),("/phi_deg/1",89.)]
        {
            let mut other = data.clone();
            *other.pointer_mut(key).unwrap() = json!(value);
            assert_eq!(coordinates(&data, &other), Some(false));
        }
    }
}
