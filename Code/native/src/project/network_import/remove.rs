//! @brief 현재 자료 목록의 등록을 해제하고 이전 개정과 봉인 파일을 보존한다.

use super::*;

pub(super) fn validate_parameters(input: &Value) -> Result<()>
{
    if !has_fields(input,&["collection","id"])
    {
        return Err(Error::Schema("필수 필드가 없거나 지원하지 않는 필드가 있습니다."));
    }
    Ok(())
}

impl Project
{
    /// @brief 현재 자료 등록만 변경하는 검토 후보와 원문 근거를 구성한다.
    pub(super) fn prepare_network_removal(&self, document: &Value, parameters: &Value)
        -> Result<Candidate<NetworkCandidate>>
    {
        let mut library = match library(document)
        {
            Ok(library) => library,
            Err(problem) => return Ok(Err(problem)),
        };
        let collection = match parameters["collection"].as_str()
        {
            Some("datasets") => "datasets",
            Some("circuits") => "circuits",
            Some("assessments") => "assessments",
            _ => return Ok(Err(Problem::new("E_SCHEMA","삭제할 자료 종류가 유효하지 않습니다.","collection"))),
        };
        let identity = &parameters["id"];
        let Some(index) = library[collection].as_array().and_then(|items| items.iter().position(|entry| entry["id"] == *identity)) else
        {
            return Ok(Err(Problem::new("E_CONFLICT","현재 프로젝트에 선택한 자료가 없습니다.",collection)));
        };
        if let Err(problem) = check_dependencies(&library,collection,identity)
        {
            return Ok(Err(problem));
        }
        library[collection].as_array_mut().ok_or(Error::Integrity("등록을 해제할 자료 목록이 없습니다."))?.remove(index);
        let manifest = json!({"schema":"tracewave.native-network-library-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":{"network_import.rs":sha256(include_bytes!("../network_import.rs")),
                "network_import/remove.rs":sha256(include_bytes!("remove.rs"))}});
        let source = canonical_bytes(&manifest)?;
        let uri = format!("{}/host-calculation-sources/{}.json",self.api_path()?,sha256(&source));
        let host = reference(&uri,&source);
        let output = json!({"record_id":identity,"descriptor":null,"page":null,"assessment":null,"diagnostics":[],
            "engine":{"host_identity_hash":canonical_hash(&manifest)?,"host_source":host}});
        Ok(Ok(NetworkCandidate {library,output,files:BTreeMap::from([(uri,source)])}))
    }
}

fn check_dependencies(library: &Value, collection: &str, identity: &Value) -> Candidate<()>
{
    let mut datasets = library["datasets"].as_array().into_iter().flatten();
    if collection == "datasets"
    {
        if datasets.filter(|row| row["id"] != *identity)
            .any(|row| row["inputs"].as_array().is_some_and(|inputs| inputs.contains(identity)))
        {
            return Err(Problem::new("E_CONFLICT","파생 자료의 원본 참조가 없습니다.","datasets.inputs"));
        }
        if library["assessments"].as_array().into_iter().flatten().any(|row| row["dataset_id"] == *identity)
        {
            return Err(Problem::new("E_CONFLICT","평가한 자료의 참조가 없습니다.","assessments.dataset_id"));
        }
    }
    else if collection == "circuits" && datasets.any(|row| row["circuit_id"] == *identity)
    {
        return Err(Problem::new("E_CONFLICT","파생 자료의 회로 정의가 없습니다.","datasets.circuit_id"));
    }
    Ok(())
}
