//! @brief 제조사 원시 템플릿을 근거가 있는 층과 검토 사항으로 변환한다.

use super::*;
use super::stackup::{DRAFT, issue};
use super::template_rows::TemplateRow;

mod jlc;

struct NativeDraft
{
    layers: Vec<Value>,
    issues: Vec<Value>,
    evidence: Vec<String>,
    nominal: Option<f64>,
}

impl SelectionReader
{
    pub(super) fn native_draft(&mut self, id: &str) -> Result<Value>
    {
        let (template, components) = self.template(id)?;
        self.native_draft_from(&template, &components)
    }

    /// @brief 이미 검증한 원문과 구성 행을 사용해 동일한 적층 초안을 조립한다.
    pub(super) fn native_draft_from(&mut self, template: &TemplateRow, components: &[TemplateRow]) -> Result<Value>
    {
        let id = &template.id;
        let source = self.capture_source(&template.source_id)?;
        let mut draft = NativeDraft {layers:Vec::new(),issues:Vec::new(),evidence:vec![source],nominal:None};
        if template.publisher == "JLCPCB" && matches!(template.kind.as_str(), "jlc_named_template" | "jlc_user_defined_template")
        {
            jlc::convert(self, template, components, &mut draft)?;
        }
        else if template.publisher == "PCBWay" && template.kind == "pcbway_published_template"
        {
            convert_pcbway(self, template, components, &mut draft)?;
        }
        else if template.kind == "we_altium_native_file"
        {
            convert_we(self, template, components, &mut draft)?;
        }
        else
        {
            draft.capture(self, template, &["/source_id".to_owned()])?;
            draft.report("unsupported_native_template", "이 원문 형식의 자동 층 구성을 지원하지 않습니다. 층을 직접 정의하십시오.", &[], "blocker");
        }
        draft.report("material_properties_unselected", "Dk, Df와 전도도는 자동 채택하지 않았습니다. 재료 조건을 별도로 선택하십시오.", &[], "warning");
        draft.report("finished_thickness_unverified", "원문 공칭 두께를 완성 기판 두께로 확정하지 않았습니다. 제조 조건을 확인하십시오.", &[], "warning");
        draft.layers.reverse();
        let catalog = &self.catalog()["catalog_id"];
        let identity = format!("draft:{}", sha256(&canonical_bytes(&json!([
            "draft",DRAFT,catalog,"native_templates",id,template.raw_sha256,
        ]))?));
        let result = json!({"schema":DRAFT,"id":identity,"catalog_id":catalog,"publisher":template.publisher,"template_id":id,"record_id":null,
            "source_order":"top_to_bottom","layer_order":"bottom_to_top","nominal_thickness_mm":draft.nominal,
            "thickness_convention":"source_nominal_unverified","layers":draft.layers,"issues":draft.issues,"evidence_ids":draft.evidence});
        if canonical_bytes(&result)?.len() > 128 * 1024
        {
            return Err(Error::Resource("카탈로그 적층 초안의 응답 크기 상한을 초과했습니다."));
        }
        Ok(result)
    }
}

impl NativeDraft
{
    fn capture(&mut self, reader: &mut SelectionReader, row: &TemplateRow, pointers: &[String]) -> Result<String>
    {
        let id = reader.capture_projection(row, pointers)?;
        if !self.evidence.contains(&id)
        {
            self.evidence.push(id.clone());
        }
        Ok(id)
    }

    fn report(&mut self, code: &str, message: &str, keys: &[&str], severity: &str)
    {
        self.issues.push(issue(code,message,keys,severity));
    }

    fn layer(&mut self, key: &str, name: &str, role: &str, thickness: Option<f64>, basis: &str, related: &[&str],
        order: usize, thickness_source: Option<(&str, &str)>) -> Result<()>
    {
        if self.layers.len() == 256
        {
            return Err(Error::Resource("제조사 적층 초안의 층 수 상한을 초과했습니다."));
        }
        self.layers.push(json!({"key":key,"name":name.chars().take(240).collect::<String>(),"role":role,"thickness_mm":thickness,
            "status":if thickness.is_some() {"source_value"} else {"unresolved"},"thickness_basis":basis,
            "evidence_ids":related,"thickness_source_pointer":thickness_source.map(|(pointer,_)| pointer),
            "thickness_evidence_id":thickness_source.map(|(_,evidence)| evidence),"source_order":order}));
        Ok(())
    }

    fn conductor_count(&mut self, expected: Option<usize>)
    {
        let Some(expected) = expected.filter(|value| *value > 0) else
        {
            self.report("copper_layer_count_unverified", "원문 전체 동박 층수를 확인할 수 없습니다. 층 구성을 직접 정의하십시오.", &[], "blocker");
            return;
        };
        let conductors: Vec<_> = self.layers.iter().filter(|layer| layer["role"] == "conductor").collect();
        if conductors.len() != expected
        {
            self.report("copper_layer_count_mismatch", "원문 동박 층수와 변환한 도체 층수가 다릅니다.", &[], "blocker");
        }
        else if conductors.iter().enumerate().any(|(index, layer)| {
            let name = layer["name"].as_str().unwrap_or_default();
            name.strip_suffix("-CU").unwrap_or(name) != format!("L{}",index+1)
        })
        {
            self.report("conductor_order_unverified", "원문 도체 이름이 위에서 아래로 연속하지 않습니다. 층 순서를 직접 확인하십시오.", &[], "blocker");
        }
    }
}

