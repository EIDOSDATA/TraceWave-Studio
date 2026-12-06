//! @brief 완료한 openEMS 실행의 불변 수치와 동일 실행 효율을 공통 자료에 고정한다.

use super::*;

const SCHEMA: &str = "tracewave.native-solver-projection/0.1";
const RAW_FILE: &str = "solver-result.json";

pub(super) fn validate_parameters(input: &Value) -> Result<()>
{
    if input.as_object().is_none_or(|fields| fields.len() != 2 || !fields.contains_key("name") || !fields.contains_key("artifact_id"))
    {
        return Err(Error::Schema("해석 자료 등록에는 이름과 완료 해석 ID가 필요합니다."));
    }
    solver_id(&input["artifact_id"])?;
    Ok(())
}

pub(in crate::project) fn is_native_projection(entry: &Value) -> bool
{
    entry["kind"] == "solver" && entry["raw"]["uri"].as_str().is_some_and(|uri| uri.rsplit('/').next() == Some(RAW_FILE))
}

impl Project
{
    /// @brief 검토한 완료 해석을 등록하고 바로 열 수 있는 고정 자료 선택을 반환한다.
    pub fn apply_solver_projection_review(&mut self, input: &Value, review: &str, command: Uuid) -> Result<Value>
    {
        if input["operation"] != "solver"
        {
            return Err(Error::Unsupported("완료 해석 자료 등록에 해당하는 후보를 선택하십시오."));
        }
        let (id,revision) = self.apply_reviewed_network_record(input,review,command,b"tracewave-solver-projection")?;
        Ok(json!({"kind":"network","dataset_id":id,"revision_id":revision,"snapshot_id":null}))
    }

    pub(super) fn prepare_solver_projection(&self, document: &Value, parameters: &Value, base: &str)
        -> Result<Candidate<NetworkCandidate>>
    {
        if let Err(problem) = checked_name(&parameters["name"],"name")
        {
            return Ok(Err(problem));
        }
        match self.solver_projection_candidate(document,parameters,base)
        {
            Ok(candidate) => Ok(Ok(candidate)),
            Err(Error::MissingArtifact(message)) => Ok(Err(Problem::new("E_MISSING_ARTIFACT",message,"artifact_id"))),
            Err(Error::Integrity(message)) => Ok(Err(Problem::new("E_HASH",message,"artifact_id"))),
            Err(Error::Resource(message)) => Ok(Err(Problem::new("E_RESOURCE",message,"artifact_id"))),
            Err(Error::Unsupported(message)) => Ok(Err(Problem::new("E_UNSUPPORTED",message,"artifact_id"))),
            Err(Error::Conflict(message)) => Ok(Err(Problem::new("E_CONFLICT",message,"artifact_id"))),
            Err(Error::Version(message)) => Ok(Err(Problem::new("E_VERSION",message,NETWORK_LIBRARY))),
            Err(error) => Err(error),
        }
    }

