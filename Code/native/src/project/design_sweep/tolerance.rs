//! @brief 봉인된 공칭·공차 모서리와 사용자가 지정한 이산 가중치를 비교한다.

use super::preview_input::fields;
use super::ranking::decimal_weight;
use super::*;
use num_rational::BigRational;
use num_traits::{One, ToPrimitive, Zero};
use std::cmp::Ordering;

pub(super) type Traces = BTreeMap<usize,BTreeMap<String,Vec<(f64,f64)>>>;
type Scores<'a> = BTreeMap<usize,&'a [BigRational]>;

pub(super) struct Tolerance<'a>
{
    axes: &'a [Value],
    nominal: usize,
    steps: Vec<usize>,
    corners: Vec<usize>,
    sample_cases: BTreeSet<usize>,
    distribution: Option<Distribution>,
}

struct Distribution
{
    details: Value,
    masses: BTreeMap<usize,BigRational>,
}

impl<'a> Tolerance<'a>
{
    pub(super) fn prepare(specification: &'a Value, input: &Value, total: usize) -> Result<Self>
    {
        let axes = usable_axes(specification);
        if axes.is_empty() || specification["target_ids"].as_array().is_none_or(Vec::is_empty)
        {
            return Err(Error::Unsupported("공차 모서리는 목표와 오름차순 최소·공칭·최대값을 가진 카테시안 설계 또는 회로 연구가 필요합니다."));
        }
        let steps = (0..axes.len()).rev().map(|exponent| 3_usize.pow(exponent as u32)).collect::<Vec<_>>();
        if steps[0]*3 != total
        {
            return Err(Error::Integrity("공차 축과 봉인 후보 개수가 다릅니다."));
        }
        let nominal = (total-1)/2;
        let corners = (0..total).filter(|ordinal| steps.iter().all(|step| ordinal/step%3 != 1)).collect();
        let mut sample_cases = BTreeSet::from([nominal]);
        for (index,&step) in steps.iter().enumerate()
        {
            sample_cases.extend([nominal-step,nominal+step]);
            for &other in &steps[index+1..]
            {
                sample_cases.extend([nominal-step-other,nominal-step+other,nominal+step-other,nominal+step+other]);
            }
        }
        let distribution = match (input.get("probabilities"),input.get("joint_probabilities"))
        {
            (Some(_),Some(_)) => return Err(Error::Schema("독립 축 또는 후보 조합 가중치 한 종류만 입력하십시오.")),
            (Some(values),None) => Some(independent(axes,values,&steps,total)?),
            (None,Some(values)) => Some(joint(axes,values,total)?),
            (None,None) => None,
        };
        Ok(Self {axes,nominal,steps,corners,sample_cases,distribution})
    }

    pub(super) fn observe_traces(&self, traces: &mut Traces, ordinal: usize, reports: &[Value])
    {
        if !self.sample_cases.contains(&ordinal)
        {
            return;
        }
        let complete = ordinal == self.nominal;
        let mut values = BTreeMap::new();
        for report in reports
        {
            if let Some(id) = report["target_id"].as_str()
            {
                values.insert(id.to_owned(),reflection_trace(report,complete));
            }
        }
        traces.insert(ordinal,values);
    }

    pub(super) fn report(&self, ids: &[Value], scores: &Scores<'_>, traces: &Traces, outcomes: &BTreeMap<usize,bool>) -> Value
    {
        let available = self.corners.iter().copied().filter(|ordinal| scores.contains_key(ordinal)).collect::<Vec<_>>();
        let missing = self.corners.iter().copied().filter(|ordinal| !scores.contains_key(ordinal)).collect::<Vec<_>>();
        let nominal = scores.get(&self.nominal);
        let targets = ids.iter().enumerate().map(|(index,id)| {
            let observed = available.iter().map(|ordinal| &scores[ordinal][index]).min();
            let worst = observed.and_then(ToPrimitive::to_f64);
            let ordinals = available.iter().copied().filter(|ordinal| Some(&scores[ordinal][index]) == observed).collect::<Vec<_>>();
            json!({"target_id":id,"nominal_score":nominal.and_then(|scores| scores[index].to_f64()),"observed_min_score":worst,
                "complete_corner_score":if missing.is_empty() {worst} else {None},"observed_min_ordinals":ordinals,
                "s11_response":id.as_str().and_then(|id| self.s11_response(traces,id))})
        }).collect::<Vec<_>>();
        let mut report = json!({"axes":self.axes,"nominal_ordinal":self.nominal,"nominal_available":nominal.is_some(),
            "corner_ordinals":self.corners,"missing_corner_ordinals":missing,"complete_corners":missing.is_empty(),"targets":targets});
        if let Some(distribution) = &self.distribution
        {
            report["discrete_probability"] = distribution.probability(outcomes);
        }
        report
    }

    fn s11_response(&self, traces: &Traces, id: &str) -> Option<Value>
    {
        let trace = traces.get(&self.nominal)?.get(id)?;
        let &(hz,base) = trace.iter().max_by(|left,right| left.1.total_cmp(&right.1).then_with(|| right.0.total_cmp(&left.0)))?;
        let at = |ordinal| traces.get(&ordinal)?.get(id)?.iter().find(|(key,_)| *key == hz).map(|(_,value)| *value);
        let mut rows = self.axes.iter().zip(&self.steps).map(|(axis,step)| {
            let (low,high) = (self.nominal-step,self.nominal+step);
            let (a,b) = (at(low).map(|value| value-base),at(high).map(|value| value-base));
            let max = a.zip(b).map(|(a,b)| a.abs().max(b.abs()));
            json!({"id":axis["id"],"kind":axis["kind"],"low_ordinal":low,"high_ordinal":high,"low_delta_db":a,
                "high_delta_db":b,"maximum_abs_delta_db":max})
        }).collect::<Vec<_>>();
        sort_magnitude(&mut rows,"maximum_abs_delta_db");
        let pairs = self.pair_interactions(base,at);
        Some(json!({"frequency_hz":hz,"nominal_db":base,"axes":rows,"pair_interactions":pairs}))
    }

    fn pair_interactions(&self, base: f64, at: impl Fn(usize) -> Option<f64>) -> Vec<Value>
    {
        let mut pairs = Vec::new();
        for a in 0..self.axes.len()
        {
            for b in a+1..self.axes.len()
            {
                let step_a = self.steps[a] as isize;
                let step_b = self.steps[b] as isize;
                let nominal = self.nominal as isize;
                let mut conditions = Vec::new();
                for sign_a in [-1,1]
                {
                    for sign_b in [-1,1]
                    {
                        let one = (nominal + sign_a*step_a) as usize;
                        let two = (nominal + sign_b*step_b) as usize;
                        let combined = (nominal + sign_a*step_a + sign_b*step_b) as usize;
                        let values = [combined,one,two].map(&at);
                        let missing = [combined,one,two].into_iter().zip(&values).filter_map(|(ordinal,value)|
                            value.is_none().then_some(ordinal)).collect::<Vec<_>>();
                        let interaction = values[0].zip(values[1]).zip(values[2]).map(|((both,a),b)| both-a-b+base);
                        conditions.push(json!({"levels":[level(sign_a),level(sign_b)],"ordinal":combined,"single_ordinals":[one,two],
                            "missing_ordinals":missing,"interaction_db":interaction}));
                    }
                }
                let maximum = conditions.iter().map(|row| row["interaction_db"].as_f64().map(f64::abs))
                    .collect::<Option<Vec<_>>>().and_then(|values| values.into_iter().reduce(f64::max));
                let axes = [a,b].map(|index| json!({"id":self.axes[index]["id"],"kind":self.axes[index]["kind"]}));
                pairs.push(json!({"axes":axes,"conditions":conditions,"complete":maximum.is_some(),"maximum_abs_db":maximum}));
            }
        }
        sort_magnitude(&mut pairs,"maximum_abs_db");
        pairs
    }
}

impl Distribution
{
    fn probability(&self, outcomes: &BTreeMap<usize,bool>) -> Value
    {
        let mut passing = BigRational::zero();
        let mut failing = BigRational::zero();
        let mut missing = Vec::new();
        for (&ordinal,mass) in self.masses.iter().filter(|(_,value)| !value.is_zero())
        {
            match outcomes.get(&ordinal)
            {
                Some(true) => passing += mass,
                Some(false) => failing += mass,
                None => missing.push(ordinal),
            }
        }
        let upper = BigRational::one()-&failing;
        let unresolved = &upper-&passing;
        let mut report = self.details.clone();
        report["passing_mass"] = json!(passing.to_f64());
        report["failing_mass"] = json!(failing.to_f64());
        report["unresolved_mass"] = json!(unresolved.to_f64());
        report["pass_probability_bounds"] = json!([passing.to_f64(),upper.to_f64()]);
        report["all_positive_mass_evaluated"] = json!(missing.is_empty());
        report["unresolved_ordinals"] = json!(missing);
        report
    }
}

fn independent(axes: &[Value], raw: &Value, steps: &[usize], count: usize) -> Result<Distribution>
{
    let raw = raw.as_array().filter(|rows| rows.len() == axes.len())
        .ok_or(Error::Schema("공차의 모든 축에 최소, 공칭, 최대 가중치를 지정하십시오."))?;
    let weights = raw.iter().map(|axis| {
        let values = axis.as_array().filter(|values| values.len() == 3)
            .ok_or(Error::Schema("각 축에는 최소, 공칭, 최대 가중치가 각각 필요합니다."))?;
        let values = values.iter().map(decimal_weight).collect::<Result<Vec<_>>>()?;
        let sum = values.iter().sum::<BigRational>();
        if sum.is_zero()
        {
            return Err(Error::Schema("각 축에는 하나 이상의 양수 가중치가 필요합니다."));
        }
        Ok(values.iter().map(|value| value/&sum).collect::<Vec<_>>())
    }).collect::<Result<Vec<_>>>()?;
    let details = json!({"scope":"user_assumed_independent_discrete_all_targets",
        "distributions":axes.iter().zip(&weights).map(|(axis,values)| json!({"kind":axis["kind"],"id":axis["id"],
            "probability":values.iter().map(ToPrimitive::to_f64).collect::<Vec<_>>()})).collect::<Vec<_>>()});
    let masses = (0..count).map(|ordinal| (ordinal,steps.iter().zip(&weights)
        .map(|(step,axis)| &axis[ordinal/step%3]).fold(BigRational::one(),|probability,weight| probability*weight))).collect();
    Ok(Distribution {details,masses})
}

fn joint(axes: &[Value], raw: &Value, count: usize) -> Result<Distribution>
{
    if !fields(raw,&["source_label","weights"],&[])
    {
        return Err(Error::Schema("후보 조합 가중치의 출처와 후보 목록이 필요합니다."));
    }
    if axes.len() < 2
    {
        return Err(Error::Unsupported("후보 조합 분포는 공차 축이 두 개 이상인 연구에 적용합니다."));
    }
    let label = raw["source_label"].as_str().filter(|text| (1..=120).contains(&text.chars().count()) &&
        *text == text.trim() && !text.chars().any(char::is_control))
        .ok_or(Error::Schema("후보 조합 가중치의 출처 또는 가정을 한 줄로 입력하십시오."))?;
    let rows = raw["weights"].as_array().filter(|values| (1..=count).contains(&values.len()))
        .ok_or(Error::Schema("연구 안의 후보 번호에만 가중치를 지정하십시오."))?;
    let mut weights = BTreeMap::new();
    for row in rows
    {
        if !fields(row,&["ordinal","weight"],&[])
        {
            return Err(Error::Schema("후보 번호와 가중치를 지정하십시오."));
        }
        let ordinal = row["ordinal"].as_u64().and_then(|ordinal| usize::try_from(ordinal).ok())
            .filter(|ordinal| *ordinal < count).ok_or(Error::Schema("연구 내 후보 번호를 범위 안에서 입력하십시오."))?;
        if weights.insert(ordinal,decimal_weight(&row["weight"])?).is_some()
        {
            return Err(Error::Schema("연구 내 후보 번호를 중복 없이 지정하십시오."));
        }
    }
    let sum = weights.values().sum::<BigRational>();
    if sum.is_zero()
    {
        return Err(Error::Schema("후보 가중치는 하나 이상 양수여야 합니다."));
    }
    let masses = weights.iter().map(|(&ordinal,weight)| (ordinal,weight/&sum)).collect::<BTreeMap<_,_>>();
    let details = json!({"scope":"user_assumed_joint_discrete_all_targets","source_label":label,"unlisted_weight":0,
        "manufacturing_validation":"not_established","weights":weights.iter().map(|(ordinal,weight)|
            json!({"ordinal":ordinal,"weight":weight.to_f64(),"probability":masses[ordinal].to_f64()})).collect::<Vec<_>>()});
    Ok(Distribution {details,masses})
}

/// @brief Cartesian의 모든 수치 축에 오름차순 최소·공칭·최대가 있을 때만 공차를 제공한다.
pub(super) fn usable_axes(specification: &Value) -> &[Value]
{
    if specification["combination"] != "cartesian" || specification["type"] == "numerical_study"
    {
        return &[];
    }
    let eligible = |axis: &Value| {
        let Some([low,mid,high]) = axis["values"].as_array().map(Vec::as_slice) else { return false; };
        matches!(axis["kind"].as_str(),Some("circuit_value" | "parameter"))
            && low["value_si"].as_f64().zip(mid["value_si"].as_f64()).zip(high["value_si"].as_f64())
                .is_some_and(|((a,b),c)| a < b && b < c)
    };
    specification["variables"].as_array().filter(|axes| axes.iter().all(eligible)).map_or(&[],Vec::as_slice)
}

fn reflection_trace(report: &Value, complete: bool) -> Vec<(f64,f64)>
{
    let Some(points) = report["criteria"].as_array().into_iter().flatten().find(|criterion| criterion["metric"] == "s11_db")
        .and_then(|criterion| criterion["points"].as_array()) else
    {
        return Vec::new();
    };
    let mut trace = Vec::new();
    for point in points
    {
        if matches!(point["status"].as_str(),Some("pass" | "fail"))
            && let (Some(hz),Some(value)) = (point["frequency_hz"].as_f64(),point["value"].as_f64())
        {
            if let Some((_,saved)) = trace.iter_mut().find(|(key,_)| *key == hz)
            {
                *saved = value;
            }
            else
            {
                trace.push((hz,value));
            }
        }
    }
    if complete && trace.len() != points.len() { Vec::new() } else { trace }
}

fn sort_magnitude(rows: &mut [Value], key: &str)
{
    rows.sort_by(|left,right| match (left[key].as_f64(),right[key].as_f64()) {
        (Some(a),Some(b)) => b.total_cmp(&a),
        (None,Some(_)) => Ordering::Greater,
        (Some(_),None) => Ordering::Less,
        (None,None) => Ordering::Equal,
    });
}

fn level(sign: isize) -> &'static str
{
    if sign < 0 { "low" } else { "high" }
}
