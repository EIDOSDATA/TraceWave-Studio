//! @brief 제조업체 원문 적층의 실제 층 위치와 물성 관측을 연결한다.

use super::{Error, Result, SelectionReader, Value, selection::ObservationRow, template_rows::TemplateRow};
use crate::canonical::catalog_bytes;
use std::collections::BTreeMap;

pub(super) enum LayerMatch<'a>
{
    Records(Vec<&'a ObservationRow>),
    Missing(&'static str),
    Unsupported(&'static str),
}

/// @brief OSH Park가 게시한 2층 코어만 관측 자체를 층에 대응시킨다.
pub(super) fn observation_match(record: &ObservationRow) -> LayerMatch<'_>
{
    let raw = &record.raw;
    if record.publisher == "OSH Park" && raw["manufacturer"] == "OSH Park" && raw["stackup_id"] == "OSH_2L_1.6"
        && raw["record_kind"] == "published_stackup_layer" && raw["material_form"] == "core" && raw["layer"] == "L1-L2"
        && raw["dataset_role"] == "fabricator_published_parameter"
    {
        return LayerMatch::Records(vec![record]);
    }
    LayerMatch::Unsupported("이 관측만으로 정확한 기판 유전체 층을 연결할 수 없습니다.")
}

#[derive(Clone, Copy)]
enum Family
{
    Jlc,
    Pcbway,
}

impl Family
{
    fn read(template: &TemplateRow) -> Option<Self>
    {
        match (template.publisher.as_str(),template.kind.as_str())
        {
            ("JLCPCB","jlc_named_template") => Some(Self::Jlc),
            ("PCBWay","pcbway_published_template") => Some(Self::Pcbway),
            _ => None,
        }
    }

    fn collection(self) -> &'static str
    {
        match self
        {
            Self::Jlc => "basicDataList",
            Self::Pcbway => "rows",
        }
    }

    fn matches(self, template: &TemplateRow, component: &TemplateRow, order: usize, record: &Value) -> bool
    {
        let value = &component.raw;
        let key = template.template_key.as_deref();
        match self
        {
            Self::Jlc =>
            {
                let Some(index) = template.source_pointer.strip_prefix("/body/list/")
                    .filter(|index| !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())) else
                {
                    return false;
                };
                let form = match value["material"].as_str()
                {
                    Some("Core") => "core",
                    Some("Prepreg") => "prepreg",
                    _ => return false,
                };
                let location = format!("; body.list[{index}].basicDataList[{order}]");
                record["manufacturer"] == "JLCPCB" && record["public_template_id"].as_str() == key
                    && record["layer_index"].as_u64() == Some(order as u64) && record["material_form"] == form
                    && value["materialName"].as_str().is_some_and(|name| record["material_name"] == name)
                    && record["source_file"] == template.source_path
                    && record["source_location"].as_str().is_some_and(|source| source.ends_with(&location))
            }
            Self::Pcbway =>
            {
                let form = match value[0].as_str()
                {
                    Some("CORE") => "core",
                    Some("PP") => "prepreg",
                    _ => return false,
                };
                let sequence = order + 1;
                record["manufacturer"] == "PCBWay" && record["stackup_id"].as_str() == key
                    && record["layer_sequence"].as_u64() == Some(sequence as u64) && record["material_form"] == form
                    && key.is_some_and(|key| record["source_location"] == format!("{key}; table row {sequence}"))
            }
        }
    }

    fn dk(self, raw: &Value) -> Option<f64>
    {
        match self
        {
            Self::Jlc => raw["dielectricConstant"].as_f64(),
            Self::Pcbway => pcbway_dk(raw[1].as_str()?),
        }
    }
}

/// @brief PCBWay 표의 단일 DK 항목에서 숫자 토큰 전체가 확인된 경우에만 값을 읽는다.
fn pcbway_dk(text: &str) -> Option<f64>
{
    let mut at_boundary = true;
    for (index, letter) in text.char_indices()
    {
        if at_boundary && matches!(letter,'D' | 'd')
        {
            let rest = &text[index..];
            let label = rest.get(..2).unwrap_or_default();
            if label.eq_ignore_ascii_case("dk")
                && let Some(raw) = rest[2..].trim_start().strip_prefix(':').and_then(|value| value.split_whitespace().next())
            {
                let digit_run = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
                let numeric = raw.split_once('.').map_or_else(|| digit_run(raw), |(whole,fraction)| digit_run(whole) && digit_run(fraction));
                if numeric
                {
                    return raw.parse().ok();
                }
            }
        }
        at_boundary = letter.is_whitespace();
    }
    None
}

/// @brief 제조사가 지정한 템플릿과 색인의 동일 출처 관측만 읽는다.
pub(super) fn native_observations(reader: &mut SelectionReader, template: &TemplateRow) -> Result<Vec<ObservationRow>>
{
    if let Some((_,stackup)) = Family::read(template).zip(template.stackup_id.as_deref())
    {
        return reader.stackup_observations(stackup,&template.publisher,&template.source_id);
    }
    Ok(Vec::new())
}

/// @brief 원문 후보를 층별로 보존하며 중복은 제안 단계에서 표시한다.
pub(super) fn native_matches<'a>(template: &TemplateRow, components: &[TemplateRow], records: &'a [ObservationRow],
    layers: &[Value]) -> Result<BTreeMap<String,LayerMatch<'a>>>
{
    let dielectric = layers.iter().filter(|layer| layer["role"] == "dielectric")
        .filter_map(|layer| layer["key"].as_str());
    let Some(family) = Family::read(template).filter(|_| template.stackup_id.is_some()) else
    {
        let reason = if template.kind == "jlc_user_defined_template"
        {
            "사용자 정의 템플릿은 고정 제작 사양이 아니며 연결된 물성 관측이 없습니다. 원문 표시값을 자동 채택하지 않았습니다."
        }
        else
        {
            "고정 공개 적층에 정확히 대응하는 물성 관측을 지원하지 않습니다."
        };
        return Ok(dielectric.map(|key| (key.to_owned(),LayerMatch::Unsupported(reason))).collect());
    };
    let originals = template.raw[family.collection()].as_array().ok_or(Error::Schema("적층 원문의 구성 행 배열이 없습니다."))?;
    let mut indexed = BTreeMap::new();
    for component in components
    {
        let order = component.order.filter(|&order| order < originals.len())
            .ok_or(Error::Integrity("적층 구성 행의 원문 순서가 올바르지 않습니다."))?;
        if component.parent.as_deref() != Some(template.id.as_str())
        {
            return Err(Error::Integrity("적층 구성 행이 다른 템플릿에 속합니다."));
        }
        if component.stackup_id != template.stackup_id || component.publisher != template.publisher
            || component.source_id != template.source_id || component.source_path != template.source_path
            || component.source_sha256 != template.source_sha256
        {
            return Err(Error::Integrity("적층 구성 행과 부모의 출처가 다릅니다."));
        }
        if component.source_pointer != format!("{}/{}/{order}",template.source_pointer,family.collection())
            || catalog_bytes(&component.raw)? != catalog_bytes(&originals[order])?
        {
            return Err(Error::Integrity("적층 구성 행의 위치 또는 원문이 부모 템플릿과 다릅니다."));
        }
        if indexed.insert(order,component).is_some()
        {
            return Err(Error::Integrity("적층 원문의 구성 행 순서가 중복됩니다."));
        }
    }
    Ok(dielectric.map(|key| (key.to_owned(), match_layer(key, family, template, &indexed, records))).collect())
}

fn match_layer<'a>(key: &str, family: Family, template: &TemplateRow, indexed: &BTreeMap<usize,&TemplateRow>,
    records: &'a [ObservationRow]) -> LayerMatch<'a>
{
    let order = key.strip_prefix("component:").and_then(|key| key.strip_suffix(":dielectric").unwrap_or(key).parse::<usize>().ok());
    let Some((order,component)) = order.and_then(|order| indexed.get(&order).map(|component| (order,*component))) else
    {
        return LayerMatch::Missing("유전체 층과 원문 구성 행을 정확히 연결할 수 없습니다.");
    };
    let candidates: Vec<_> = records.iter().filter(|row| family.matches(template,component,order,&row.raw)).collect();
    match candidates.as_slice()
    {
        [] => LayerMatch::Missing("같은 적층과 원문 층의 물성 관측이 없습니다. 직접 입력할 수 있습니다."),
        [only] if !numeric_match(&only.raw["dk"], family.dk(&component.raw)) =>
            LayerMatch::Unsupported("원문 층과 정리된 관측의 Dk가 달라 자동 제안하지 않았습니다."),
        _ => LayerMatch::Records(candidates),
    }
}

fn numeric_match(raw: &Value, expected: Option<f64>) -> bool
{
    expected.map_or_else(|| raw.is_null(), |expected| raw.as_f64() == Some(expected))
}
