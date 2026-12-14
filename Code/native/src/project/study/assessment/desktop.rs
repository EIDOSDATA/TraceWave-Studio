//! @brief 저장한 방사 판정에 연결된 원본 HDF5와 포트 파형, 당시 허용차가 같은지 확인한다.

use super::Project;
use crate::project::solver_view::radiation_paths;
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use uuid::Uuid;

impl Project
{
    /// @brief 게시된 격자 연구만 원래 허용차로 대조한다. 저장이나 새 판정의 발행은 하지 않는다.
    /// @param id 선택한 완료 연구의 식별자다.
    /// @return 봉인된 판정과 같은 경우에만 사례별 NF2FF 원문 해시를 제공한다.
    pub fn desktop_radiation_evidence(&self, id: Uuid) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::MissingArtifact("저장한 방사 연구가 없습니다."))?;
        let original = self.read_study_assessment(study)?
            .ok_or(Error::MissingArtifact("저장 당시 판정 파일이 없습니다."))?;
        let pairs = original["comparisons"].as_array()
            .ok_or(Error::Integrity("게시된 인접 격자 비교가 없습니다."))?;
        if !study.specification["radiation_profile"].is_object() || pairs.is_empty()
            || pairs.len() + 1 != study.cases.len() || pairs.iter().any(|pair| !pair["radiation"].is_object())
            || !original["reference_radiation_budget"].is_object()
        {
            return Err(Error::MissingArtifact("게시된 인접 방사 비교와 기준 수지가 함께 필요합니다."));
        }

        let checked = self.build_study_assessment(study)?;
        if canonical_bytes(&checked)? != canonical_bytes(&original)?
        {
            return Err(Error::Integrity("봉인한 원본을 당시 기준으로 대조한 수치가 게시된 판정과 다릅니다."));
        }
        let mut hashes = Vec::with_capacity(study.cases.len());
        for case in &study.cases
        {
            let run = case.result_id.ok_or(Error::MissingArtifact("연구의 완료 실행이 없습니다."))?;
            let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(self.completed_solver_job(run)?)?)?;
            let hash = checked_radiation_files(&manifest)?;
            hashes.push(json!({"run": run, "sha256": hash}));
        }
        Ok(json!({"study_id": id, "assessment": study.assessment, "files": hashes}))
    }
}

/// @brief 방사장과 두 포트 파형을 각 한 건으로 제한하고 PCB 변환의 완료 기록까지 대조한다.
fn checked_radiation_files(manifest: &Value) -> Result<&str>
{
    let [field, voltage, current] = radiation_paths(manifest);
    let files = manifest["artifacts"].as_array().ok_or(Error::MissingArtifact("방사 원본 목록이 없습니다."))?;
    let unique = |uri: &str| -> Result<&str>
    {
        let mut found = files.iter().filter(|entry| entry["uri"] == uri);
        let hash = found.next().and_then(|entry| entry["sha256"].as_str())
            .ok_or(Error::MissingArtifact("방사장 또는 포트 파형의 SHA-256이 없습니다."))?;
        if found.next().is_some()
        {
            return Err(Error::Integrity("같은 이름의 방사장 또는 포트 파형이 중복되었습니다."));
        }
        Ok(hash)
    };
    let hash = unique(field)?;
    unique(voltage)?;
    unique(current)?;
    if field.starts_with("excitation-")
    {
        let transform = &manifest["runs"][0]["radiation_transform"];
        if transform["state"] != "completed" || transform["hdf5_sha256"] != hash
        {
            return Err(Error::Integrity("방사 변환의 완료 기록이 NF2FF 원본과 다릅니다."));
        }
    }
    Ok(hash)
}

#[cfg(test)]
mod tests
{
    use super::{checked_radiation_files, json, radiation_paths};

    /// @brief 파형의 중복·누락과 다른 HDF5에 대한 변환 완료를 거부한다.
    #[test]
    fn radiation_requires_unique_sources_and_matching_transform()
    {
        let paths = radiation_paths(&json!({}));
        let files = paths.map(|uri| json!({"uri":uri,"sha256":"same"}));
        let mut manifest = json!({"artifacts":files, "runs":[{"radiation_transform":{"state":"completed","hdf5_sha256":"same"}}]});
        assert_eq!(checked_radiation_files(&manifest).unwrap(), "same");
        for file in files
        {
            let mut copy = manifest.clone();
            copy["artifacts"].as_array_mut().unwrap().push(file);
            assert!(checked_radiation_files(&copy).is_err());
        }
        manifest["runs"][0]["radiation_transform"]["hdf5_sha256"] = json!("other");
        assert!(checked_radiation_files(&manifest).is_err());
        manifest["runs"][0]["radiation_transform"]["hdf5_sha256"] = json!("same");
        manifest["artifacts"].as_array_mut().unwrap().pop();
        assert!(checked_radiation_files(&manifest).is_err());
    }
}
