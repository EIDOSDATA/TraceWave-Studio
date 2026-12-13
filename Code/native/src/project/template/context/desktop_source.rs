//! @brief 내장 카드와 선택 도체의 문헌 근거를 확인하고 채택 값과 현재 값을 조회한다.

use super::{Project, cards, preserved_origins, rows};
use crate::project::{editor_read::editor_value_label, project_evidence::display, read_limited};
use crate::{Error, Result, canonical::sha256};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const SOURCE_LIMIT: u64 = 32 * 1024 * 1024;

mod archive;
mod review;

impl Project
{
    /// @brief 도체 UUID에 해당하는 봉인 템플릿을 확인하고 당시 수량과 현재 수량을 비교한다.
    pub fn desktop_geometry_source(&self, revision: Uuid, geometry: Uuid) -> Result<Value>
    {
        if self.head() != revision
        {
            return Err(Error::Conflict("출처를 조회할 현재 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(revision)?;
        let selected = rows(&document["geometry"]).iter().find(|row| row["id"] == json!(geometry))
            .ok_or(Error::NotFound("출처를 확인할 도체가 현재 개정에 없습니다."))?;
        let origins = preserved_origins(&document)
            .map_err(|_| Error::Integrity("봉인한 템플릿 출처의 내용과 해시가 다릅니다."))?;
        let mut result = json!({"revision_id":revision,"geometry_id":geometry,"source_ref":selected["source_ref"]});
        if let Some(record) = origins.iter().find(|origin| rows(&origin["objects"]["geometry"]).iter()
            .any(|object| object["id"] == selected["id"]))
        {
            result["adoption"] = geometry_adoption(&document,record)?;
        }
        Ok(result)
    }

    /// @brief 현재 도체에서 부모 개정의 실제 편집을 봉인 결과와 같은 규칙으로 조회한다.
    pub fn desktop_geometry_history(&self, revision: Uuid, geometry: Uuid, offset: usize) -> Result<Value>
    {
        if self.head() != revision
        {
            return Err(Error::Conflict("변경 이력을 조회할 현재 개정이 바뀌었습니다."));
        }
        let document = self.read_revision(revision)?;
        if !rows(&document["geometry"]).iter().any(|row| row["id"] == json!(geometry))
        {
            return Err(Error::NotFound("변경 이력을 확인할 도체가 현재 개정에 없습니다."));
        }
        self.edit_history_page(&document, geometry, offset, true)
    }

    /// @brief 해당 부모 또는 자식 개정에서 원본과 채택 기록을 모두 검증한 문헌 도체의 해시만 돌려준다.
    pub(in crate::project) fn geometry_adoption_hash(document: &Value, geometry: Uuid) -> Result<Option<&str>>
    {
        let origins = preserved_origins(document)
            .map_err(|_| Error::Integrity("변경 이력에 있는 최초 출처의 내용과 해시가 다릅니다."))?;
        let mut records = origins.iter().filter(|record|
        {
            rows(&record["objects"]["geometry"]).iter().any(|shape| shape["id"] == json!(geometry))
        });
        let first = records.next();
        if records.next().is_some()
        {
            return Err(Error::Integrity("이력의 한 도체에 최초 출처가 두 개 이상 있습니다."));
        }
        Ok(first.and_then(|record| record["record_hash"].as_str()))
    }

    /// @brief 사용자가 고른 문헌 파일을 봉인한 PDF 해시와 대조한 뒤 열 경로를 반환한다.
    pub fn verify_desktop_geometry_source_pdf(&self, revision: Uuid, geometry: Uuid, path: &Path) -> Result<PathBuf>
    {
        let source = self.desktop_geometry_source(revision,geometry)?;
        verify_source_pdf(&source["adoption"]["evidence"], path)
    }

    /// @brief 후보 적용 전 현재 개정에서 고른 내장 카드의 원문 PDF를 대조한다.
    pub fn verify_desktop_template_source_pdf(&self, revision: Uuid, template_id: &str, path: &Path) -> Result<PathBuf>
    {
        verify_source_pdf(self.template_source_evidence(revision, template_id)?, path)
    }

    /// @brief 직접 PDF와 ZIP 내부 출처에 동일한 개정 및 내장 카드 선택 기준을 적용한다.
    fn template_source_evidence(&self, revision: Uuid, template_id: &str) -> Result<&'static Value>
    {
        if self.head() != revision
        {
            return Err(Error::Conflict("출처를 조회할 현재 개정이 바뀌었습니다."));
        }
        let card = cards().iter().find(|card| card["template_id"] == template_id)
            .ok_or(Error::Unsupported("지원하지 않는 템플릿입니다."))?;
        Ok(&card["evidence"])
    }
}

/// @brief 직접 보관한 PDF의 형식과 원문 해시를 확인한다. 압축 파일의 해시는 대신 쓰지 않는다.
fn verify_source_pdf(evidence: &Value, path: &Path) -> Result<PathBuf>
{
    Ok(read_source_pdf(evidence, path)?.0)
}

/// @brief 해시 대조와 사본 저장에서 동일한 PDF 바이트를 쓰고 파일을 다시 읽지 않는다.
fn read_source_pdf(evidence: &Value, path: &Path) -> Result<(PathBuf, Vec<u8>)>
{
    let digest = evidence["sha256"].as_str()
        .ok_or(Error::Unsupported("선택한 출처에 직접 검증할 PDF 해시가 없습니다."))?;
    let path = path.canonicalize()?;
    if !path.is_file() || !path.extension().and_then(|value| value.to_str()).is_some_and(|value| value.eq_ignore_ascii_case("pdf"))
    {
        return Err(Error::Schema("봉인 출처와 대조할 PDF 파일을 선택하십시오."));
    }
    let bytes = read_limited(&path, SOURCE_LIMIT)?;
    if !bytes.starts_with(b"%PDF-") || sha256(&bytes) != digest
    {
        return Err(Error::Integrity("선택한 PDF의 바이트가 저장된 출처 해시와 다릅니다."));
    }
    Ok((path, bytes))
}

/// @brief 템플릿의 입력 역할 UUID로 채택 시점과 현재 개정의 같은 매개변수를 찾는다.
fn geometry_adoption(document: &Value, record: &Value) -> Result<Value>
{
    let instance: Uuid = serde_json::from_value(record["id"].clone())?;
    let card = &record["card"];
    let fields: Vec<_> = rows(&card["input_fields"]).iter().filter_map(|field| {
        let key = field["key"].as_str()?;
        let id = super::super::geometry::object_id(instance,&format!("parameter:{key}"));
        let adopted = &record["inputs"][key];
        let original = &card["reference_inputs"][key]["quantity"];
        let current = document["parameters"].get(&id).map(|parameter| &parameter["quantity"]);
        let status = match current
        {
            None => "현재 개정에 없음",
            Some(value) if value != adopted => "채택 이후 변경",
            Some(_) => "채택 값 유지",
        };
        Some(json!({"label":field["label"],"parameter_id":id,"original":quantity_label(original),"adopted":quantity_label(adopted),
            "current":current.map_or_else(|| "현재 개정에 없음".to_owned(),quantity_label),"status":status}))
    }).collect();
    let estimate = record.get("initial_estimate").filter(|value| value.is_object()).map(|estimate| {
        json!({"recipe":estimate["recipe"],"frequency":quantity_label(&estimate["frequency"]),
            "length":quantity_label(&estimate["length"]),"user_assumption":estimate["request"]["assumption"],
            "conditions_verified":estimate["conditions_verified"]})
    });
    Ok(json!({"label":card["name"],"instance_id":instance,"base_revision":record["base_revision"],
        "source_hash":record["source_document_hash"],"record_hash":record["record_hash"],"source":card["source"],
        "evidence":card["evidence"],"assumptions":card["assumptions"],"limitations":card["limitations"],"values":fields,
        "estimate":estimate,"generated_geometry_count":rows(&record["objects"]["geometry"]).len(),
        "generated_port_count":rows(&record["objects"]["ports"]).len()}))
}

fn quantity_label(quantity: &Value) -> String
{
    let formatted = display(quantity);
    match formatted.rsplit_once(" / ")
    {
        Some((value,state)) => format!("{value} / {}",editor_value_label(state)),
        None => formatted,
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use std::fs;

    /// @brief 출처가 일치하는 파일만 허용하고 카드 선택 단계에서 개정과 원문을 보호한다.
    #[test]
    fn template_source_checks_revision_and_document_before_adoption()
    {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("원문 사본.PDF");
        let bytes = b"%PDF-1.4\n%%EOF\n";
        fs::write(&path, bytes).unwrap();
        let evidence = json!({"sha256": sha256(bytes)});
        assert_eq!(verify_source_pdf(&evidence, &path).unwrap(), path.canonicalize().unwrap());
        fs::write(&path, b"%PDF-1.5\n%%EOF\n").unwrap();
        assert!(matches!(verify_source_pdf(&evidence, &path), Err(Error::Integrity(_))));

        let revision = Uuid::new_v4();
        let document = json!({"schema_version": "rfad.project/0.6", "project_id": Uuid::new_v4(), "revision_id": revision});
        let project = Project::create(&folder.path().join("카드 조회"), &document).unwrap();
        let verify = |id, card| project.verify_desktop_template_source_pdf(id, card, &path);
        assert!(matches!(verify(Uuid::nil(), "literature.g001_nwp008_monopole"), Err(Error::Conflict(_))));
        assert!(matches!(verify(revision, "literature.g031_pca20006_arc"), Err(Error::Unsupported(_))));
        assert!(matches!(verify(revision, "literature.g001_nwp008_monopole"), Err(Error::Integrity(_))));
        assert_eq!(project.head(), revision);
    }
}
