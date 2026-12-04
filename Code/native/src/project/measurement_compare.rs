//! @brief 두 고정 결과의 복소 차이와 측정 기록의 원문 조건을 함께 조회한다.

use super::measurement_form::SECTIONS;
use super::measurement_history::{MEASUREMENT_PROFILE, RESPONSE_LIMIT};
use super::measurement_record::{OpenedMeasurementRecord, measurement_leaf_display, record_summary};
use super::network_page::{ComparisonPoint, NetworkPage};
use super::result_conditions::{ComparisonSource, condition_differences, display, equivalent};
use super::result_pages::{ComparisonQuery, ResultSource, revision_info};
use super::*;
use crate::protocol::{measurement_comparison_query, measurement_reference};

pub(super) struct Selection
{
    pub(super) source: ResultSource,
    record: Option<SelectedRecord>,
}

struct SelectedRecord
{
    reference: Value,
    artifact: Value,
    opened: OpenedMeasurementRecord,
}

impl Selection
{
    fn record(&self) -> &Value
    {
        self.record.as_ref().map_or(&Value::Null, |item| item.opened.record())
    }

    pub(super) fn artifact(&self) -> &Value
    {
        self.record.as_ref().map_or(&Value::Null, |item| &item.artifact)
    }

    pub(super) fn context(&self) -> Result<Value>
    {
        if let Some(record) = &self.record
        {
            return Ok(json!({"record":record.reference,"summary":record.opened.summary()?,"assessment":record.opened.assessment()}));
        }
        Ok(json!({"record":null,"summary":record_summary(&Value::Null,&self.source.dataset,&Value::Null)?,
            "assessment":{"status":"unknown","measurement_validated":false,"diagnostics":[]}}))
    }
}

impl Project
{
    /// @brief 두 고정 원문과 각 측정 기록의 연결을 검사하고 요청 페이지를 반환한다.
    pub(crate) fn compare_measurements(&self, input: &Value, query: ComparisonQuery) -> Result<Value>
    {
        self.measurement_comparison_data(input, query, false).map(|(page, _)| page)
    }

    /// @brief 공개 측정 비교와 같은 페이지에서 화면의 원래 표본 크기를 함께 읽는다.
    pub fn compare_measurement_workbench(&self, method: &str, input: &Value) -> Result<(Value, Vec<ComparisonPoint>)>
    {
        self.measurement_comparison_data(input, measurement_comparison_query(method, input)?, true)
    }

