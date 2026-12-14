//! @brief 정확 주파수와 명시 포트 대응으로 봉인된 복소 표본을 비교한다.

use super::*;

#[cfg(test)]
mod tests;

pub struct ComplexComparison
{
    pub channel: [usize; 2],
    pub right_port_order: Vec<usize>,
    pub offset: usize,
    pub limit: usize,
}

/// @brief 같은 축에 올릴 한 기준 주파수와 원본별 크기다.
pub struct ComparisonPoint
{
    pub frequency_hz: f64,
    pub magnitude: [Option<f64>; 2],
}

#[derive(Clone, Copy)]
struct Reason
{
    code: &'static str,
    description: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ComparisonProfile
{
    PinnedResult,
    NetworkLibrary,
}

impl NetworkPage
{
    pub(in crate::project) fn compare(&self, right: &Self, planes: [&Value; 2], query: &ComplexComparison) -> Result<Value>
    {
        self.compare_with_profile(right,planes,query,ComparisonProfile::PinnedResult)
    }

    /// @brief 라이브러리의 공개 계약에서 왼쪽 자료 기준의 직접 복소 차이를 계산한다.
    pub(in crate::project) fn compare_library(&self, right: &Self, planes: [&Value;2], query: &ComplexComparison) -> Result<Value>
    {
        self.compare_with_profile(right,planes,query,ComparisonProfile::NetworkLibrary)
    }

    fn compare_with_profile(&self, right: &Self, planes: [&Value;2], query: &ComplexComparison,
        profile: ComparisonProfile) -> Result<Value>
    {
        let [row, column] = query.channel;
        let left_count = self.port_ids.len();
        if row >= left_count || column >= left_count
        {
            return Err(Error::Schema("비교 채널이 왼쪽 포트 범위를 벗어났습니다."));
        }
        let total = self.frequency_hz.len();
        if query.offset >= total || !(1..=201).contains(&query.limit)
        {
            let message = "비교 표본은 유효한 시작 위치와 1~201개 크기가 필요합니다.";
            return Err(match profile
            {
                ComparisonProfile::PinnedResult => Error::Resource(message),
                ComparisonProfile::NetworkLibrary => Error::Schema(message),
            });
        }
        let order = &query.right_port_order;
        let same_count = left_count == right.port_ids.len();
        let needs_permutation = same_count || profile == ComparisonProfile::NetworkLibrary;
        if needs_permutation && (order.len() != left_count || order.iter().copied().collect::<BTreeSet<_>>().into_iter().ne(0..left_count))
        {
            return Err(Error::Schema("오른쪽 대응은 중복 없는 전체 포트 순서여야 합니다."));
        }
        if !needs_permutation && !order.is_empty()
        {
            return Err(Error::Schema("포트 수가 다른 결과에는 빈 대응 목록이 필요합니다."));
        }
        let mut reasons = Vec::new();
        check(&mut reasons, !same_count, "port_count_mismatch", "포트 수가 다릅니다.");
        check(&mut reasons, self.parameter_kind != right.parameter_kind, "parameter_kind_mismatch", "자료의 S/Z/Y 종류가 다릅니다.");
        check(&mut reasons, self.wave_definition == "unknown" || self.wave_definition != right.wave_definition,
            "wave_definition_unknown_or_mismatch", "파 정의가 미정이거나 다릅니다.");
        check(&mut reasons, self.phasor_convention == "unknown" || self.phasor_convention != right.phasor_convention,
            "phasor_convention_unknown_or_mismatch", "시간/위상 규약이 미정이거나 다릅니다.");
        if same_count
        {
            check(&mut reasons, order.iter().enumerate().any(|(a, &b)| planes[0][a].is_null() || planes[0][a] == "unknown" || planes[0][a] != planes[1][b]),
                "reference_planes_unknown_or_mismatch", "포트 기준면이 미정이거나 다릅니다.");
            check(&mut reasons, order.iter().enumerate().any(|(a, &b)| self.port_modes[a] == "unknown" || self.port_modes[a] != right.port_modes[b]),
                "port_modes_unknown_or_mismatch", "포트 모드가 미정이거나 다릅니다.");
            check(&mut reasons, order.iter().enumerate().any(|(a, &b)| self.current_orientation[a] == "unknown" || self.current_orientation[a] != right.current_orientation[b]),
                "current_orientation_unknown_or_mismatch", "전류 방향이 미정이거나 다릅니다.");
        }
        let end = (query.offset + query.limit).min(total);
        let points: Vec<_> = (query.offset..end).map(|left_index| {
            let frequency = self.frequency_hz[left_index];
            let right_index = right.frequency_hz.binary_search_by(|value| value.partial_cmp(&frequency).expect("유한 주파수 비교")).ok();
            let mut point_reasons = reasons.clone();
            let difference = match right_index
            {
                Some(right_index) if point_reasons.is_empty() =>
                    self.compare_sample(right,[left_index,right_index],query,profile,&mut point_reasons),
                Some(_) => None,
                None =>
                {
                    point_reasons.push(Reason {code:"frequency_missing",description:"오른쪽에 같은 실제 주파수 표본이 없습니다."});
                    None
                }
            };
            let status = if difference.is_some() {"comparable"} else {"not_comparable"};
            let mut point = json!({"frequency_hz":frequency,"left_index":left_index,"right_index":right_index,
                "difference_ri":difference,"status":status,"reasons":point_reasons.iter().map(|reason| reason.code).collect::<Vec<_>>()});
            if profile == ComparisonProfile::PinnedResult
            {
                let detail = if difference.is_some()
                {
                    "같은 실제 주파수에서 비교 - 기준의 차이입니다.".to_owned()
                }
                else
                {
                    point_reasons.iter().map(|reason| reason.description).collect::<Vec<_>>().join(" ")
                };
                point["reason"] = json!(detail);
            }
            point
        }).collect();
        let mut result = json!({"frequency_policy":"exact_only","channel":{"row":row,"column":column},"right_port_order":order,
            "parameter_kind":self.parameter_kind,"unit":self.unit,"points":points,"offset":query.offset,"total":total,
            "next_offset":(end < total).then_some(end),"physics_validated":false});
        if profile == ComparisonProfile::PinnedResult
        {
            result["difference_definition"] = json!("right_minus_left");
            result["math_comparability"] = json!({"status":if reasons.is_empty() {"sample_dependent"} else {"not_comparable"},
                "reasons":reasons.iter().map(|reason| reason.code).collect::<Vec<_>>()});
            result["physical_comparability"] = json!({"status":"not_established","reasons":["independent_physical_evidence_not_assessed"]});
        }
        Ok(result)
    }

