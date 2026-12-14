//! @brief 확인한 전계 단면을 새 연구의 입력으로 제안하고 사용자가 고친 한도만 등록한다.

use super::{Limits, Project, region};
use crate::canonical::sha256;
use crate::{Error, Result, canonical_hash, native_openems};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 같은 프로젝트와 영수증을 가진 다른 사본에서 이전 창의 입력을 재사용하지 않는다.
    fn adaptive_copy_hash(&self) -> String
    {
        sha256(self.root.as_os_str().as_encoded_bytes())
    }

    /// @brief 완료한 연구의 판정과 기준 전계를 다시 읽고 동일한 물리 영역의 실제 표본을 찾는다.
    /// @param study 근거를 확인한 기존 연구의 식별자다.
    /// @return 현재 편집 개정, 원본 개정, 검증한 선택과 기존 한도를 담은 읽기 전용 기준값이다.
    pub fn desktop_adaptive_seed(&self, study: Uuid) -> Result<Value>
    {
        let evidence = self.desktop_adaptive_evidence(study)?;
        let previous = self.state.studies.get(&study)
            .ok_or(Error::MissingArtifact("기준으로 선택한 연구가 없습니다."))?;
        let adaptive = &previous.specification["field_adaptive"];
        let source = &adaptive["seed"];
        let resolved = self.pinned_source(source, &adaptive["pin"])?;
        let run = resolved.producer(source)?
            .ok_or(Error::MissingArtifact("선택한 전계의 기준 실행이 없습니다."))?;
        let (_, plan) = self.sealed_pcb_result(run)?;
        let physical = &adaptive["physical_region"];
        let selection = self.select_physical_field(run, &plan, physical)?;
        let page = self.region_page(run, &selection)?;
        if plan["snapshot"] != previous.snapshot || page["source_ref"] != adaptive["seed_field"]
            || region::anchor(&page)? != *physical
        {
            return Err(Error::Integrity("기준 실행의 원문이나 전계 단면이 저장된 연구와 다릅니다."));
        }
        Ok(json!({
            "project_id": self.id(), "copy_hash": self.adaptive_copy_hash(),
            "source_memory_bytes": super::super::estimated_memory(&plan)?,
            "study_id": study, "name": previous.name, "assessment": evidence["assessment"],
            "expected_revision": self.head(), "source_revision": previous.snapshot["revision_id"],
            "source": source, "pin": adaptive["pin"], "selection": selection, "physical_region": physical,
            "seed_field": page["source_ref"], "limits": adaptive["limits"]
        }))
    }

    /// @brief 파일을 쓰지 않고 공개 전계 연구와 같은 이름 및 반복 예산 규칙을 적용한다.
    pub fn check_desktop_adaptive_limits(name: &str, limits: &Value) -> Result<()>
    {
        super::super::study_name(Some(name))?;
        if !limits.is_object()
        {
            return Err(Error::Schema("새 전계 연구의 반복 한도를 지정하세요."));
        }
        Limits::read(limits)?;
        Ok(())
    }

    /// @brief 최초 등록에만 기준 연구를 재검증하고 동일 요청에는 원래 연구의 영수증을 반환한다.
    /// @param seed 이 프로젝트 사본에서 확인한 원래 전계와 단면이다.
    /// @param name 사용자가 지정한 새 연구 이름이다.
    /// @param limits 사용자가 확인한 반복 횟수, 규칙 수, 메모리와 수치 변화 한도다.
    /// @param command 한 번의 등록 요청과 그 재전송에서 공유할 명령 식별자다.
    pub fn publish_desktop_adaptive_study(
        &mut self, seed: &Value, name: &str, limits: &Value, command: Uuid,
    ) -> Result<Value>
    {
        Self::check_desktop_adaptive_limits(name, limits)?;
        if seed["project_id"] != json!(self.id()) || seed["copy_hash"] != self.adaptive_copy_hash()
        {
            return Err(Error::Conflict("전계 단면을 확인한 프로젝트 사본이 다릅니다."));
        }
        let study: Uuid = serde_json::from_value(seed["study_id"].clone())?;
        let expected: Uuid = serde_json::from_value(seed["expected_revision"].clone())?;
        let specification = json!({
            "expected_revision": expected, "name": name, "limits": limits,
            "source": seed["source"], "pin": seed["pin"], "selection": seed["selection"]
        });
        let digest = canonical_hash(&json!({
            "method": "study.create_field", "context": {"project_id": self.id()},
            "input": specification, "desktop_seed": seed
        }))?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        if let Some(response) = self.check_field_study_key(command, &digest, now)?
        {
            return Ok(response);
        }
        if expected != self.head() || self.desktop_adaptive_seed(study)? != *seed
        {
            return Err(Error::Conflict("설계나 기준 연구가 바뀌었습니다. 전계 세분화 근거를 다시 확인하세요."));
        }
        let executable = native_openems()
            .ok_or(Error::Unsupported("연구를 등록하려면 네이티브 openEMS 실행 경로를 확인하세요."))?;
        self.register_field_study(command, digest, expected, &specification, Some(&executable), now)
    }
}
