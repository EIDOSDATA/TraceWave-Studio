//! @brief 완료 후보의 봉인 목표 표본에서 정확한 통과율과 순위를 읽는다.

use super::execution::read_result;
use super::preview_input::{fields, identity};
use super::process_samples::ProcessSamples;
use super::suggestion::next_candidate;
use super::tolerance::{Tolerance, Traces};
use super::*;
use num_rational::BigRational;
use num_traits::{One, ToPrimitive, Zero};
use std::cmp::Ordering;

struct RankedCandidate
{
    ordinal: usize,
    scores: Vec<BigRational>,
    assessment_hash: Value,
    front: usize,
    weighted: Option<BigRational>,
}

impl Project
{
    /// @brief 같은 연구의 완료 자료와 목표 평가만 사용해 순위를 반환한다.
    pub(crate) fn rank_design_sweep(&self, input: &Value) -> Result<Value>
    {
        if !fields(input,&["study_id"],&["weights","tolerance","probabilities","joint_probabilities","process_samples","suggest_next"])
        {
            return Err(Error::Schema("스윕 순위 요청의 필드가 다릅니다."));
        }
        let flag = |key| input.get(key).map_or(Ok(false),|value| value.as_bool()
            .ok_or(Error::Schema("공차 및 다음 후보 표시 여부는 참 또는 거짓이어야 합니다.")));
        let include_tolerance = flag("tolerance")?;
        let suggest = flag("suggest_next")?;
        if !include_tolerance && ["probabilities","joint_probabilities","process_samples"].iter().any(|key| input.get(*key).is_some())
        {
            return Err(Error::Schema("공차 검토를 선택한 경우에만 이산 분포와 공정 표본을 적용합니다."));
        }
        if input.get("process_samples").is_some() && (input.get("probabilities").is_some() || input.get("joint_probabilities").is_some())
        {
            return Err(Error::Schema("공정 표본은 다른 가중치 없이 입력하십시오."));
        }
        let id = identity(&input["study_id"])?;
        let entry = self.design_sweep(id)?;
        let (definition,document) = self.design_sweep_baseline(id,entry)?;
        let spec = &definition["specification"];
        let tolerance = include_tolerance.then(|| Tolerance::prepare(spec,input,entry.count)).transpose()?;
        let process = input.get("process_samples").map(|samples| ProcessSamples::read(samples,spec)).transpose()?;
        let ids = spec["target_ids"].as_array()
            .ok_or(Error::Integrity("봉인 순위의 원래 목표 목록이 없습니다."))?;
        let weights = weights(ids,input.get("weights"))?;
        let targets = document["targets"].as_array().ok_or(Error::Integrity("봉인한 프로젝트의 목표 목록이 없습니다."))?;
        let targets = ids.iter().map(|id| {
            let found = targets.iter().find(|target| target["id"] == *id)
                .ok_or(Error::Integrity("연구의 원래 목표 이름을 찾을 수 없습니다."))?;
            Ok(json!({"id":id,"name":found["name"]}))
        }).collect::<Result<Vec<_>>>()?;

        let mut skipped = BTreeMap::<&str,usize>::new();
        let mut rows = Vec::<RankedCandidate>::new();
        let mut datasets = BTreeMap::<String,String>::new();
        let mut traces = Traces::new();
        let mut probability_outcomes = BTreeMap::new();
        for ordinal in 0..entry.count
        {
            let candidate = self.read_sweep_record(id,entry,ordinal)?;
            let Some(candidate) = candidate.filter(|candidate| candidate["state"] == "completed") else
            {
                *skipped.entry("not_completed").or_default() += 1;
                continue;
            };
            if ids.is_empty()
            {
                *skipped.entry("no_targets").or_default() += 1;
                continue;
            }
            let assessment = &candidate["results"]["assessment"];
            let dataset = &candidate["results"]["dataset"];
            if assessment.is_null() || dataset.is_null()
            {
                *skipped.entry("unavailable_assessment").or_default() += 1;
                continue;
            }
            let report = read_result(self,id,assessment)?;
            if report["schema"] != "rfad.sweep-assessments/0.1"
            {
                return Err(Error::Version("후보 순위에서 지원하는 평가 원문 버전이 다릅니다."));
            }
            let reports = report["assessments"].as_array().ok_or(Error::Integrity("봉인 목표 평가 목록이 없습니다."))?;
            let locator = canonical_hash(dataset)?;
            let digest = match datasets.entry(locator)
            {
                std::collections::btree_map::Entry::Occupied(item) => item.into_mut(),
                std::collections::btree_map::Entry::Vacant(item) =>
                    item.insert(canonical_hash(&read_result(self,id,dataset)?)?),
            };
            if ids.len() != reports.len() || reports.iter().any(|report| report["evidence"]["dataset_hash"].as_str() != Some(digest.as_str()))
            {
                return Err(Error::Integrity("봉인한 후보 평가와 원래 데이터셋 또는 목표 목록이 다릅니다."));
            }
            let scores = ids.iter().map(|id| {
                let report = reports.iter().find(|report| report["target_id"] == *id)
                    .ok_or(Error::Integrity("봉인한 후보 평가와 연구 목표 목록이 다릅니다."))?;
                Ok(target_score(report))
            }).collect::<Result<Vec<_>>>()?.into_iter().collect::<Option<Vec<_>>>();
            if let Some(tolerance) = &tolerance
            {
                tolerance.observe_traces(&mut traces,ordinal,reports);
                let failed = reports.iter().flat_map(|report| report["criteria"].as_array().into_iter().flatten())
                    .flat_map(|criterion| criterion["points"].as_array().into_iter().flatten())
                    .any(|point| point["status"] == "fail");
                if failed || scores.as_ref().is_some_and(|values| values.iter().all(One::is_one))
                {
                    probability_outcomes.insert(ordinal,!failed);
                }
            }
            if let Some(scores) = scores
            {
                let weighted = weights.as_ref().map(|(_,normalized)| scores.iter().zip(normalized)
                    .map(|(left,right)| left*right).sum::<BigRational>());
                rows.push(RankedCandidate {ordinal,scores,assessment_hash:assessment["sha256"].clone(),front:0,weighted});
            }
            else
            {
                *skipped.entry("incomplete_targets").or_default() += 1;
            }
        }
        let tolerance_report = tolerance.as_ref().map(|analysis| {
            let scores = rows.iter().map(|row| (row.ordinal,row.scores.as_slice())).collect();
            analysis.report(ids,&scores,&traces,&probability_outcomes)
        });
        assign_fronts(&mut rows);
        rows.sort_unstable_by(|left,right| right.weighted.cmp(&left.weighted).then_with(|| (left.front,left.ordinal).cmp(&(right.front,right.ordinal))));
        let items = rows.into_iter().map(|candidate| {
            let targets = candidate.scores.iter().map(|fraction| fraction.to_f64().expect("유한 목표 통과율")).collect::<Vec<_>>();
            let mut item = json!({"ordinal":candidate.ordinal,"front":candidate.front,"target_scores":targets,
                "assessment_sha256":candidate.assessment_hash});
            if let Some(fraction) = candidate.weighted
            {
                item["weighted_score"] = json!(fraction.to_f64().expect("유한 가중 순위"));
            }
            item
        }).collect::<Vec<_>>();
        let mut report = json!({"profile":"rfad.sweep-target-ranking/0.1","study_id":id,"definition_sha256":entry.definition["sha256"],
            "total":entry.count,"ranked":items.len(),"scope":"pareto_worst_criterion_sample_pass_fraction",
            "continuous_band_verified":false,"targets":targets,"excluded":skipped,"items":items});
        if let Some((weights,normalized)) = weights
        {
            report["scope"] = json!("weighted_worst_criterion_sample_pass_fraction");
            report["weights"] = json!(ids.iter().zip(weights.iter().zip(&normalized)).map(|(id,(raw,value))| {
                json!({"id":id,"weight":raw.to_f64().expect("유한 가중치"),"normalized_weight":value.to_f64().expect("유한 정규 가중치")})
            }).collect::<Vec<_>>());
        }
        if let Some(mut tolerance) = tolerance_report
        {
            if let Some(process) = process
            {
                tolerance["process_samples"] = process.compare(&probability_outcomes);
            }
            report["tolerance_analysis"] = tolerance;
        }
        if suggest
        {
            report["next_candidate"] = next_candidate(id,spec,&document,&definition["network"]["circuit"],
                report["items"].as_array().expect("순위를 읽을 후보 목록"))?;
        }
        report["ranking_sha256"] = json!(canonical_hash(&report)?);
        bounded(report)
    }
}