    /// @brief 각 원본의 주파수 축을 그대로 두고 한 채널의 크기만 읽는다.
    /// @details 다른 원본의 주파수와 일치하지 않아도 표본을 유지하고 결측 지점은 비워 둔다.
    pub(in crate::project) fn magnitude_curve(&self, [row, column]: [usize; 2]) -> Result<Vec<(f64, Option<f64>)>>
    {
        if row >= self.port_ids.len() || column >= self.port_ids.len()
        {
            return Err(Error::Schema("곡선의 채널이 원본 포트 범위를 벗어났습니다."));
        }
        Ok(self.frequency_hz.iter().enumerate().map(|(index, &frequency)|
        {
            (frequency, self.plot_magnitude(index, row, column))
        }).collect())
    }

    /// @brief S는 dB, Z와 Y는 선형 크기를 사용하고 표시할 수 없는 값에서 선을 끊는다.
    fn plot_magnitude(&self, index: usize, row: usize, column: usize) -> Option<f64>
    {
        let norm = pair_magnitude(self.value(index, row, column)?);
        let value = if self.is_s()
        {
            20.0 * norm.log10()
        }
        else
        {
            norm
        };
        value.is_finite().then_some(value)
    }

    /// @brief 복소 비교에서 승인한 오른쪽 대응만 화면의 두 번째 원본 값에 사용한다.
    pub(in crate::project) fn comparison_trace(&self, right: &Self, page: &Value, query: &ComplexComparison) -> Vec<ComparisonPoint>
    {
        if page["math_comparability"]["status"] == "not_comparable"
        {
            return Vec::new();
        }
        let [row, column] = query.channel;
        let [right_row, right_column] = [query.right_port_order[row], query.right_port_order[column]];
        page["points"].as_array().into_iter().flatten().enumerate().map(|(index, point)|
        {
            let left_index = query.offset + index;
            let left = self.plot_magnitude(left_index, row, column);
            let matched = if point["status"] == "comparable"
            {
                point["right_index"].as_u64().and_then(|index|
                {
                    right.plot_magnitude(index as usize, right_row, right_column)
                })
            }
            else
            {
                None
            };
            ComparisonPoint { frequency_hz:self.frequency_hz[left_index], magnitude:[left, matched] }
        }).collect()
    }

    fn compare_sample(&self, right: &Self, [left_index, right_index]: [usize; 2], query: &ComplexComparison,
        profile: ComparisonProfile, reasons: &mut Vec<Reason>) -> Option<Pair>
    {
        let order = &query.right_port_order;
        let [row, column] = query.channel;
        let known_references = self.z0_ohm.as_ref().zip(right.z0_ohm.as_ref()).filter(|(left, right)| {
            order.iter().enumerate().all(|(a, &b)| left[left_index][a].is_some() && left[left_index][a] == right[right_index][b])
        });
        match known_references
        {
            None => reasons.push(Reason {code:"z0_unknown_or_mismatch",description:"기준 임피던스가 미정이거나 다릅니다."}),
            Some((left, _)) => check(reasons, profile == ComparisonProfile::PinnedResult
                && left[left_index].iter().flatten().any(|[real, imag]| *real <= 0.0 || *imag != 0.0),
                "real_positive_z0_required", "양의 실수 기준 임피던스가 필요합니다."),
        }
        let values = self.value(left_index, row, column).zip(right.value(right_index, order[row], order[column]));
        check(reasons, values.is_none(), "masked_sample", "한쪽 표본이 유효하지 않습니다.");
        if reasons.is_empty() && let Some(([left_real, left_imag], [right_real, right_imag])) = values
        {
            let difference = match profile
            {
                ComparisonProfile::PinnedResult => [right_real-left_real,right_imag-left_imag],
                ComparisonProfile::NetworkLibrary => [left_real-right_real,left_imag-right_imag],
            };
            if difference.iter().all(|component| component.is_finite())
            {
                return Some(difference);
            }
            reasons.push(Reason {code:"nonfinite_difference",description:"차이가 유한 수 범위를 벗어납니다."});
        }
        None
    }
}

fn check(reasons: &mut Vec<Reason>, mismatched: bool, code: &'static str, description: &'static str)
{
    if mismatched
    {
        reasons.push(Reason {code, description});
    }
}
