//! @brief 게시한 기술 도면과 원래 종이 배치를 다시 읽어 새 검수 결과만 작성한다.

use super::*;
use super::publication::{FILE_LIMIT, PACKAGE_LIMIT, MANIFEST_SCHEMA, json_file};
use std::io::ErrorKind;

struct Source<'a>
{
    job: &'a Job,
    result: &'a Value,
    manifest_ref: &'a Value,
}

impl Project
{
    /// @brief 기존 STEP 확인 경로와 별도로 현재 프로젝트에 등록된 기술 도면을 식별한다.
    pub(crate) fn is_drawing_output(&self, id: Uuid) -> bool
    {
        self.state.jobs.values().any(|job| job.id == id && matches!(job.operation,Operation::DrawingBuild {..}))
    }

    pub(in crate::project) fn drawing_output_format(&self, id: Uuid) -> Option<DrawingFormat>
    {
        self.state.jobs.values().find(|job| job.id == id).and_then(|job| match &job.operation {
            Operation::DrawingBuild {input} => DrawingFormat::parse(&input["format"]),
            _ => None,
        })
    }

    /// @brief 재검수에 사용할 완료 작업과 발행 매니페스트의 고정 해시를 확인한다.
    pub(crate) fn check_drawing_reception(&self, id: Uuid, hash: &str) -> Result<()>
    {
        self.drawing_source(id,hash).map(|_| ())
    }

