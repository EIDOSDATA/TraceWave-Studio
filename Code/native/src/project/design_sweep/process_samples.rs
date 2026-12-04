//! @brief 사용자가 제공한 공정 CSV의 관측과 봉인 모델의 대응을 집계한다.

use super::preview_input::fields;
use super::tolerance::usable_axes;
use super::*;
use crate::project::network_import::{process_csv_rows, quantity::unit_scale};

pub(crate) const MAX_PROCESS_CSV_BYTES: usize = 256 * 1024;
const MAX_ROWS: usize = 10_000;

#[derive(Clone,Copy)]
enum Status
{
    Pass = 0,
    Fail = 1,
    Unknown = 2,
}

pub(super) struct ProcessSamples
{
    source: String,
    sha256: String,
    independent: bool,
    rows: Vec<(Option<usize>,Status)>,
}

impl ProcessSamples
{
    /// @brief 실제 계산한 축 값의 한 ULP에 들어가는 정확히 한 조합에만 대응한다.
    pub(super) fn read(input: &Value, specification: &Value) -> Result<Self>
    {
        if !fields(input,&["source","text","independent_random_sample"],&[])
        {
            return Err(Error::Schema("공정 표본의 출처, CSV 원문과 독립 무작위 표집 여부가 필요합니다."));
        }
        let source = input["source"].as_str().filter(|text| label(text))
            .ok_or(Error::Schema("공정 표본의 출처와 표집 조건을 확인하십시오."))?;
        let independent = input["independent_random_sample"].as_bool()
            .ok_or(Error::Schema("공정 표본의 출처와 표집 조건을 확인하십시오."))?;
        let text = input["text"].as_str().filter(|text| (1..=MAX_PROCESS_CSV_BYTES).contains(&text.len()))
            .ok_or(Error::Resource("표본 CSV 원문은 1~262144바이트로 입력하십시오."))?;
        let axes = usable_axes(specification);
        let mut records = process_csv_rows(text,MAX_ROWS+1)?.into_iter();
        let headers = records.next().ok_or(Error::Schema("CSV에는 열과 시료 행이 필요합니다."))?;
        let unique = headers.iter().collect::<BTreeSet<_>>();
        let sample_col = headers.iter().position(|name| name == "sample_id")
            .filter(|_| headers.len()==unique.len()).ok_or(Error::Schema("CSV에는 중복 없는 열과 sample_id가 필요합니다."))?;
        let observed_col = headers.iter().position(|name| name == "observed");
        let mut mappings = BTreeMap::new();
        for (position,header) in headers.iter().enumerate()
        {
            if matches!(header.as_str(),"sample_id" | "observed")
            {
                continue;
            }
            let (id,unit) = header.split_once(':').ok_or(Error::Schema("각 연구 변수 열에 변수 UUID:단위를 한 번씩 지정하십시오."))?;
            let axis = axes.iter().find(|axis| axis["id"] == id)
                .ok_or(Error::Schema("CSV 열의 변수 UUID가 현재 연구에 없습니다."))?;
            let dimension = axis["dimension"].as_str().ok_or(Error::Integrity("공차 축의 차원이 없습니다."))?;
            let scale = unit_scale(unit,dimension).ok_or(Error::Schema("CSV 변수 열의 단위가 연구 변수와 다릅니다."))?;
            if mappings.insert(id,(position,scale)).is_some()
            {
                return Err(Error::Schema("각 연구 변수 열에 변수 UUID:단위를 한 번씩 지정하십시오."));
            }
        }
        if axes.len() != mappings.len()
        {
            return Err(Error::Schema("CSV에 모든 연구 변수 열이 필요합니다."));
        }
        let ordered = axes.iter().map(|axis| {
            let key = axis["id"].as_str().expect("검증한 연구의 축 ID");
            let (position,ratio) = mappings[key];
            let values = axis["values"].as_array().expect("검증한 세 공차 값");
            let values = [0,1,2].map(|index| values[index]["value_si"].as_f64().expect("검증한 공차 SI"));
            (position,ratio,values)
        }).collect::<Vec<_>>();

        let mut rows = Vec::new();
        let mut seen = BTreeSet::new();
        for record in records
        {
            if record.len() != headers.len()
            {
                return Err(Error::Schema("공정 표본 행의 열 수가 다릅니다."));
            }
            if !label(&record[sample_col]) || !seen.insert(record[sample_col].clone())
            {
                return Err(Error::Schema("각 행에는 중복 없는 시료 번호가 필요합니다."));
            }
            let observed = match observed_col.map_or("",|position| record[position].as_str())
            {
                "pass" => Status::Pass,
                "fail" => Status::Fail,
                "" => Status::Unknown,
                _ => return Err(Error::Schema("observed 열에는 pass, fail 또는 빈 값을 입력하십시오.")),
            };
            let mut ordinal = Some(0);
            for (position,ratio,choices) in &ordered
            {
                let number = finite_number(&record[*position])?;
                let si = number*ratio;
                if !si.is_finite()
                {
                    return Err(Error::Schema("CSV 표본의 SI 수량이 유한하지 않습니다."));
                }
                let magnitude = si.abs();
                let next = magnitude.next_up();
                let ulp = if next.is_finite() {next-magnitude} else {magnitude-magnitude.next_down()};
                let mut matching = choices.iter().enumerate().filter(|(_,value)| (**value-si).abs()<=ulp).map(|(index,_)| index);
                let matched = matching.next().filter(|_| matching.next().is_none());
                ordinal = ordinal.zip(matched).map(|(prior,index)| prior*3+index);
            }
            rows.push((ordinal,observed));
        }
        if rows.is_empty()
        {
            return Err(Error::Schema("공정 CSV에는 시료 행이 하나 이상 필요합니다."));
        }
        Ok(Self {source:source.to_owned(),sha256:sha256(text.as_bytes()),independent,rows})
    }

