//! @brief JLCPCB 복합 코어와 동박을 원문 위치가 검증된 적층 초안으로 변환한다.

use super::*;
use crate::canonical::catalog_bytes;
use crate::catalog::template_rows::projection;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn convert(reader: &mut SelectionReader, template: &TemplateRow, components: &[TemplateRow], draft: &mut NativeDraft) -> Result<()>
{
    let raw = &template.raw;
    let evidence = capture_fields(reader,draft,template,components)?;
    draft.nominal = positive(&raw["plateThickness"]);
    if template.kind == "jlc_user_defined_template"
    {
        draft.report("user_defined_template", "원문은 사용자 정의 템플릿이며 제조업체 고정 제작 사양이 아닙니다.", &[], "warning");
    }
    for (index, row) in components.iter().enumerate()
    {
        let raw = &row.raw;
        let evidence = evidence.get(&index).ok_or(Error::Integrity("JLC 구성 행의 원문 근거가 없습니다."))?;
        let key = format!("component:{index}");
        let dielectric = format!("{key}:dielectric");
        let material = raw["material"].as_str().unwrap_or_default();
        if material == "Copper"
        {
            let label = raw["layerName"].as_str().filter(|name| !name.is_empty()).unwrap_or(material);
            draft.layer(&key,label,"conductor",None,"copper_finished_thickness_unspecified",&[evidence],index,None)?;
            draft.report("copper_finished_thickness_unknown", "원문의 동박 수치는 보존했으나 도금 후 완성 두께인지 확인되지 않았습니다.", &[&key], "warning");
            continue;
        }
        if !matches!(material, "Core" | "Prepreg")
        {
            draft.report("unsupported_component", "지원하지 않는 원문 구성 요소가 있습니다. 전체 층 구성을 직접 정의하십시오.", &[], "blocker");
            continue;
        }
        let thickness = if raw["plateContainCopper"] != false || raw["materialName"].as_str().is_some_and(copper_in_name)
        {
            draft.report("copper_inclusion_unresolved", "유전체 수치에 동박이 포함되는지 확정할 수 없어 두께를 미정으로 남겼습니다.", &[&dielectric], "warning");
            None
        }
        else
        {
            let value = positive(&raw["dielectricThick"]);
            if value.is_none()
            {
                draft.report("dielectric_thickness_missing", "원문에 사용할 수 있는 양의 유전체 두께가 없습니다.", &[&dielectric], "warning");
            }
            value
        };
        let pointer = format!("/basicDataList/{index}/dielectricThick");
        let thickness_source = thickness.map(|_| (pointer.as_str(),evidence.as_str()));
        if material == "Core"
        {
            let faces = raw["layerName"].as_str().and_then(|name| name.split_once('/'))
                .filter(|(top,bottom)| layer_label(top) && layer_label(bottom));
            let Some((top,bottom)) = faces else
            {
                draft.report("core_faces_unidentified", "복합 코어의 양면 도체 이름이 명시되지 않았습니다. 층 구성을 직접 정의하십시오.", &[], "blocker");
                continue;
            };
            let top_key = format!("{key}:top");
            let bottom_key = format!("{key}:bottom");
            draft.layer(&top_key,top,"conductor",None,"core_copper_finished_thickness_unspecified",&[evidence],index,None)?;
            draft.layer(&dielectric,&format!("Core {}",index+1),"dielectric",thickness,
                if thickness.is_some() {"source_dielectric_excluding_copper"} else {"core_copper_inclusion_unresolved"},
                &[evidence],index,thickness_source)?;
            draft.layer(&bottom_key,bottom,"conductor",None,"core_copper_finished_thickness_unspecified",&[evidence],index,None)?;
            draft.report("copper_finished_thickness_unknown", "코어 양면 구리 수치는 근거로 남겼으나 완성 도체 두께로 자동 채택하지 않았습니다.", &[&top_key,&bottom_key], "warning");
        }
        else
        {
            draft.layer(&dielectric,&format!("Prepreg {}",index+1),"dielectric",thickness,
                if thickness.is_some() {"source_dielectric_excluding_copper"} else {"dielectric_thickness_unresolved"},
                &[evidence],index,thickness_source)?;
        }
    }
    if components.is_empty()
    {
        draft.report("empty_native_components", "원문 템플릿에 층 구성 행이 없습니다.", &[], "blocker");
    }
    draft.conductor_count(raw["plateLayerNumber"].as_u64().and_then(|count| usize::try_from(count).ok()));
    Ok(())
}

