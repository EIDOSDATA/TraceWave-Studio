//! @brief 고정 복소 자료와 목표를 읽어 한 평가 후보와 계산 근거를 만든다.

use super::*;
use crate::project::result_pages::summarize_target_assessment;

pub(super) fn validate_parameters(parameters: &Value) -> Result<()>
{
    if parameters.as_object().is_none_or(|fields| fields.len() != 4
        || ["name","dataset_id","target_id","context"].iter().any(|field| !fields.contains_key(*field)))
    {
        return Err(Error::Schema("평가의 이름, 자료, 목표와 명시 조건이 필요합니다."));
    }
    uuid(&parameters["dataset_id"])?;
    uuid(&parameters["target_id"])?;
    Ok(())
}

impl Project
{
    /// @brief GUI에서 다시 확인한 네트워크 평가 후보를 기존 개정 기록자로 게시한다.
    pub fn apply_network_assessment_review(&mut self, input: &Value, review: &str, command: Uuid) -> Result<Value>
    {
        if input["operation"] != "evaluate"
        {
            return Err(Error::Unsupported("목표 평가에 해당하는 후보를 선택하십시오."));
        }
        if !crate::archive::valid_digest(review)
        {
            return Err(Error::Integrity("정규 목표 평가 검토 SHA-256이 필요합니다."));
        }
        let mut apply = input.clone();
        apply["review_hash"] = json!(review);
        let request_key = Uuid::new_v5(&command,b"tracewave-network-assessment");
        let request_hash = canonical_hash(&json!({"method":"network.apply","input":apply}))?;
        self.reject_other_response_key(request_key,&request_hash,OffsetDateTime::now_utc().unix_timestamp())?;
        let receipt = self.commit_network_edit(PendingEdit {request_key,request_hash,command_id:command,revision_id:Uuid::new_v4(),
            changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:None},&apply)?;
        Ok(json!({"assessment_id":self.network_record_for_receipt(request_key)?,"revision_id":receipt.new_revision}))
    }

    pub(super) fn prepare_network_assessment(&self, document: &Value, parameters: &Value, base: &str)
        -> Result<Candidate<NetworkCandidate>>
    {
        if let Err(problem) = checked_name(&parameters["name"],"name")
        {
            return Ok(Err(problem));
        }
        match self.assessment_candidate(document,parameters,base)
        {
            Ok(candidate) => Ok(Ok(candidate)),
            Err(error) =>
            {
                let (kind,message) = match error
                {
                    Error::Schema(message) => ("E_SCHEMA",message),
                    Error::Conflict(message) => ("E_CONFLICT",message),
                    Error::Integrity(message) => ("E_HASH",message),
                    Error::MissingArtifact(message) => ("E_MISSING_ARTIFACT",message),
                    Error::Version(message) => ("E_VERSION",message),
                    Error::Resource(message) => ("E_RESOURCE",message),
                    Error::Unit(message) => ("E_UNIT",message),
                    Error::Unsupported(message) => ("E_UNSUPPORTED",message),
                    error => return Err(error),
                };
                Ok(Err(Problem::new(kind,message,"assessment")))
            }
        }
    }