    fn measurement_comparison_data(&self, input: &Value, query: ComparisonQuery, plot: bool) -> Result<(Value, Vec<ComparisonPoint>)>
    {
        let left = self.select_measurement_comparison(&input["left"])?;
        let right = self.select_measurement_comparison(&input["right"])?;
        let [a, b] = [&left.source, &right.source];
        let conditions = measurement_conditions([&left,&right])?;
        let total = conditions.len();
        let mut trace = Vec::new();
        let mut response = match query
        {
            ComparisonQuery::Conditions {offset,limit} =>
            {
                if !(1..=32).contains(&limit)
                {
                    return Err(Error::Resource("조회 시작 순번 또는 페이지 크기가 유효하지 않습니다."));
                }
                if offset > total
                {
                    return Err(Error::Schema("측정 조건의 시작 순번이 범위를 벗어났습니다."));
                }
                let end = (offset + limit).min(total);
                json!({"items":&conditions[offset..end],"offset":offset,"total":total,"next_offset":(end < total).then_some(end)})
            }
            ComparisonQuery::Complex(query) =>
            {
                let a_table = NetworkPage::decode(&a.dataset)?;
                let b_table = NetworkPage::decode(&b.dataset)?;
                let mut compared = a_table.compare(&b_table, [&a.dataset["reference_planes"], &b.dataset["reference_planes"]], &query)?;
                if plot
                {
                    trace = a_table.comparison_trace(&b_table, &compared, &query);
                }
                let execution = comparison_execution(input, [a,b], &compared)?;
                if let Some(points) = compared["points"].as_array_mut()
                {
                    for point in points
                    {
                        let [a_origin, b_origin] = [&a.dataset["sample_origin"], &b.dataset["sample_origin"]];
                        let left_origin = point["left_index"].as_u64().map(|index| &a_origin[index as usize]);
                        let right_origin = point["right_index"].as_u64().map(|index| &b_origin[index as usize]);
                        point["sample_origins"] = json!({"left":left_origin,"right":right_origin});
                        if !point["difference_ri"].is_null()
                            && [left_origin,right_origin].into_iter().flatten().any(|origin| origin == "interpolated")
                        {
                            point["reason"] = json!("같은 정렬 주파수의 비교 - 기준 차이입니다. 보간 표본을 포함하며 새 실측값이 아닙니다.");
                        }
                    }
                }
                compared["condition_differences"] = json!(&conditions[..total.min(32)]);
                compared["condition_count"] = json!(total);
                compared["condition_next_offset"] = json!((total > 32).then_some(32));
                compared["historical_assessments"] = json!({"left":a.assessments,"right":b.assessments});
                compared["measurement_context"] = json!({"left":left.context()?,"right":right.context()?,
                    "physical_acceptance":"not_established","uncertainty_propagation":"not_performed",
                    "reason":"시료/교정/기준면과 불확도 기록을 비교합니다. 독립 실측 정확도 합격은 별도 검증입니다."});
                compared["engine"] = json!({"execution":execution});
                compared
            }
        };
        response["profile"] = json!(MEASUREMENT_PROFILE);
        response["project_id"] = json!(self.id());
        response["left"] = input["left"].clone();
        response["right"] = input["right"].clone();
        if canonical_bytes(&response)?.len() > RESPONSE_LIMIT
        {
            return Err(Error::Resource("측정 응답이 256 KiB를 초과했습니다. 작은 페이지로 조회하십시오."));
        }
        Ok((response, trace))
    }

    pub(super) fn select_measurement_comparison(&self, selected: &Value) -> Result<Selection>
    {
        let source = self.pinned_source(&selected["source"], &selected["pin"])?;
        let record = if selected["record"].is_null()
        {
            None
        }
        else
        {
            let (revision, id, digest) = measurement_reference(&selected["record"])?;
            let (original, entry) = self.measurement_entry(revision, id, digest, "records")?;
            let loaded = self.open_measurement_record(original, &entry)?;
            if loaded.source().source != selected["source"] || loaded.source().pin != selected["pin"]
            {
                return Err(Error::Conflict("선택한 측정 기록에 고정한 원본과 비교 자료가 다릅니다."));
            }
            Some(SelectedRecord {reference:json!({"id":id,"sha256":digest,"revision_id":original}),
                artifact:entry["artifact"].clone(),opened:loaded})
        };
        Ok(Selection {source,record})
    }
}

