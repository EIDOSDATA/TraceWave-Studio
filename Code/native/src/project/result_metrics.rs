//! @brief 봉인된 방사 전력에서 공개 효율과 전력 표를 기록 주파수별로 구성한다.

pub(super) mod efficiency;
#[cfg(test)]
mod tests;

use crate::solver::RadiationObservations;
use crate::{Error, Result};
use serde_json::{Value, json};

const STATE: &str = "computed_unvalidated";
const POWER_UNIT: &str = "W*s^2";

const TABLE_FIELDS: [(&str,&str,&str,Option<&str>); 11] = [
    ("incident","입사 전력",POWER_UNIT,None),
    ("reflected","반사 전력",POWER_UNIT,None),
    ("accepted","수용 전력",POWER_UNIT,None),
    ("radiated","방사 전력",POWER_UNIT,None),
    ("radiation_efficiency","방사 효율","%",Some("accepted")),
    ("total_efficiency","총 효율","%",Some("incident")),
    ("directivity_dbi","최대 지향성","dBi",None),
    ("gain_dbi","최대 이득","dBi",None),
    ("realized_gain_dbi","최대 실현 이득","dBi",None),
    ("residual","전력 수지 잔차",POWER_UNIT,None),
    ("relative_residual","수용 전력 대비 잔차","%",Some("accepted")),
];

/// @brief 현재 선택의 원래 전력 자료가 있으면 펄스 전력과 효율을 표시한다.
pub(super) fn view(source: &Value, pin: &Value, states: Value, reference_scope: &Value,
    radiation: Option<(RadiationObservations,Value)>) -> Result<Value>
{
    let mut response = json!({"profile":"rfad.result-metrics/0.1","source":source,"pin":pin,"rows":[],"table_rows":[],
        "states":states,"source_refs":[],"warnings":[],"physics_validated":false,"status":"unavailable","interpolation":"none",
        "port_series_source":"result.page","power_unit":POWER_UNIT,"absolute_power_w":null});
    let Some((observations,reference)) = radiation else
    {
        let warning = if source["kind"] == "solver"
        {
            "선택한 계산의 효율 표본과 독립 손실은 미기록 상태입니다."
        }
        else
        {
            "선택한 자료는 복소 회로망을 포함합니다. 방사 효율에는 같은 계산의 NF2FF 기록이 필요합니다."
        };
        response["warnings"] = json!([warning]);
        return Ok(response);
    };
    let mut rows = Vec::with_capacity(observations.frames.len());
    let mut table = Vec::with_capacity(observations.frames.len()*TABLE_FIELDS.len());
    let mut warnings = vec!["펄스 Fourier 전력 단위는 W*s^2입니다. 연속파의 절대 전력은 미정입니다.",
        "효율 곡선은 기록한 주파수에 해당하며 표본 사이의 대역 성능은 미평가 상태입니다.",
        "개별 손실·제작·실측 정확도에는 각각 독립 검증이 필요합니다."];
    let mut overflow = false;
    for frame in observations.frames
    {
        let power = &frame.metrics;
        let values = ["incident_power_w_s2","accepted_power_w_s2","radiated_power_w_s2"].map(|key|
            power[key].as_f64().filter(|number| number.is_finite() && *number > 0.)
                .ok_or(Error::Integrity("방사 결과에 유효한 봉인 전력 수치가 필요합니다.")));
        let [incident,accepted,radiated] = values;
        let (incident,accepted,radiated) = (incident?,accepted?,radiated?);
        let total_efficiency = efficiency::total(radiated, incident);
        let total_state = if total_efficiency.is_some()
        {
            STATE
        }
        else
        {
            "overflow"
        };
        let mut reasons = vec!["독립 흡수 적분이 미기록 상태여서 개별 손실과 잔차는 미정입니다."];
        if power["power_balance_status"] == "requires_review"
        {
            reasons.push("전력 순서 또는 효율에 검토가 필요합니다. 원래 값이 표시됩니다.");
        }
        if total_state == "overflow"
        {
            reasons.push("총 효율이 숫자 표현 범위를 벗어났습니다. 원래 입사 전력과 방사 전력은 보존됩니다.");
        }
        let row = json!({"frequency_hz":frame.frequency_hz,"power_unit":POWER_UNIT,"absolute_power_w":null,
            "incident":incident,"reflected":incident-accepted,"accepted":accepted,"radiated":radiated,"independent_losses":[],
            "residual":null,"relative_residual":null,"radiation_efficiency":power["radiation_efficiency"],
            "total_efficiency":total_efficiency,"total_efficiency_state":total_state,
            "directivity_dbi":power["directivity_dbi"],"gain_dbi":power["gain_dbi"],"realized_gain_dbi":power["realized_gain_dbi"],
            "status":STATE,"numerical_balance_status":"not_recorded","power_order_status":power["power_balance_status"],
            "reasons":reasons,"source_refs":[reference]});
        for (key,label,unit,denominator) in TABLE_FIELDS
        {
            let source = row[key].as_f64();
            let mut item_state = if source.is_some() {STATE} else {"not_recorded"};
            let mut value = source;
            if unit == "%" && let Some(number) = source
            {
                value = (number*100.).is_finite().then_some(number*100.);
                if value.is_none()
                {
                    item_state = "overflow";
                }
            }
            if key == "total_efficiency" && total_state == "overflow"
            {
                item_state = total_state;
            }
            overflow |= item_state == "overflow";
            table.push(json!({"frequency_hz":frame.frequency_hz,"key":key,"label":label,"value":value,"unit":unit,
                "state":item_state,"denominator":denominator}));
        }
        rows.push(row);
    }
    if overflow
    {
        warnings.push("표현 범위를 초과한 수치는 별도 상태로 표시하며 원래 전력과 유한한 비율은 보존됩니다.");
    }
    response["reference_scope"] = reference_scope.clone();
    response["rows"] = json!(rows);
    response["table_rows"] = json!(table);
    response["source_refs"] = json!([reference]);
    response["warnings"] = json!(warnings);
    response["status"] = json!(STATE);
    Ok(response)
}