    fn drawing_source(&self, id: Uuid, hash: &str) -> Result<Source<'_>>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && job.state() == "completed"
            && matches!(job.operation,Operation::DrawingBuild {..}))
            .ok_or(Error::NotFound("현재 프로젝트의 완료한 기술 도면 발행 작업이 필요합니다."))?;
        let result = job.events.last().expect("완료한 발행의 마지막 이벤트").get("operation_result")
            .ok_or(Error::Integrity("완료한 기술 도면 발행의 결과 원문이 없습니다."))?;
        let manifest_ref = artifact(result,"manifest")?;
        if manifest_ref["sha256"] != hash
        {
            return Err(Error::Integrity("선택한 기술 도면 매니페스트의 해시가 다릅니다."));
        }
        let uri = format!("{}/artifacts/{}/manifest.json",self.api_path()?,job.run_id);
        if manifest_ref["uri"] != uri || manifest_ref["run_id"] != json!(job.run_id)
        {
            return Err(Error::Integrity("기술 도면 발행 작업에 등록한 매니페스트 위치가 다릅니다."));
        }
        self.read_artifact_reference(manifest_ref,1024*1024)?;
        Ok(Source {job,result,manifest_ref})
    }

    /// @brief 보존된 원래 벡터와 실제 출력 파일을 비교하고 별도 검수 보고서만 쓴다.
    pub(in crate::project) fn inspect_drawing(&self, run: Uuid, original: Uuid, digest: &str) -> Result<Value>
    {
        let source = self.drawing_source(original,digest)?;
        let Operation::DrawingBuild {input} = &source.job.operation else
        {
            return Err(Error::Integrity("재검수 원본 작업의 형식이 다릅니다."));
        };
        let format = DrawingFormat::parse(&input["format"]).ok_or(Error::Integrity("재검수할 원래 출력 형식이 없습니다."))?;
        let name = format.name();
        let manifest = self.drawing_json(source.manifest_ref)?;
        let snapshot = &source.result["snapshot"];
        let snapshot_id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        if manifest["schema"] != MANIFEST_SCHEMA || manifest["status"] != "generated_unverified"
            || manifest["profile"] != DRAWING_PROFILE || manifest["format"] != name || manifest["source_snapshot"] != *snapshot
            || manifest["run_id"] != json!(source.job.run_id) || self.registered_snapshot(snapshot_id)?.as_ref() != Some(snapshot)
        {
            return Err(Error::Integrity("저장한 기술 도면 매니페스트의 출처가 원본 발행과 다릅니다."));
        }
        let original_files = rows(&manifest["files"])?;
        let refs = rows(&source.result["artifacts"])?;
        if original_files.len()+1 != refs.len()
        {
            return Err(Error::Integrity("기술 도면 발행의 원본 파일 개수가 다릅니다."));
        }
        let total = original_files.iter().try_fold(0u64, |sum,row| {
            let bytes = row["bytes"].as_u64().filter(|size| (1..=FILE_LIMIT).contains(size))
                .ok_or(Error::Resource("기술 도면 파일이 파일 바이트 상한을 벗어났습니다."))?;
            sum.checked_add(bytes).ok_or(Error::Resource("기술 도면 패키지 크기 합계를 나타낼 수 없습니다."))
        })?;
        if total > PACKAGE_LIMIT
        {
            return Err(Error::Resource("기술 도면 파일이 패키지 바이트 상한을 초과했습니다."));
        }
        let sidecar_ref = artifact(source.result,"source")?;
        let verification_ref = artifact(source.result,"verification")?;
        let sidecar = self.drawing_json(sidecar_ref)?;
        let validation = self.drawing_json(verification_ref)?;
        let frozen = &sidecar["native_input"];
        let document = self.frozen_source(snapshot)?;
        if sidecar["schema"] != "rfad.exchange-sidecar/0.1" || sidecar["snapshot"] != *snapshot
            || sidecar["source_semantics"] != document || sidecar["verification"] != validation
            || validation != manifest["verification"] || validation != source.result["verification"]
            || sidecar["run_id"] != manifest["run_id"] || sidecar["profile"] != DRAWING_PROFILE || sidecar["format"] != name
            || sidecar["options"] != input["options"] || frozen["options"] != input["options"]
            || frozen["snapshot"] != *snapshot || frozen["source_hash"] != snapshot["content_hash"]
            || frozen["profile"] != DRAWING_PROFILE || frozen["format"] != name || frozen["producer"] != format.producer()
            || frozen["review_hash"] != input["review_hash"] || sidecar["input_sha256"] != canonical_hash(frozen)?
            || review_digest(snapshot,input,&frozen["pages"],&frozen["font"])? != input["review_hash"]
            || rows(&sidecar["files"])? != original_files.get(..original_files.len().saturating_sub(1)).unwrap_or_default()
        {
            return Err(Error::Integrity("도면 원문, 스냅샷, 도면 벡터 또는 검수 파일이 원래 접수와 다릅니다."));
        }
        let pages = rows(&frozen["pages"])?;
        let file_count = format.file_count(pages);
        if pages.is_empty() || pages.len() > 32 || original_files.len() != file_count+2
        {
            return Err(Error::Integrity("기술 도면 파일 목록이 원래 종이 쪽과 다릅니다."));
        }
        let parent = format!("{}/artifacts/{}",self.api_path()?,source.job.run_id);
        let folder = self.root.join(&parent);
        if !fs::symlink_metadata(&folder)?.file_type().is_dir() || folder.canonicalize()? != folder
            || fs::read_dir(&folder)?.collect::<std::io::Result<Vec<_>>>()?.len() != refs.len()
        {
            return Err(Error::Integrity("도면 재검수 원본 폴더와 파일 목록이 다릅니다."));
        }
        let mut readers = Vec::with_capacity(file_count);
        for (index,entry) in original_files.iter().enumerate()
        {
            let (name,kind) = if index < file_count {(format.page_file(index),"drawing")}
                else if index == file_count {("validation.json".to_owned(),"verification")}
                else {("sidecar.json".to_owned(),"source")};
            let uri = format!("{parent}/{name}");
            let asset = refs.iter().find(|asset| asset["uri"] == uri)
                .ok_or(Error::Integrity("도면 재검수의 원래 파일이 등록되지 않았습니다."))?;
            if entry["path"] != name || entry["role"] != kind || asset["role"] != kind || asset["bytes"] != entry["bytes"]
                || asset["sha256"] != entry["sha256"] || asset["media_type"] != entry["media_type"]
                || asset["snapshot_id"] != snapshot["snapshot_id"] || asset["run_id"] != manifest["run_id"]
                || !fs::symlink_metadata(self.root.join(&uri))?.file_type().is_file()
            {
                return Err(Error::Integrity("도면 매니페스트의 원래 파일 결합이 다릅니다."));
            }
            if index < file_count
            {
                readers.push(format.read(&self.read_artifact_reference(asset,FILE_LIMIT)?,pages,index,&frozen["font"])?);
            }
        }
        let mut report = json!({"schema":"rfad.exchange-verification/0.1","profile":DRAWING_PROFILE,"status":"passed_profile",
            "snapshot":snapshot,"original_job_id":original,"original_run_id":source.job.run_id,"source_manifest_sha256":digest,
            "reader":{"formats":readers,"separate_writer_and_reader_paths":true},"kernel_independent":false,
            "manufacturing_verified":false,"physics_verified":false,"recipient_application_verified":false});
        if let Some(review) = validation.get("annotation_review")
        {
            if pages.iter().find_map(|page| page.get("annotation_review")) != Some(review)
            {
                return Err(Error::Integrity("치수 검토가 봉인한 종이와 다릅니다."));
            }
            report["annotation_review"] = review.clone();
        }
        let file = json_file("verification-report.json","verification",&report)?;
        let target = format!("{}/artifacts/{run}",self.api_path()?);
        let path = self.owned_subfolder(&target)?.join("verification-report.json");
        let entry = file.artifact(&target,run,snapshot,format);
        match write_immutable(&path,&file.raw)
        {
            Ok(()) => (),
            Err(Error::Io(error)) if error.kind() == ErrorKind::AlreadyExists =>
            {
                if !fs::symlink_metadata(&path)?.file_type().is_file()
                    || self.read_artifact_reference(&entry,FILE_LIMIT)? != file.raw
                {
                    return Err(Error::Integrity("재시작 전에 게시한 도면 검수 보고서가 같은 요청과 다릅니다."));
                }
            }
            Err(error) => return Err(error),
        }
        Ok(json!({"profile":DRAWING_PROFILE,"format":name,"snapshot":snapshot,"original_job_id":original,"source_manifest_sha256":digest,
            "status":"generated_unverified","verification":report,"artifacts":[entry],"prepared_artifacts":[entry]}))
    }

    /// @brief 봉인된 발행 또는 재검수 JSON에서 실제 해시와 정규 형식을 대조한다.
    pub(crate) fn drawing_json(&self, reference: &Value) -> Result<Value>
    {
        let raw = self.read_artifact_reference(reference,FILE_LIMIT)?;
        let value = serde_json::from_slice(&raw)?;
        if canonical_bytes(&value)? != raw
        {
            return Err(Error::Integrity("기술 도면의 정규 저장 JSON과 참조가 다릅니다."));
        }
        Ok(value)
    }
}

fn artifact<'a>(result: &'a Value, role: &str) -> Result<&'a Value>
{
    let mut matches = rows(&result["artifacts"])?.iter().filter(|item| item["role"] == role);
    let chosen = matches.next().ok_or(Error::Integrity("기술 도면 패키지에 필요한 파일 역할이 없습니다."))?;
    if matches.next().is_some()
    {
        return Err(Error::Integrity("기술 도면 패키지의 파일 역할이 중복되었습니다."));
    }
    Ok(chosen)
}