    fn solver_projection_candidate(&self, document: &Value, parameters: &Value, base: &str) -> Result<NetworkCandidate>
    {
        let run = solver_id(&parameters["artifact_id"])?;
        let job = self.completed_solver_job(run)?;
        let event = job.events.last().ok_or(Error::Integrity("완료 해석에 게시 이벤트가 없습니다."))?;
        let result = &event["operation_result"];
        let network = self.verified_solver_dataset(job,result)?;
        let table = NetworkPage::decode(&network)?;
        let descriptor = table.descriptor(&network);
        let power = if descriptor["port_ids"].as_array().is_some_and(|ports| ports.len() == 1)
        {
            self.solver_power_metrics(run)?
        }
        else
        {
            None
        };
        let summary = power.map(|(observations,reference)| {
            let rows = observations.frames.iter().map(|frame| {
                let metrics = &frame.metrics;
                json!({"frequency_hz":frame.frequency_hz,"incident_power_w_s2":metrics["incident_power_w_s2"],
                    "radiated_power_w_s2":metrics["radiated_power_w_s2"],"radiation_efficiency":metrics["radiation_efficiency"]})
            }).collect::<Vec<_>>();
            json!({"physics_validated":false,"absolute_power_w":null,"power_unit":"W*s^2",
                "first_excitation_port":descriptor["port_ids"][0],"source":reference,"metrics":rows})
        });
        let bundle = json!({"schema":SCHEMA,"project_id":self.id(),"artifact_id":run,"snapshot":result["snapshot"],
            "normalized_result":result["normalized_result"],"network":network,"radiation_summary":summary});
        verify_bundle(&bundle,self.id())?;
        let seed = canonical_hash(&json!({"base":base,"operation":"solver","parameters":parameters}))?;
        let id = Uuid::new_v5(&self.id(),format!("network:{seed}").as_bytes());
        let path = self.api_path()?;
        let folder = format!("{path}/network/{id}");
        let raw_path = format!("{folder}/{RAW_FILE}");
        let raw = canonical_bytes(&bundle)?;
        if raw.len() > ARTIFACT_LIMIT
        {
            return Err(Error::Resource("해석 투영 원문의 저장 상한을 초과했습니다."));
        }
        let raw_reference = reference(&raw_path,&raw);
        let manifest = json!({"schema":"tracewave.native-solver-projection-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":[["network_import/solver_projection.rs",sha256(include_bytes!("solver_projection.rs"))],
                ["project/solver_view.rs",sha256(include_bytes!("../solver_view.rs"))],
                ["solver.rs",sha256(include_bytes!("../../solver.rs"))],
                ["solver/radiation/view.rs",sha256(include_bytes!("../../solver/radiation/view.rs"))]]});
        let manifest_raw = canonical_bytes(&manifest)?;
        let manifest_path = format!("{path}/host-calculation-sources/{}.json",sha256(&manifest_raw));
        let host = reference(&manifest_path,&manifest_raw);
        let dataset = projected_network(&bundle,&raw_reference,&host)?;
        let dataset_raw = canonical_bytes(&dataset)?;
        if dataset_raw.len() > 4 * 1024 * 1024
        {
            return Err(Error::Resource("정규 해석 복소 자료의 저장 상한을 초과했습니다."));
        }
        let hdf5 = table.encode_hdf5(&dataset,ARTIFACT_LIMIT)?;
        let dataset_path = format!("{folder}/dataset.json");
        let hdf5_path = format!("{folder}/normalized.h5");
        let entry = json!({"id":id,"name":parameters["name"],"created_revision":document["revision_id"],"kind":"solver",
            "dataset":reference(&dataset_path,&dataset_raw),"normalized_hdf5":reference(&hdf5_path,&hdf5),
            "raw":raw_reference,"inputs":[],"circuit_id":null,"diagnostics":null});
        let mut library = document["extensions"][NETWORK_LIBRARY].clone();
        if library.is_null()
        {
            library = json!({"schema":"rfad.network-library/0.1","datasets":[],"circuits":[],"assessments":[]});
        }
        if library["schema"] != "rfad.network-library/0.1"
        {
            return Err(Error::Version("지원하지 않는 네트워크 자료 버전입니다."));
        }
        let records = library["datasets"].as_array_mut().ok_or(Error::Integrity("복소 자료 목록의 원래 형식이 다릅니다."))?;
        if records.len() >= 32
        {
            return Err(Error::Resource("자료/회로/평가 목록은 종류별 최대 32개입니다."));
        }
        if records.iter().any(|entry| entry["id"] == json!(id))
        {
            return Err(Error::Conflict("해석 투영 자료 식별자가 중복됩니다."));
        }
        records.push(entry);
        records.sort_unstable_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        if canonical_bytes(&library)?.len() > 128 * 1024
        {
            return Err(Error::Resource("복소 자료 목록의 저장 상한을 초과했습니다."));
        }
        let output = json!({"record_id":id,"descriptor":table.descriptor(&dataset),"page":table.page([0,0],0,201)?,
            "assessment":null,"diagnostics":[],"engine":{"host_identity_hash":canonical_hash(&manifest)?,"host_source":host}});
        let files = BTreeMap::from([(raw_path,raw),(dataset_path,dataset_raw),(hdf5_path,hdf5),(manifest_path,manifest_raw)]);
        Ok(NetworkCandidate {library,output,files})
    }

    /// @brief 복원한 해석 투영이 최초 실행의 원문과 같은 축과 표본을 보존했는지 확인한다.
    pub(in crate::project) fn verify_native_solver_projection(&self, entry: &Value, dataset: &Value) -> Result<()>
    {
        let reference = projection_reference(entry)?;
        let raw = self.assessment_input_artifact(reference,ARTIFACT_LIMIT as u64)?;
        verify_bundle(&raw,self.id())?;
        if projected_network(&raw,reference,&dataset["provenance"]["host_source"])? != *dataset
        {
            return Err(Error::Integrity("해석 원문과 등록한 복소 투영이 다릅니다."));
        }
        Ok(())
    }
}

/// @brief 보존 URI의 원래 폴더 이름을 쓰되 원문과 정규 자료가 같은 등록 ID에 속하는지 확인한다.
fn projection_reference(entry: &Value) -> Result<&Value>
{
    let id: Uuid = serde_json::from_value(entry["id"].clone())
        .map_err(|_| Error::Integrity("등록한 해석 투영의 ID가 유효하지 않습니다."))?;
    let reference = &entry["raw"];
    let origin = reference["uri"].as_str().and_then(|uri| uri.strip_prefix("projects/"))
        .and_then(|uri| uri.split_once('/'));
    if origin.is_none_or(|(project, path)| project.is_empty() || path != format!("network/{id}/{RAW_FILE}")
        || entry["dataset"]["uri"] != format!("projects/{project}/network/{id}/dataset.json"))
    {
        return Err(Error::Integrity("해석 투영 원문과 정규 자료의 등록 경로가 다릅니다."));
    }
    Ok(reference)
}