fn convert_pcbway(reader: &mut SelectionReader, template: &TemplateRow, components: &[TemplateRow], draft: &mut NativeDraft) -> Result<()>
{
    let raw = &template.raw;
    let group_evidence = draft.capture(reader, template, &strings(["/attributes","/column_headers","/post_lamination_groups"]))?;
    let attributes = &raw["attributes"];
    draft.nominal = decimal_mm(&attributes["boardthickness"]);
    let headers = &raw["column_headers"];
    let valid_units = headers[2] == "Thickness (mm)" && headers[3] == "Thickness after lamination(mm)";
    if !valid_units
    {
        draft.report("thickness_column_units_unverified", "원문 두께 열의 mm 및 압착 후 의미가 확인되지 않았습니다.", &[], "warning");
    }
    for row in components
    {
        let order = row.order.ok_or(Error::Integrity("PCBWay 원문 행의 순서가 없습니다."))?;
        let key = format!("component:{order}");
        let evidence = draft.capture(reader,row,&strings(["/0","/1","/2","/3"]))?;
        let related = [evidence.as_str(),group_evidence.as_str()];
        let Some(values) = row.raw.as_array().filter(|values| values.len() >= 3) else
        {
            draft.report("unsupported_component", "PCBWay 구성 행의 형식이 올바르지 않습니다.", &[], "blocker");
            continue;
        };
        let label = values[0].as_str().unwrap_or_default();
        if label.strip_suffix("-CU").is_some_and(layer_label)
        {
            draft.layer(&key,label,"conductor",None,"copper_finished_thickness_unspecified",&related,order,None)?;
            draft.report("copper_finished_thickness_unknown", "동박 원문 수치는 보존했으나 도금량 또는 완성 두께로 환산하지 않았습니다.", &[&key], "warning");
        }
        else if matches!(label,"PP"|"CORE")
        {
            let group = &raw["post_lamination_groups"][order.to_string()];
            let independent = group["rows"].as_u64() == Some(1) && group["start"].as_u64() == Some(order as u64);
            let mut thickness = if valid_units && independent {decimal_mm(&group["label"])} else {None};
            if thickness.is_some() && group["value"].as_f64() != thickness
            {
                thickness = None;
                draft.report("lamination_value_conflict", "압착 후 문자열과 수치가 일치하지 않아 두께를 미정으로 남겼습니다.", &[&key], "warning");
            }
            if !independent
            {
                draft.report("shared_lamination_total_unallocated", "여러 행의 압착 합계를 개별 층 두께로 나누거나 반복 적용하지 않았습니다.", &[&key], "warning");
            }
            else if thickness.is_none()
            {
                draft.report("dielectric_thickness_missing", "사용할 수 있는 개별 압착 후 유전체 두께가 없습니다.", &[&key], "warning");
            }
            let pointer = format!("/post_lamination_groups/{order}/value");
            draft.layer(&key,&format!("{label} {}",order+1),"dielectric",thickness,
                if thickness.is_some() {"individual_post_lamination_mm_headers_and_label_verified"} else {"post_lamination_thickness_unresolved"},
                &related,order,thickness.map(|_| (pointer.as_str(),group_evidence.as_str())))?;
        }
        else
        {
            draft.report("unsupported_component", "지원하지 않는 PCBWay 구성 행이 있습니다. 층 구성을 직접 정의하십시오.", &[], "blocker");
        }
    }
    if components.is_empty()
    {
        draft.report("empty_native_components", "원문 템플릿에 층 구성 행이 없습니다.", &[], "blocker");
    }
    let count = attributes["layers"].as_str().filter(|value| value.len() <= 3 && positive_digits(value))
        .and_then(|value| value.parse::<usize>().ok());
    draft.conductor_count(count);
    Ok(())
}

fn convert_we(reader: &mut SelectionReader, template: &TemplateRow, components: &[TemplateRow], draft: &mut NativeDraft) -> Result<()>
{
    draft.capture(reader,template,&strings(["/source_id","/file","/native_file_sha256","/revision_date","/dielectric_rows"]))?;
    draft.report("incomplete_native_layer_set", "WE 원자료는 유전체 행의 부분집합입니다. 완전한 도체 및 영역 순서를 직접 정의하십시오.", &[], "blocker");
    if let Some(component) = components.iter().find(|row| row.flags.contains("prefix_cross_layer_fields_present"))
    {
        draft.report("prefix_cross_layer_fields_present", "다른 층의 숫자 접두 필드가 혼입된 원자료가 있어 자동 층 속성으로 사용하지 않았습니다.", &[], "blocker");
        let mut paths = strings(["/layer_index","/raw_fields/NAME"]);
        if let Some(fields) = component.raw["raw_fields"].as_object()
        {
            paths.extend(fields.keys().filter(|key| key.starts_with(|ch: char| ch.is_ascii_digit())).take(2)
                .map(|key| format!("/raw_fields/{}",key.replace('~',"~0").replace('/',"~1"))));
        }
        draft.capture(reader,component,&paths)?;
    }
    Ok(())
}

fn decimal_mm(value: &Value) -> Option<f64>
{
    let value = value.as_str()?.trim();
    let digits = |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    let valid = value.split_once('.').map_or_else(|| digits(value), |(whole,fraction)| digits(whole) && digits(fraction));
    valid.then(|| value.parse::<f64>().ok()).flatten().filter(|number| number.is_finite() && *number > 0.0)
}

fn layer_label(value: &str) -> bool
{
    value.strip_prefix('L').is_some_and(positive_digits)
}

fn positive_digits(value: &str) -> bool
{
    value.starts_with(|ch: char| matches!(ch,'1'..='9')) && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn strings<const N: usize>(values: [&str;N]) -> Vec<String>
{
    values.into_iter().map(str::to_owned).collect()
}
