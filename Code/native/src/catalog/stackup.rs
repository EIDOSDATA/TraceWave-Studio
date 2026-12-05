//! @brief 특정 층과 연결된 공개 관측에서 적층 초안과 원문 근거를 만든다.

use super::*;

pub(super) const DRAFT: &str = "rfad.pcb-stackup-draft/0.1";

#[derive(Clone, Copy)]
pub(crate) struct StackupSource<'a>
{
    pub catalog: &'a str,
    pub(super) id: &'a str,
    pub(super) template: bool,
}

impl Catalog
{
    /// @brief 명시한 카탈로그 개정에 고정한 제조업체 적층 초안을 조회한다.
    pub fn stackup_draft(&self, source: &Value) -> Result<Value>
    {
        let source = stackup_source(source)?;
        let mut reader = self.selection_reader(source.catalog)?;
        reader.stackup_draft(source)
    }
}

pub(crate) fn stackup_source(source: &Value) -> Result<StackupSource<'_>>
{
    if !source.as_object().is_some_and(|source| source.len() == 3
        && ["catalog_id", "entity", "id"].iter().all(|field| source.contains_key(*field)))
    {
        return Err(Error::Schema("적층 초안에는 카탈로그 개정과 명시적인 출처가 필요합니다."));
    }
    let template = match source["entity"].as_str()
    {
        Some("observations") => false,
        Some("native_templates") => true,
        _ => return Err(Error::Unsupported("적층 초안에는 원시 템플릿 또는 명시적인 관측이 필요합니다.")),
    };
    let catalog = source["catalog_id"].as_str().ok_or(Error::Schema("카탈로그 개정 ID가 필요합니다."))?;
    let id = source["id"].as_str().ok_or(Error::Schema("적층 관측의 ID가 필요합니다."))?;
    check_text(catalog, 256, false)?;
    check_text(id, 256, false)?;
    Ok(StackupSource {catalog,id,template})
}

impl SelectionReader
{
    pub(crate) fn stackup_draft(&mut self, source: StackupSource<'_>) -> Result<Value>
    {
        if source.template
        {
            self.native_draft(source.id)
        }
        else
        {
            self.observation_draft(source.id)
        }
    }
    /// @brief 공개 2층 코어 관측의 미정 동박 두께와 실제 유전체 원문을 보존한다.
    pub(crate) fn observation_draft(&mut self, id: &str) -> Result<Value>
    {
        let row = self.complete_row(true, id)?;
        let source = self.observation_source(&row)?;
        let evidence = self.capture_complete(true, id, &row)?;
        let catalog = &self.catalog()["catalog_id"];
        let identity = format!("draft:{}", sha256(&canonical_bytes(&json!(["draft",DRAFT,catalog,"observations",id,row.digest]))?));
        let mut layers = Vec::new();
        let mut issues = Vec::new();
        let raw = &row.raw;
        if row.publisher == "OSH Park" && raw["stackup_id"] == "OSH_2L_1.6" && raw["record_kind"] == "published_stackup_layer"
            && raw["material_form"] == "core" && raw["layer"] == "L1-L2" && raw["dataset_role"] == "fabricator_published_parameter"
        {
            let thickness = raw["thickness_mm"].as_f64().filter(|value| value.is_finite() && *value > 0.0);
            layers.push(layer("bottom", "L2", "conductor", None, "copper_thickness_not_in_observation", &evidence, 2));
            layers.push(layer("core", "Core", "dielectric", thickness, "published_dielectric_layer_mm", &evidence, 1));
            layers.push(layer("top", "L1", "conductor", None, "copper_thickness_not_in_observation", &evidence, 0));
            issues.push(issue("copper_finished_thickness_unknown", "이 관측에는 동박의 완성 두께가 없어 미정으로 남겼습니다.",
                &["top","bottom"], "warning"));
            if thickness.is_none()
            {
                issues.push(issue("dielectric_thickness_missing", "사용할 수 있는 양의 유전체 두께가 없습니다.", &["core"], "warning"));
            }
        }
        else
        {
            issues.push(issue("observation_not_complete_two_layer_stackup",
                "이 관측만으로 전체 층수와 순서를 확정할 수 없습니다. 층을 직접 정의하십시오.", &[], "blocker"));
        }
        issues.push(issue("material_properties_unselected", "Dk, Df와 전도도는 자동 채택하지 않았습니다. 재료 조건을 별도로 선택하십시오.", &[], "warning"));
        issues.push(issue("finished_thickness_unverified", "원문 공칭 두께를 완성 기판 두께로 확정하지 않았습니다. 제조 조건을 확인하십시오.", &[], "warning"));
        let draft = json!({"schema":DRAFT,"id":identity,"catalog_id":catalog,"publisher":row.publisher,"template_id":null,"record_id":id,
            "source_order":"top_to_bottom","layer_order":"bottom_to_top","nominal_thickness_mm":null,
            "thickness_convention":"source_nominal_unverified","layers":layers,"issues":issues,"evidence_ids":[source,evidence]});
        if canonical_bytes(&draft)?.len() > 128 * 1024
        {
            return Err(Error::Resource("카탈로그 적층 초안의 응답 크기 상한을 초과했습니다."));
        }
        Ok(draft)
    }
}

fn layer(key: &str, name: &str, role: &str, thickness: Option<f64>, basis: &str, evidence: &str, order: usize) -> Value
{
    json!({"key":key,"name":name,"role":role,"thickness_mm":thickness,"status":if thickness.is_some() {"source_value"} else {"unresolved"},
        "thickness_basis":basis,"evidence_ids":[evidence],"thickness_source_pointer":thickness.map(|_| "/thickness_mm"),
        "thickness_evidence_id":thickness.map(|_| evidence),"source_order":order})
}

pub(super) fn issue(code: &str, message: &str, keys: &[&str], severity: &str) -> Value
{
    json!({"code":code,"severity":severity,"message":message,"layer_keys":keys})
}