fn solver_id(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|value| Uuid::parse_str(value).ok().filter(|id| id.to_string() == value))
        .ok_or(Error::Schema("완료 해석의 정규 UUID가 필요합니다."))
}

fn verify_bundle(bundle: &Value, project: Uuid) -> Result<()>
{
    let network = &bundle["network"];
    let provenance = &network["provenance"];
    let original = &bundle["normalized_result"];
    let snapshot = &bundle["snapshot"];
    let bytes = canonical_bytes(network)?;
    if bundle["schema"] != SCHEMA || bundle["project_id"] != json!(project) || snapshot["project_id"] != bundle["project_id"]
        || snapshot["revision_id"] != provenance["revision_id"] || provenance["project_id"] != bundle["project_id"]
        || provenance["run_id"] != bundle["artifact_id"] || original["bytes"] != bytes.len() || original["sha256"] != sha256(&bytes)
    {
        return Err(Error::Integrity("해석 투영의 설계, 원래 실행 또는 복소 표본 해시가 다릅니다."));
    }
    let summary = &bundle["radiation_summary"];
    if !summary.is_null() && (!network["port_ids"].as_array().is_some_and(|ports| ports.len() == 1 && ports[0] == summary["first_excitation_port"])
        || summary["physics_validated"] != false || summary["power_unit"] != "W*s^2" || !summary["absolute_power_w"].is_null())
    {
        return Err(Error::Integrity("같은 실행의 단일 포트 효율 근거가 다릅니다."));
    }
    Ok(())
}

fn projected_network(bundle: &Value, raw: &Value, host: &Value) -> Result<Value>
{
    let mut dataset = bundle["network"].clone();
    let provenance = dataset["provenance"].as_object_mut().ok_or(Error::Integrity("해석 복소 자료의 원래 출처가 없습니다."))?;
    provenance.insert("snapshot".to_owned(),bundle["snapshot"].clone());
    provenance.insert("normalized_source".to_owned(),raw.clone());
    provenance.insert("native_solver_projection".to_owned(),json!({"artifact_id":bundle["artifact_id"],
        "original_result":bundle["normalized_result"]}));
    provenance.insert("host_source".to_owned(),host.clone());
    let sources = dataset["source_refs"].as_array_mut().ok_or(Error::Integrity("해석 복소 자료의 출처 배열 형식이 다릅니다."))?;
    sources.push(json!(format!("solver artifact: {}",solver_id(&bundle["artifact_id"])?)));
    Ok(dataset)
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn projection_opens_after_project_folder_rename()
    {
        let temp = tempfile::tempdir().unwrap();
        let original = temp.path().join("등록한 설계");
        let copy = temp.path().join("이름을 바꾼 설계");
        let document = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
        let project = Project::create(&original, &document).unwrap();
        let id = Uuid::new_v4();
        let run = Uuid::new_v4();
        let network = json!({"provenance":{"project_id":project.id(),"revision_id":project.head(),"run_id":run},
            "source_refs":[]});
        let bundle = json!({"schema":SCHEMA,"project_id":project.id(),"artifact_id":run,
            "snapshot":{"project_id":project.id(),"revision_id":project.head()},
            "normalized_result":reference("기록된 실행",&canonical_bytes(&network).unwrap()),"network":network,"radiation_summary":null});
        let folder = format!("{}/network/{id}", project.api_path().unwrap());
        let raw_path = format!("{folder}/{RAW_FILE}");
        let bytes = canonical_bytes(&bundle).unwrap();
        let raw = reference(&raw_path, &bytes);
        let dataset = projected_network(&bundle, &raw, &Value::Null).unwrap();
        let entry = json!({"id":id,"raw":raw,"dataset":reference(&format!("{folder}/dataset.json"),&canonical_bytes(&dataset).unwrap())});
        fs::create_dir_all(original.join(&folder)).unwrap();
        fs::write(original.join(&raw_path), &bytes).unwrap();
        project.verify_native_solver_projection(&entry, &dataset).unwrap();
        drop(project);

        fs::rename(&original, &copy).unwrap();
        let project = Project::open(&copy).unwrap();
        project.verify_native_solver_projection(&entry, &dataset).unwrap();

        let mut wrong_record = entry.clone();
        wrong_record["id"] = json!(Uuid::new_v4());
        assert!(matches!(project.verify_native_solver_projection(&wrong_record, &dataset), Err(Error::Integrity(_))));
        let mut wrong_bundle = bundle;
        wrong_bundle["project_id"] = json!(Uuid::new_v4());
        let wrong_bytes = canonical_bytes(&wrong_bundle).unwrap();
        fs::write(copy.join(&raw_path), &wrong_bytes).unwrap();
        assert!(matches!(project.verify_native_solver_projection(&entry, &dataset), Err(Error::Integrity(_))));
        let mut wrong_project = entry;
        wrong_project["raw"] = reference(&raw_path, &wrong_bytes);
        assert!(matches!(project.verify_native_solver_projection(&wrong_project, &dataset), Err(Error::Integrity(_))));
    }
}