fn measurement_conditions([left, right]: [&Selection; 2]) -> Result<Vec<Value>>
{
    let revisions = [revision_info(&left.source.document)?,revision_info(&right.source.document)?];
    let mut rows = condition_differences([
        ComparisonSource {document:&left.source.document,dataset:&left.source.dataset,revision:&revisions[0]},
        ComparisonSource {document:&right.source.document,dataset:&right.source.dataset,revision:&revisions[1]},
    ]);
    let [a, b] = [left.record(), right.record()];
    for (group, definitions) in SECTIONS
    {
        for (key, label, _) in *definitions
        {
            let [a, b] = [&a[*group][*key],&b[*group][*key]];
            let path = format!("{group}.{key}");
            let missing = [a["value"].is_null(),b["value"].is_null()];
            rows.push(json!({"field":format!("measurement.{path}"),"label":label,
                "left_display":measurement_leaf_display(&path,a,&left.source.dataset)?,
                "right_display":measurement_leaf_display(&path,b,&right.source.dataset)?,
                "left_state":state(missing[0]),"right_state":state(missing[1]),
                "left_evidence":a["evidence"],"right_evidence":b["evidence"],
                "unit":null,"difference":difference([a,b],missing),"affects_math":false,
                "reason":"제출 기록의 일치 여부입니다. 교정 또는 실측 정확도 합격을 뜻하지 않습니다."}));
        }
    }
    for (key, label) in [("data_class","자료 분류"),("uncertainty","불확도 기록"),("external_processing","외부 처리 이력")]
    {
        let values = [&a[key],&b[key]];
        let missing = values.map(unknown_collection);
        rows.push(json!({"field":format!("measurement.{key}"),"label":label,
            "left_display":collection_display(key,values[0]),"right_display":collection_display(key,values[1]),
            "left_state":state(missing[0]),"right_state":state(missing[1]),"unit":null,
            "difference":difference(values,missing),"affects_math":false,
            "reason":"외부 처리와 불확도 기록을 보존하며 보정 실행/전파/실측 합격으로 승격하지 않습니다."}));
    }
    Ok(rows)
}

fn state(missing: bool) -> &'static str
{
    if missing {"missing"} else {"recorded"}
}

fn difference([left, right]: [&Value; 2], missing: [bool; 2]) -> &'static str
{
    match missing
    {
        [true,true] => "both_unknown",
        [true,false] | [false,true] => "one_unknown",
        _ if equivalent(left, right) => "equal",
        _ => "different",
    }
}

fn unknown_collection(value: &Value) -> bool
{
    value.is_null() || value == "unknown" || value.as_array().is_some_and(Vec::is_empty)
}

fn collection_display(key: &str, value: &Value) -> String
{
    if unknown_collection(value)
    {
        return "미정".to_owned();
    }
    match key
    {
        "data_class" if value == "measurement" => "사용자 제출 측정 분류".to_owned(),
        "data_class" => "합성 검증 자료".to_owned(),
        "uncertainty" => format!("{}개 제출 기록 (전파/합격 판정 미수행)", value.as_array().map_or(0, Vec::len)),
        "external_processing" => value.as_array().into_iter().flatten().enumerate().map(|(index,row)| {
            let show = |field, fallback| row[field].as_str().filter(|text| !text.is_empty()).unwrap_or(fallback);
            format!("{}. {}: {} / {}; {} -> {}", index + 1, show("name",""), show("tool","도구 미정"), show("version","버전 미정"),
                show("reference_plane_before","기준면 미정"),show("reference_plane_after","기준면 미정"))
        }).collect::<Vec<_>>().join(" | "),
        _ => display(value, 0),
    }
}

fn comparison_execution(input: &Value, [left, right]: [&ResultSource; 2], compared: &Value) -> Result<Value>
{
    let parameters = ["right_port_order","row","column","frequency_policy","offset","limit"].into_iter()
        .map(|key| (key,&input[key])).collect::<BTreeMap<_, _>>();
    let identity = json!({"schema":"tracewave.native-result-comparison/0.1","version":env!("CARGO_PKG_VERSION"),
        "sources":{"network_page/compare.rs":sha256(include_bytes!("network_page/compare.rs")),
            "network_page.rs":sha256(include_bytes!("network_page.rs"))}});
    let mathematical_input = json!({"operation":"result.compare",
        "inputs":{"left":left.dataset,"right":right.dataset,"parameters":parameters}});
    let raw = canonical_bytes(&mathematical_input)?;
    if raw.len() > 8 * 1024 * 1024
    {
        return Err(Error::Resource("복소 비교 입력이 8 MiB를 초과했습니다."));
    }
    Ok(json!({"schema":"rfad.host-execution/0.1","operation":"result.compare","input_sha256":sha256(&raw),
        "identity_hash":canonical_hash(&identity)?,"result_hash":canonical_hash(compared)?}))
}