    fn assessment_candidate(&self, document: &Value, parameters: &Value, base: &str) -> Result<NetworkCandidate>
    {
        let context = &parameters["context"];
        validate_context(context)?;
        let mut library = document["extensions"][NETWORK_LIBRARY].clone();
        if library.is_null()
        {
            return Err(Error::Conflict("현재 개정에 선택한 복소 자료가 없습니다."));
        }
        if library["schema"] != "rfad.network-library/0.1"
        {
            return Err(Error::Version("지원하지 않는 네트워크 자료 버전입니다."));
        }
        let records = library["assessments"].as_array().ok_or(Error::Integrity("목표 평가 목록의 원래 형식이 다릅니다."))?;
        if records.len() >= 32
        {
            return Err(Error::Resource("자료/회로/평가 목록은 종류별 최대 32개입니다."));
        }
        let seed = canonical_hash(&json!({"base":base,"operation":"evaluate","parameters":parameters}))?;
        let id = Uuid::new_v5(&self.id(),format!("network:{seed}").as_bytes());
        if records.iter().any(|row| row["id"] == json!(id))
        {
            return Err(Error::Conflict("목표 평가 식별자가 중복됩니다."));
        }
        let entry = library["datasets"].as_array().ok_or(Error::Integrity("복소 자료 목록의 원래 형식이 다릅니다."))?
            .iter().find(|row| row["id"] == parameters["dataset_id"]).ok_or(Error::Conflict("현재 개정에 선택한 복소 자료가 없습니다."))?;
        let target = document["targets"].as_array().into_iter().flatten().find(|row| row["id"] == parameters["target_id"])
            .ok_or(Error::Conflict("평가할 목표가 현재 개정에 없습니다."))?;
        let path = self.api_path()?;
        for key in ["dataset","normalized_hdf5","raw","diagnostics"]
        {
            if !entry[key].is_null()
            {
                check_owner(&entry[key],&path)?;
            }
        }
        let dataset = self.assessment_input_artifact(&entry["dataset"],4 * 1024 * 1024)?;
        if is_native_projection(entry)
        {
            self.verify_native_solver_projection(entry,&dataset)?;
        }
        let metrics = self.assessment_metrics(entry,&dataset)?;
        let table = NetworkPage::decode(&dataset)?;
        let mut assessment = table.assess_target(&dataset,target,context,&metrics)?;
        let manifest = host_manifest();
        let manifest_raw = canonical_bytes(&manifest)?;
        let manifest_path = format!("{path}/host-calculation-sources/{}.json",sha256(&manifest_raw));
        let host = reference(&manifest_path,&manifest_raw);
        let engine_hash = canonical_hash(&manifest)?;
        let calculation = json!({"operation":"network.evaluate","inputs":{
            "document":document,"target":target,"dataset":dataset,"context":context,"metrics":metrics}});
        let calculation_raw = canonical_bytes(&calculation)?;
        if calculation_raw.len() > ARTIFACT_LIMIT
        {
            return Err(Error::Resource("목표 평가의 계산 입력이 8 MiB를 초과했습니다."));
        }
        let execution = json!({"schema":"rfad.host-execution/0.1","operation":"network.evaluate",
            "input_sha256":sha256(&calculation_raw),"identity_hash":engine_hash,"result_hash":canonical_hash(&assessment)?});
        let mut evidence = json!({"dataset":entry["dataset"],"target_original":target,"project_revision":document["revision_id"],
            "context":context,"host_execution":execution,"host_source":host});
        if let (Some(matching),Some(load)) = (dataset["provenance"]["matching_conditions"].as_object(),entry["inputs"].get(0))
            && !entry["circuit_id"].is_null() && !entry["diagnostics"].is_null()
        {
            let mut matching = matching.clone();
            matching.insert("circuit_id".to_owned(),entry["circuit_id"].clone());
            matching.insert("load_dataset_id".to_owned(),load.clone());
            matching.insert("diagnostics".to_owned(),entry["diagnostics"].clone());
            evidence["matching"] = Value::Object(matching);
        }
        assessment["evidence"] = evidence;
        let assessment_raw = canonical_bytes(&assessment)?;
        if assessment_raw.len() > ARTIFACT_LIMIT
        {
            return Err(Error::Resource("목표 평가 파일이 8 MiB를 초과했습니다."));
        }
        let assessment_path = format!("{path}/network/{id}/assessment.json");
        let artifact = reference(&assessment_path,&assessment_raw);
        let record = json!({"id":id,"name":parameters["name"],"created_revision":document["revision_id"],"dataset_id":entry["id"],
            "target_id":target["id"],"target_revision_id":target["revision_id"],"artifact":artifact,"status":assessment["status"]});
        let records = library["assessments"].as_array_mut().ok_or(Error::Integrity("목표 평가 목록의 원래 형식이 다릅니다."))?;
        records.push(record);
        records.sort_unstable_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        if canonical_bytes(&library)?.len() > 128 * 1024
        {
            return Err(Error::Resource("복소 자료 목록의 저장 상한을 초과했습니다."));
        }
        summarize_target_assessment(&mut assessment)?;
        let output = json!({"record_id":id,"descriptor":null,"page":null,"assessment":assessment,"diagnostics":[],
            "assessment_artifact":artifact,"engine":{"host_execution":execution,"host_source":host}});
        let files = BTreeMap::from([(manifest_path,manifest_raw),(assessment_path,assessment_raw)]);
        Ok(NetworkCandidate {library,output,files})
    }

