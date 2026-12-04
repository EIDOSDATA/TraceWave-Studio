//! @brief 보존 시료와 교정 조건을 원래 값과 읽기용 단위로 표시한다.

use super::result_conditions::display_number;
use crate::{Error, Result};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

type Field = (&'static str, &'static str, &'static str);

pub(super) const SECTIONS: &[(&str, &[Field])] = &[
    ("specimen", &[
        ("identifier","시료 식별","text"), ("serial","일련 번호","text"), ("lot","제조 로트","text"),
        ("fabrication_revision","제작 개정","text"), ("assembly_revision","조립 개정","text"),
        ("mounting_cycle","장착 회차","positive_integer"), ("trim_notes","수정 이력","text"),
        ("design_snapshot","설계 스냅샷 근거","json"), ("delivered_materials","납품 물성 근거","json"),
    ]),
    ("acquisition", &[
        ("instrument","측정 장비","text"), ("serial","일련 번호","text"), ("firmware","펌웨어","text"),
        ("measured_at","실제 측정 일시","datetime"), ("timezone","시간대","text"),
        ("if_bandwidth_hz","IF 대역폭","positive_number"), ("averages","평균 횟수","positive_integer"),
        ("stimulus_power","측정 소스 전력","power"), ("setting_artifacts","장비 설정 원문","artifacts"),
    ]),
    ("calibration", &[
        ("method","교정 방식","text"), ("performed_at","교정 일시","datetime"), ("timezone","시간대","text"),
        ("kit_id","교정 키트","text"), ("standard_ids","교정 표준","texts"),
        ("certificate_refs","교정 성적서","artifacts"), ("port_ids","교정 포트","ports"),
        ("frequency_range_hz","교정 유효 대역","frequency_range"), ("reference_planes","교정 기준면","port_planes"),
        ("verification_notes","교정 재확인 기록","text"),
    ]),
    ("fixture", &[
        ("connector","커넥터","text"), ("cable","케이블","text"), ("fixture_id","지그 식별","text"),
        ("path_notes","실제 케이블 경로","text"), ("mounting_notes","장착 조건","text"),
        ("included_effects","포함 효과","texts"), ("corrected_effects","외부 보정 효과","texts"),
    ]),
    ("environment", &[
        ("temperature","온도","temperature"), ("humidity","습도","humidity"), ("enclosure","외함","text"),
        ("battery","배터리","text"), ("pose","측정 자세","text"), ("nearby_objects","주변 물체","texts"),
        ("physical_setup_snapshot","환경 구성 근거","json"),
    ]),
];
pub(super) const EVIDENCE: &[&str] = &["planned", "declared", "reported", "unknown"];
const FREQUENCY_UNITS: &[&str] = &["Hz", "kHz", "MHz", "GHz"];

/// @brief 원래 leaf와 표시 단위를 분리한 공개 양식을 생성한다.
pub(super) fn form(record: &Value, now: i64) -> Result<Value>
{
    let time = OffsetDateTime::from_unix_timestamp(now).map_err(|_| Error::Schema("측정 초안 시각이 범위를 벗어났습니다."))?
        .format(&Rfc3339).map_err(|_| Error::Schema("측정 초안 시각을 표시할 수 없습니다."))?
        .replace('Z', "+00:00");
    let fields = SECTIONS.iter().flat_map(|(section, fields)| fields.iter().map(move |field| (*section, field)))
        .map(|(section, (key, label, kind))| render_field(&record[section][*key], section, key, label, kind))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"draft_time_utc":time,"fields":fields,"default_changes":{"values":{},"quantities":{}},
        "data_classes":["unknown","measurement","synthetic_fixture"]}))
}

fn render_field(leaf: &Value, section: &str, key: &str, label: &str, kind: &str) -> Result<Value>
{
    let path = format!("{section}.{key}");
    let value = &leaf["value"];
    let units: &[&str] = match kind
    {
        "positive_number" | "frequency_range" => FREQUENCY_UNITS,
        "positive_integer" => &["1"],
        "power" => &["dBm", "W", "mW"],
        "temperature" => &["degC", "K"],
        "humidity" => &["%", "1"],
        _ => &[],
    };
    let peak = if kind == "frequency_range" {value[1].as_f64()} else {value.as_f64()};
    let unit = if matches!(kind, "positive_number" | "frequency_range") && !value.is_null()
    {
        Some(frequency_unit(peak.ok_or(Error::Integrity("보존한 측정 주파수 표시를 읽을 수 없습니다."))?).0)
    }
    else
    {
        value["unit"].as_str().or_else(|| units.first().copied())
    };
    let display = if value.is_null()
    {
        json!("")
    }
    else if !units.is_empty() && kind != "frequency_range"
    {
        let number = value.as_f64().or_else(|| value["number"].as_f64()).ok_or(Error::Integrity("보존한 측정 수량을 읽을 수 없습니다."))?;
        let scale = if kind == "positive_number" {frequency_unit(number).1} else {1.0};
        json!(display_number(number / scale))
    }
    else
    {
        json!(value.as_str())
    };
    let mut field = json!({"path":path,"label":label,"kind":kind,"original":leaf,"value":value,"units":units,
        "unit":unit,"text":display,"nullable":true,"evidence_choices":EVIDENCE});
    if kind == "frequency_range"
    {
        let scale = peak.map(frequency_unit).map_or(1.0, |(_, scale)| scale);
        let show = |index, endpoint| {
            let bound: &Value = &value[index];
            json!({"path":format!("{path}.{endpoint}"),"value":bound,"text":bound.as_f64().map_or_else(String::new,
                |hz| display_number(hz / scale)),"unit":unit,"units":units,"original_preserved":true})
        };
        field["range_display"] = json!({"start":show(0usize,"start"),"stop":show(1usize,"stop")});
    }
    Ok(field)
}

fn frequency_unit(hz: f64) -> (&'static str, f64)
{
    [("GHz",1e9),("MHz",1e6),("kHz",1e3)].into_iter().find(|(_, scale)| hz >= *scale).unwrap_or(("Hz",1.0))
}