fn target_score(assessment: &Value) -> Option<BigRational>
{
    assessment["criteria"].as_array()?.iter().map(|criterion| {
        let points = criterion["points"].as_array()?;
        if points.is_empty() || points.iter().any(|point| !matches!(point["status"].as_str(),Some("pass" | "fail")))
        {
            return None;
        }
        let passed = points.iter().filter(|point| point["status"] == "pass").count();
        Some(BigRational::new(passed.into(),points.len().into()))
    }).collect::<Option<Vec<_>>>()?.into_iter().min()
}

fn assign_fronts(rows: &mut [RankedCandidate])
{
    let mut successors = vec![Vec::<usize>::new();rows.len()];
    let mut incoming = vec![0;rows.len()];
    for left in 0..rows.len()
    {
        for right in left+1..rows.len()
        {
            let mut better = false;
            let mut worse = false;
            for (a,b) in rows[left].scores.iter().zip(&rows[right].scores)
            {
                let order = a.cmp(b);
                better |= order == Ordering::Greater;
                worse |= order == Ordering::Less;
            }
            if better && !worse
            {
                successors[left].push(right);
                incoming[right] += 1;
            }
            else if worse && !better
            {
                successors[right].push(left);
                incoming[left] += 1;
            }
        }
    }
    let mut current = (0..rows.len()).filter(|index| incoming[*index] == 0).collect::<Vec<_>>();
    let mut level = 1;
    while !current.is_empty()
    {
        let mut next = Vec::new();
        for index in current
        {
            rows[index].front = level;
            for successor in &successors[index]
            {
                incoming[*successor] -= 1;
                if incoming[*successor] == 0
                {
                    next.push(*successor);
                }
            }
        }
        current = next;
        level += 1;
    }
}