/// @brief 템플릿의 구성 행을 원본 배열에 대조하고 한 행의 근거를 같은 봉인 묶음에 둔다.
fn capture_fields(reader: &mut SelectionReader, draft: &mut NativeDraft, template: &TemplateRow, components: &[TemplateRow])
    -> Result<BTreeMap<usize,String>>
{
    let originals = template.raw["basicDataList"].as_array().filter(|values| values.len() == components.len())
        .ok_or(Error::Integrity("JLC 원본 템플릿과 구성 행 목록의 개수가 일치하지 않습니다."))?;
    let mut paths = strings(["/appointName","/receptionDisplayName","/plateLayerNumber","/plateThickness"]);
    let mut orders = Vec::new();
    let mut evidence = BTreeMap::new();
    for (index, (component,original)) in components.iter().zip(originals).enumerate()
    {
        verify_component(template,component,original,index)?;
        let fields: &[&str] = match component.raw["material"].as_str()
        {
            Some("Copper") => &["material","layerName","materialName","plateContainCopper","topConductorThick","botConductorThick"],
            Some("Prepreg") => &["material","materialName","plateContainCopper","dielectricThick"],
            Some("Core") => &["material","layerName","materialName","plateContainCopper","dielectricThick","topConductorThick","botConductorThick"],
            Some(_) => &["material","layerName","materialName"],
            None => &["material"],
        };
        let group: Vec<_> = fields.iter().map(|field| format!("/basicDataList/{index}/{field}")).collect();
        if !fits(&template.raw,group.iter())?
        {
            return Err(Error::Resource("JLC 구성 행의 필수 원문이 사본 크기 상한을 초과했습니다."));
        }
        if !fits(&template.raw,paths.iter().chain(&group))?
        {
            flush(reader,draft,template,&paths,&orders,&mut evidence)?;
            paths.clear();
            orders.clear();
        }
        paths.extend(group);
        orders.push(index);
    }
    if !paths.is_empty()
    {
        flush(reader,draft,template,&paths,&orders,&mut evidence)?;
    }
    Ok(evidence)
}

fn flush(reader: &mut SelectionReader, draft: &mut NativeDraft, template: &TemplateRow, paths: &[String], orders: &[usize],
    evidence: &mut BTreeMap<usize,String>) -> Result<()>
{
    let id = draft.capture(reader,template,paths)?;
    for &index in orders
    {
        evidence.insert(index,id.clone());
    }
    Ok(())
}

fn fits<'a>(raw: &Value, paths: impl Iterator<Item=&'a String>) -> Result<bool>
{
    let pointers: BTreeSet<_> = paths.map(String::as_str).collect();
    match projection(raw,&pointers)
    {
        Ok(_) => Ok(true),
        Err(Error::Resource(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

fn verify_component(template: &TemplateRow, component: &TemplateRow, original: &Value, index: usize) -> Result<()>
{
    if !component.raw.is_object() || component.order != Some(index)
    {
        return Err(Error::Schema("JLC 구성 행의 형식 또는 원래 순서가 다릅니다."));
    }
    if component.parent.as_deref() != Some(template.id.as_str()) || component.source_id != template.source_id
        || component.source_path != template.source_path || component.source_sha256 != template.source_sha256
        || component.source_pointer != format!("{}/basicDataList/{index}",template.source_pointer)
        || catalog_bytes(&component.raw)? != catalog_bytes(original)?
    {
        return Err(Error::Integrity("JLC 구성 행과 템플릿의 원문 위치 또는 내용이 다릅니다."));
    }
    Ok(())
}

fn positive(value: &Value) -> Option<f64>
{
    value.as_f64().filter(|value| value.is_finite() && *value > 0.0)
}

fn copper_in_name(name: &str) -> bool
{
    let lowered = name.to_ascii_lowercase();
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    lowered.match_indices("with copper").any(|(index, phrase)| {
        !lowered[..index].chars().next_back().is_some_and(word)
            && !lowered[index + phrase.len()..].chars().next().is_some_and(word)
    })
}