    pub(super) fn assessment_input_artifact(&self, artifact: &Value, limit: u64) -> Result<Value>
    {
        let raw = self.read_artifact_reference(artifact,limit).map_err(|error| match error
        {
            Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound =>
                Error::MissingArtifact("봉인한 목표 평가 입력 원문이 없습니다."),
            error => error,
        })?;
        let decoded = crate::protocol::unique_json(&raw).map_err(|_| Error::Integrity("봉인한 평가 입력 JSON이 유효하지 않습니다."))?;
        if canonical_bytes(&decoded)? != raw
        {
            return Err(Error::Integrity("봉인한 평가 입력의 정규 바이트가 다릅니다."));
        }
        Ok(decoded)
    }

    fn assessment_metrics(&self, entry: &Value, dataset: &Value) -> Result<Value>
    {
        if entry["kind"] != "solver" || entry["raw"].is_null()
        {
            return Ok(Value::Null);
        }
        if dataset["provenance"]["normalized_source"] != entry["raw"]
        {
            return Err(Error::Integrity("방사 효율과 자료의 원래 해석 참조가 다릅니다."));
        }
        let raw = self.assessment_input_artifact(&entry["raw"],ARTIFACT_LIMIT as u64)?;
        let summary = &raw["radiation_summary"];
        if summary.is_null()
        {
            return Ok(Value::Null);
        }
        if summary["physics_validated"] != false || !summary["absolute_power_w"].is_null() || summary["power_unit"] != "W*s^2"
        {
            return Err(Error::Integrity("원본 방사 비율의 정규화 조건이 다릅니다."));
        }
        let rows = summary["metrics"].as_array().filter(|rows| (1..=1001).contains(&rows.len()))
            .ok_or(Error::Integrity("원본 방사 표본이 유효하지 않습니다."))?;
        let total = rows.iter().map(|row| {
            let incident = row["incident_power_w_s2"].as_f64().filter(|value| *value > 0.0)?;
            let fraction = row["radiated_power_w_s2"].as_f64()? / incident;
            fraction.is_finite().then_some(fraction)
        }).collect::<Vec<_>>();
        Ok(json!({"dataset_hash":canonical_hash(dataset)?,"source_refs":[entry["raw"]["sha256"]],"physics_validated":false,
            "frequency_hz":rows.iter().map(|row| &row["frequency_hz"]).collect::<Vec<_>>(),
            "radiation_efficiency":rows.iter().map(|row| &row["radiation_efficiency"]).collect::<Vec<_>>(),"total_efficiency":total}))
    }
}

fn uuid(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|value| Uuid::parse_str(value).ok().filter(|id| id.to_string() == value))
        .ok_or(Error::Schema("평가 입력에 정규 UUID가 필요합니다."))
}

fn check_owner(artifact: &Value, path: &str) -> Result<()>
{
    if artifact["uri"].as_str().is_none_or(|uri| uri.strip_prefix(path).is_none_or(|rest| !rest.starts_with('/')))
    {
        return Err(Error::Integrity("목표 평가 입력이 현재 프로젝트의 저장 영역에 속하지 않습니다."));
    }
    Ok(())
}

fn validate_context(context: &Value) -> Result<()>
{
    if context.as_object().is_none_or(|fields| fields.len() != 4 ||
        ["port_id","target_port_id","reference_plane","frequency_policy"].iter().any(|field| !fields.contains_key(*field)))
    {
        return Err(Error::Schema("목표 평가의 명시 포트, 기준면과 주파수 정책이 필요합니다."));
    }
    uuid(&context["port_id"])?;
    if !context["target_port_id"].is_null()
    {
        uuid(&context["target_port_id"])?;
    }
    if !context["reference_plane"].is_null()
    {
        checked_name(&context["reference_plane"],"reference_plane").map_err(|problem| Error::Schema(problem.message))?;
    }
    Ok(())
}

fn host_manifest() -> Value
{
    let sources = [
        ("network_import.rs",include_str!("../network_import.rs")),
        ("network_import/assessment.rs",include_str!("assessment.rs")),
        ("network_page.rs",include_str!("../network_page.rs")),
        ("network_page/target.rs",include_str!("../network_page/target.rs")),
    ];
    let sources = sources.into_iter().map(|(name,source)| (name,json!({"sha256":sha256(source.as_bytes()),"source":source})))
        .collect::<BTreeMap<_,_>>();
    json!({"schema":"tracewave.native-network-assessment-source/0.1","version":env!("CARGO_PKG_VERSION"),"sources":sources})
}