type Weights = (Vec<BigRational>, Vec<BigRational>);

fn weights(ids: &[Value], input: Option<&Value>) -> Result<Option<Weights>>
{
    let Some(input) = input else
    {
        return Ok(None);
    };
    let input = input.as_object().filter(|map| !map.is_empty() && map.len() <= 32
        && map.keys().all(|key| ids.iter().any(|id| id.as_str() == Some(key.as_str()))))
        .ok_or(Error::Schema("저장한 연구의 목표별 가중치를 지정하십시오."))?;
    let values = ids.iter().map(|id| {
        let name = id.as_str().ok_or(Error::Integrity("원래 목표 ID가 유효하지 않습니다."))?;
        input.get(name).map_or_else(|| Ok(BigRational::one()),decimal_weight)
    }).collect::<Result<Vec<_>>>()?;
    let sum = values.iter().sum::<BigRational>();
    if sum.is_zero()
    {
        return Err(Error::Schema("최소 한 목표의 가중치는 양수여야 합니다."));
    }
    let normalized = values.iter().map(|value| value / &sum).collect();
    Ok(Some((values,normalized)))
}

/// @brief 직접 확인한 10진수 가중치를 정확한 분수로 보관한다.
pub(super) fn decimal_weight(input: &Value) -> Result<BigRational>
{
    let value = input.as_f64().filter(|value| (0. ..=1e6).contains(value))
        .ok_or(Error::Schema("가중치는 0~1000000의 유한한 수치여야 합니다."))?;
    let text = (value+0.).to_string();
    let (whole,fraction) = text.split_once('.').unwrap_or((&text,""));
    let numerator = format!("{whole}{fraction}").parse().map_err(|_| Error::Schema("가중치의 원래 10진수가 유효하지 않습니다."))?;
    Ok(BigRational::from_integer(numerator) / BigRational::from_integer(10.into()).pow(fraction.len() as i32))
}