    /// @brief 모델과 실제 입력 판정의 미정·통과·실패를 별도 집계한다.
    pub(super) fn compare(&self, outcomes: &BTreeMap<usize,bool>) -> Value
    {
        let mut model = [0_usize;3];
        let mut observed = [0_usize;3];
        let mut paired = [[0_usize;2];2];
        let mut outside = 0;
        for (ordinal,status) in &self.rows
        {
            let prediction = ordinal.and_then(|id| outcomes.get(&id)).map_or(Status::Unknown,|passed| {
                if *passed {Status::Pass} else {Status::Fail}
            });
            if ordinal.is_none()
            {
                outside += 1;
            }
            let (a,b) = (prediction as usize,*status as usize);
            model[a] += 1;
            observed[b] += 1;
            if a<2 && b<2
            {
                paired[a][b] += 1;
            }
        }
        let total = self.rows.len();
        let fraction = |counts: [usize;3]| [counts[0] as f64/total as f64,(total-counts[1]) as f64/total as f64];
        let counts = |values: [usize;3]| json!({"pass":values[0],"fail":values[1],"unknown":values[2]});
        json!({"source":self.source,"csv_sha256":self.sha256,"sample_count":total,"independent_random_sample":self.independent,
            "outside_sampled_grid":outside,"model_counts":counts(model),"observed_counts":counts(observed),
            "model_pass_fraction_bounds":fraction(model),"observed_pass_fraction_bounds":fraction(observed),
            "model_vs_observed":{"pass_pass":paired[0][0],"pass_fail":paired[0][1],"fail_pass":paired[1][0],"fail_fail":paired[1][1]},
            "observed_wilson_95":(self.independent && observed[2]==0).then(|| wilson(observed[0],total))})
    }
}

fn label(text: &str) -> bool
{
    (1..=120).contains(&text.chars().count()) && text == text.trim()
        && !text.chars().any(|character| character.is_control() || character != ' ' && character.is_whitespace())
}

fn finite_number(input: &str) -> Result<f64>
{
    let input = input.trim();
    let bytes = input.as_bytes();
    if bytes.iter().enumerate().any(|(index,byte)| *byte == b'_' &&
        (index == 0 || !bytes[index-1].is_ascii_digit() || !bytes.get(index+1).is_some_and(u8::is_ascii_digit)))
    {
        return Err(Error::Schema("CSV 표본 수치의 자리 구분 조건이 유효하지 않습니다."));
    }
    input.replace('_',"").parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or(Error::Schema("CSV 표본에는 유한한 수량이 필요합니다."))
}

fn wilson(passing: usize, count: usize) -> [f64;2]
{
    let z = 1.959_963_984_540_054;
    let n = count as f64;
    let p = passing as f64/n;
    let denominator = 1. + z*z/n;
    let center = (p+z*z/(2.*n))/denominator;
    let radius = z*((p*(1.-p)+z*z/(4.*n))/n).sqrt()/denominator;
    [if passing==0 {0.} else {center-radius},if passing==count {1.} else {center+radius}]
}
