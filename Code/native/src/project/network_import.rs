//! @brief 원문 교환 자료를 수정하지 않고 검토 후보로 해석한다.

mod touchstone;
mod text;
mod csv;
mod hdf5;
mod hdf5_links;
mod assessment;
mod solver_projection;
mod circuit;
mod transform;
mod transform_review;
pub(super) mod quantity;
mod compare;
mod remove;

use super::*;
use crate::project::network_page::NetworkPage;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::Arc;

pub(crate) const MAX_IMPORT_BYTES: usize = 512 * 1024;
pub(crate) const IMPORT_PROFILE: &str = "rfad.network-workspace/0.1";
pub(crate) const NETWORK_LIBRARY: &str = "rfad.network-library";
const LIBRARY_SCHEMA: &str = "rfad.network-library/0.1";
const ARTIFACT_LIMIT: usize = 8 * 1024 * 1024;
const DECLARABLE: &[&str] = &["port_ids","port_names","reference_planes","port_modes","current_orientation",
    "wave_definition","phasor_convention","conditions","source_refs"];

pub(super) use solver_projection::is_native_projection;
pub(super) use circuit::circuit_engine;
pub(super) use circuit::validate_sweep_circuit;
pub(super) use circuit::calculate_sweep_network;
pub(super) use csv::process_csv_rows;

/// @brief 스윕의 원래 수량을 축의 물리 차원으로 검증한다.
pub(super) fn sweep_quantity_value(value: &Value, dimension: &str) -> Result<Value>
{
    quantity::input(value,Some(dimension)).map_err(problem_error)
}

/// @brief 스윕의 숫자 표시가 기존 수량과 같은 단위 환산을 사용한다.
pub(super) fn sweep_value_text(value: &Value) -> Result<String>
{
    if value["value_si"].is_null()
    {
        return Ok("미정".to_owned());
    }
    quantity::display(value,None).map_err(problem_error)
}

/// @brief 수량 폼과 파일 교환이 같은 유한 10진수 계약을 사용한다.
pub(super) fn parse_network_number(text: &str) -> Result<f64>
{
    text::number(text, 0).map_err(|error| match error.code
    {
        "E_RESOURCE" => Error::Resource(error.message),
        _ => Error::Schema(error.message),
    })
}

struct Problem
{
    code: &'static str,
    message: &'static str,
    field: &'static str,
    line: Option<usize>,
}

type Candidate<T> = std::result::Result<T, Problem>;

impl Problem
{
    fn from_error(error: Error, field: &'static str) -> Result<Self>
    {
        let (code, message) = match error
        {
            Error::Schema(message) => ("E_SCHEMA", message),
            Error::Conflict(message) => ("E_CONFLICT", message),
            Error::Integrity(message) => ("E_HASH", message),
            Error::MissingArtifact(message) => ("E_MISSING_ARTIFACT", message),
            Error::Version(message) => ("E_VERSION", message),
            Error::Resource(message) => ("E_RESOURCE", message),
            Error::Unit(message) => ("E_UNIT", message),
            Error::Geometry(message) => ("E_GEOMETRY", message),
            Error::Unsupported(message) => ("E_UNSUPPORTED", message),
            error => return Err(error),
        };
        Ok(Self::new(code,message,field))
    }

    fn new(code: &'static str, message: &'static str, field: &'static str) -> Self
    {
        Self {code, message, field, line:None}
    }

    fn at(mut self, line: usize) -> Self
    {
        self.line = Some(line);
        self
    }

    fn issue(&self, field_key: &str) -> Value
    {
        let mut details = json!({(field_key):self.field});
        if let Some(line) = self.line
        {
            details["line"] = json!(line);
        }
        json!({"code":self.code,"message":self.message,"details":details})
    }
}

struct PreparedNetwork
{
    preview: Value,
    file_interpretation: Value,
    document: Value,
    files: BTreeMap<String, Vec<u8>>,
}

struct NetworkCandidate
{
    library: Value,
    output: Value,
    files: BTreeMap<String, Vec<u8>>,
}

/// @brief 게시 전 원본, 정규 자료와 라이브러리 후보를 같은 사본으로 전달한다.
pub(super) struct NetworkImportFiles
{
    pub dataset: Value,
    pub table: NetworkPage,
    pub entry: Value,
    pub library: Value,
    pub engine: Value,
    pub files: BTreeMap<String, Vec<u8>>,
}

/// @brief 사용자가 선택한 복소 자료 파일의 경로와 그대로 읽은 원문이다.
pub struct SelectedNetworkFile
{
    path: PathBuf,
    name: String,
    raw: Vec<u8>,
    sha256: String,
}

/// @brief Touchstone 가져오기에서 확보한 복소 자료 원문이다.
pub type SelectedTouchstone = SelectedNetworkFile;

/// @brief 사용자가 원문을 선택할 때 지정한 형식과 명시 열 대응이다.
#[derive(Clone, Copy)]
pub enum NetworkFileFormat<'a>
{
    Touchstone,
    Csv(&'a SelectedCsvColumns),
    Hdf5,
}

impl NetworkFileFormat<'_>
{
    fn token(self) -> &'static str
    {
        match self
        {
            Self::Touchstone => "touchstone",
            Self::Csv(_) => "csv",
            Self::Hdf5 => "hdf5",
        }
    }
}

impl SelectedNetworkFile
{
    /// @brief 읽기 전용으로 원문을 한 번 확보하고 표시할 파일 이름과 해시를 계산한다.
    pub fn open(path: PathBuf) -> Result<Self>
    {
        Self::open_with_limit(path, MAX_IMPORT_BYTES)
    }

    pub(super) fn open_with_limit(path: PathBuf, limit: usize) -> Result<Self>
    {
        let name = path.file_name().and_then(|name| name.to_str())
            .ok_or(Error::Schema("선택할 원문의 파일 이름이 필요합니다."))?.to_owned();
        if !fs::metadata(&path)?.is_file()
        {
            return Err(Error::Schema("원본 파일 하나를 선택하세요."));
        }
        let raw = read_limited(&path, limit as u64)?;
        let sha256 = sha256(&raw);
        Ok(Self {path, name, raw, sha256})
    }

    /// @brief 사용자가 선택한 원문의 파일 이름을 반환한다.
    pub fn name(&self) -> &str
    {
        &self.name
    }

    /// @brief 보존할 바이트 수와 원문 SHA-256을 반환한다.
    pub fn source(&self) -> (usize, &str)
    {
        (self.raw.len(), &self.sha256)
    }

    /// @brief 사용자가 지정한 구분자로 CSV의 첫 머리글을 같은 파서로 읽는다.
    pub fn desktop_csv_column_names(&self, delimiter: &str) -> Result<Vec<String>>
    {
        csv::column_names(&self.raw,delimiter)
    }

    fn input(&self, revision: Uuid, format: NetworkFileFormat<'_>) -> Value
    {
        let mapping = match format
        {
            NetworkFileFormat::Csv(columns) => &columns.mapping,
            _ => &Value::Null,
        };
        json!({"expected_revision":revision,"operation":"import","parameters":{"name":self.name,"file_name":self.name,
            "format":format.token(),"source_base64":STANDARD.encode(&self.raw),"mapping":mapping,"declarations":{}}})
    }

    pub(super) fn check_original(&self, changed: &'static str) -> Result<()>
    {
        if !fs::metadata(&self.path).is_ok_and(|metadata| metadata.is_file())
            || !read_limited(&self.path, self.raw.len() as u64).is_ok_and(|bytes| bytes == self.raw)
        {
            return Err(Error::Conflict(changed));
        }
        Ok(())
    }

    fn check_import_files(&self, format: NetworkFileFormat<'_>) -> Result<()>
    {
        let changed = match format
        {
            NetworkFileFormat::Touchstone => "Touchstone 원문이 검토 뒤 바뀌었거나 없어졌습니다. 파일을 다시 선택하세요.",
            NetworkFileFormat::Csv(_) => "CSV 원문이 검토 뒤 바뀌었거나 없어졌습니다. 원문을 다시 선택하세요.",
            NetworkFileFormat::Hdf5 => "정규 HDF5 원문이 검토 뒤 바뀌었거나 없어졌습니다. 파일을 다시 선택하세요.",
        };
        self.check_original(changed)?;
        if let NetworkFileFormat::Csv(columns) = format && let Some(original) = &columns.original
        {
            original.check_original("CSV 열 대응이 검토 뒤 바뀌었거나 없어졌습니다. 대응표를 다시 선택하세요.")?;
        }
        Ok(())
    }

    fn measurement_input(&self, format: NetworkFileFormat<'_>, record: &Value) -> Result<Value>
    {
        if record["operation"] != "import_record" || !record["parameters"].is_object()
            || record["parameters"].get("network").is_some()
        {
            return Err(Error::Schema("복소 파일을 가져올 측정 초안이 필요합니다."));
        }
        let revision = serde_json::from_value(record["expected_revision"].clone())?;
        let mut input = record.clone();
        input["parameters"]["network"] = self.input(revision,format)["parameters"].take();
        Ok(input)
    }

    pub(super) fn bytes(&self) -> &[u8]
    {
        &self.raw
    }
}

/// @brief 파일 또는 편집 화면에서 제공한 CSV 열 대응과 연결된 원래 파일이다.
#[derive(Clone)]
pub struct SelectedCsvColumns
{
    original: Option<Arc<SelectedNetworkFile>>,
    mapping: Value,
}

impl SelectedCsvColumns
{
    /// @brief CSV 복소 행렬에서 지원하는 포트 개수의 상한이다.
    pub const MAX_PORTS: usize = text::MAX_PORTS;

    /// @brief 명시 JSON 대응표 또는 공개 교환의 조건 파일에서 대응표를 읽는다.
    pub fn open(path: PathBuf) -> Result<Self>
    {
        let original = SelectedNetworkFile::open_with_limit(path, 1024 * 1024)?;
        let bytes = original.raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&original.raw);
        let document = crate::protocol::unique_json(bytes)?;
        let mapping = if document["schema"] == "rfad.network-export/0.1" {document["mapping"].clone()} else {document};
        if !mapping.is_object()
        {
            return Err(Error::Schema("선택한 JSON 파일에 CSV 열 대응이 없습니다."));
        }
        Ok(Self {original:Some(Arc::new(original)), mapping})
    }

    /// @brief 화면에서 명시한 대응을 만들고 불러온 파일이 있으면 원문 검증을 이어간다.
    pub fn desktop_mapping(mapping: Value, seed: Option<&Self>) -> Self
    {
        Self { original:seed.and_then(|columns| columns.original.clone()), mapping }
    }

    /// @brief 열 대응의 원래 파일 이름과 사용자가 제공한 값을 반환한다.
    pub fn description(&self) -> (&str, &Value)
    {
        (self.original.as_deref().map_or("화면에서 입력", SelectedNetworkFile::name), &self.mapping)
    }
}

impl Project
{
    /// @brief 파일 선택 시점의 원문과 현재 개정으로 공개 검토를 재사용한다.
    pub fn preview_touchstone_file(&self, file: &SelectedTouchstone) -> Result<Value>
    {
        self.preview_selected_network_file(file, NetworkFileFormat::Touchstone)
    }

    /// @brief 검토된 Touchstone 원문을 한 명령으로 등록하고 결과의 정확한 원본 선택을 반환한다.
    pub fn apply_touchstone_review(&mut self, file: &SelectedTouchstone, review: &Value, command: Uuid) -> Result<Value>
    {
        self.apply_selected_network_file(file, NetworkFileFormat::Touchstone, review, command)
    }

    /// @brief CSV 원문과 선택한 대응표로 현재 개정의 공개 검토를 실행한다.
    pub fn preview_csv_file(&self, file: &SelectedNetworkFile, columns: &SelectedCsvColumns) -> Result<Value>
    {
        self.preview_selected_network_file(file, NetworkFileFormat::Csv(columns))
    }

    /// @brief CSV 원문과 대응표가 바뀌지 않았을 때 검토한 자료를 한 번 등록한다.
    pub fn apply_csv_review(&mut self, file: &SelectedNetworkFile, columns: &SelectedCsvColumns, review: &Value,
        command: Uuid) -> Result<Value>
    {
        self.apply_selected_network_file(file, NetworkFileFormat::Csv(columns), review, command)
    }

    /// @brief 선택 원문과 형식으로 현재 개정의 공개 검토를 실행한다.
    pub fn preview_selected_network_file(&self, file: &SelectedNetworkFile, format: NetworkFileFormat<'_>) -> Result<Value>
    {
        self.preview_network_import(&file.input(self.head(), format))
    }

    /// @brief 가져오기 화면에서 파서가 읽은 원문 형식과 검토 결과를 함께 표시한다.
    pub fn preview_selected_network_file_with_interpretation(&self, file: &SelectedNetworkFile,
        format: NetworkFileFormat<'_>) -> Result<(Value, Value)>
    {
        let prepared = self.preview_network_candidate(&file.input(self.head(), format))?;
        Ok((prepared.preview, prepared.file_interpretation))
    }

    /// @brief 선택한 원문과 측정 초안을 한 개정의 원자 후보로 검토한다.
    pub fn preview_selected_measurement_import(&self, file: &SelectedNetworkFile, format: NetworkFileFormat<'_>,
        record: &Value) -> Result<Value>
    {
        self.preview_measurement_edit(&file.measurement_input(format,record)?)
    }

    /// @brief 최초 게시에서 선택 원문과 대응표를 확인하고 가져오기와 기록을 함께 적용한다.
    pub fn apply_selected_measurement_import(&mut self, file: &SelectedNetworkFile, format: NetworkFileFormat<'_>,
        record: &Value, review_hash: &str, command: Uuid) -> Result<Value>
    {
        self.apply_measurement_review_after(&file.measurement_input(format,record)?,review_hash,command,|| file.check_import_files(format))
    }

    /// @brief 원문과 명시 열 대응이 그대로일 때 검토 결과를 한 편집 명령으로 등록한다.
    pub fn apply_selected_network_file(&mut self, file: &SelectedNetworkFile, format: NetworkFileFormat<'_>,
        review: &Value, command: Uuid) -> Result<Value>
    {
        if review["can_apply"] != true || review["project_id"] != json!(self.id())
        {
            return Err(Error::Conflict("현재 프로젝트의 검토를 먼저 완료하세요."));
        }
        let expected = serde_json::from_value(review["revision_id"].clone())?;
        let mut input = file.input(expected, format);
        input["review_hash"] = review["review_hash"].clone();
        let request_key = Uuid::new_v5(&command, format!("tracewave-{}-import", format.token()).as_bytes());
        let request_hash = canonical_hash(&json!({"method":"network.apply","input":input}))?;
        self.reject_other_response_key(request_key, &request_hash, OffsetDateTime::now_utc().unix_timestamp())?;
        let receipt = if let Some(receipt) = self.replay_or_check(request_key, command, expected, &request_hash)?
        {
            receipt
        }
        else
        {
            file.check_import_files(format)?;
            self.commit_network_edit(PendingEdit {request_key,request_hash,command_id:command,revision_id:Uuid::new_v4(),
                changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:None}, &input)?
        };
        Ok(json!({"kind":"network","dataset_id":self.network_record_for_receipt(request_key)?,
            "revision_id":receipt.new_revision,"snapshot_id":null}))
    }

    /// @brief 현재 개정에서 외부 복소 표의 원문과 조건을 읽기 전용으로 검토한다.
    pub fn preview_network_import(&self, input: &Value) -> Result<Value>
    {
        if input["operation"] != "import"
        {
            return Err(Error::Unsupported("지원하지 않는 가져오기 작업입니다."));
        }
        self.preview_network_edit(input)
    }

    /// @brief 공개 네트워크 작업을 원본에 게시하기 전에 검토한다.
    pub fn preview_network_edit(&self, input: &Value) -> Result<Value>
    {
        Ok(self.preview_network_candidate(input)?.preview)
    }

    fn preview_network_candidate(&self, input: &Value) -> Result<PreparedNetwork>
    {
        let document = self.network_edit_document(input)?;
        let base = json!({"profile":IMPORT_PROFILE,"project_id":self.id(),"revision_id":self.head()});
        match self.prepare_network_edit(document, input, &base)?
        {
            Ok(prepared) => Ok(prepared),
            Err(error) =>
            {
                let mut rejected = base;
                rejected["can_apply"] = json!(false);
                for key in ["review_hash","descriptor","page","assessment"]
                {
                    rejected[key] = Value::Null;
                }
                let field_key = if input["operation"] == "remove" { "field" } else { "field_path" };
                rejected["issues"] = json!([error.issue(field_key)]);
                Ok(PreparedNetwork {preview:rejected,file_interpretation:Value::Null,document:Value::Null,files:BTreeMap::new()})
            }
        }
    }

    /// @brief 검토한 화면 작업을 한 번 게시하고 그 원래 기록과 생성 개정을 돌려준다.
    fn apply_reviewed_network_record(&mut self, input: &Value, review: &str, command: Uuid, domain: &[u8]) -> Result<(Uuid,Uuid)>
    {
        if !crate::archive::valid_digest(review)
        {
            return Err(Error::Integrity("정규 네트워크 검토 SHA-256이 필요합니다."));
        }
        let mut apply = input.clone();
        apply["review_hash"] = json!(review);
        let request_key = Uuid::new_v5(&command,domain);
        let request_hash = canonical_hash(&json!({"method":"network.apply","input":apply}))?;
        self.reject_other_response_key(request_key,&request_hash,OffsetDateTime::now_utc().unix_timestamp())?;
        let receipt = self.commit_network_edit(PendingEdit {request_key,request_hash,command_id:command,revision_id:Uuid::new_v4(),
            changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:None},&apply)?;
        Ok((self.network_record_for_receipt(request_key)?,receipt.new_revision))
    }

    fn network_edit_document(&self, input: &Value) -> Result<Value>
    {
        match input["operation"].as_str()
        {
            Some("import") => validate_import_parameters(&input["parameters"])?,
            Some("evaluate") => assessment::validate_parameters(&input["parameters"])?,
            Some("solver") => solver_projection::validate_parameters(&input["parameters"])?,
            Some("circuit_save") => circuit::validate_parameters(&input["parameters"])?,
            Some("circuit_apply") => circuit::validate_apply_parameters(&input["parameters"])?,
            Some("transform") => transform::validate_parameters(&input["parameters"])?,
            Some("remove") => remove::validate_parameters(&input["parameters"])?,
            _ => return Err(Error::Unsupported("지원하지 않는 네트워크 작업입니다.")),
        }
        let revision: Uuid = serde_json::from_value(input["expected_revision"].clone())?;
        if revision != self.head()
        {
            return Err(Error::Conflict("현재 설계 개정이 바뀌었습니다. 자료를 다시 조회하십시오."));
        }
        self.read_revision(revision)
    }

    /// @brief 같은 검토의 원문과 정규 자료를 봉인한 뒤 한 편집 개정과 영수증을 게시한다.
    pub(super) fn commit_network_edit(&mut self, mut edit: PendingEdit, input: &Value) -> Result<MoveReceipt>
    {
        let expected = serde_json::from_value(input["expected_revision"].clone())?;
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let document = self.network_edit_document(input)?;
        let base = json!({"profile":IMPORT_PROFILE,"project_id":self.id(),"revision_id":expected});
        let prepared = self.prepare_network_edit(document, input, &base)?
            .map_err(|_| Error::Conflict("자료 후보의 차단 원인을 해결한 뒤 다시 검토하십시오."))?;
        if prepared.preview["review_hash"] != input["review_hash"]
        {
            return Err(Error::Conflict("원본/입력/엔진 또는 검토한 결과가 바뀌었습니다."));
        }
        let library = &prepared.document["extensions"][NETWORK_LIBRARY];
        let record_id = serde_json::from_value(prepared.preview["record_id"].clone())?;
        edit.changed_ids = ["datasets","circuits","assessments"].iter().flat_map(|key| library[*key].as_array().into_iter().flatten())
            .map(|row| serde_json::from_value::<Uuid>(row["id"].clone())).collect::<std::result::Result<Vec<_>,_>>()?;
        if input["operation"] == "remove"
        {
            edit.changed_ids.push(record_id);
        }
        edit.changed_ids.sort_unstable();
        let scopes = ["revision","network","metrics","assessment","exports"].into_iter().map(str::to_owned).collect::<Vec<_>>();
        edit.invalidation_set = Some(scopes.clone());
        let engine = prepared.preview["engine"].clone();
        edit.native_command = Some(if input["operation"] == "evaluate"
        {
            NativeCommand::NetworkAssessment {record_id,engine}
        }
        else
        {
            NativeCommand::NetworkImport {record_id,engine}
        });
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:edit.revision_id,command_id:Some(edit.command_id),target:EditTarget::Archive {
            changed_ids:edit.changed_ids.clone(),undo_changed_ids:None,undo_invalidation:scopes.clone(),redo_invalidation:scopes,
        }});
        for (uri,raw) in &prepared.files
        {
            self.seal_project_source(uri, raw)?;
        }
        self.commit_edit(prepared.document, edit, history)
    }

    /// @brief 재시작이나 다른 전송에서 재전송한 적용 요청의 원래 자료 ID를 반환한다.
    pub(crate) fn committed_network_record(&self, epoch: Uuid, key: &str) -> Result<Uuid>
    {
        self.network_record_for_receipt(external_key(epoch, key)?)
    }

    fn network_record_for_receipt(&self, request: Uuid) -> Result<Uuid>
    {
        match self.state.receipts.get(&request).and_then(|receipt| receipt.native_command.as_ref())
        {
            Some(NativeCommand::NetworkImport {record_id, ..} | NativeCommand::NetworkAssessment {record_id, ..}) => Ok(*record_id),
            _ => Err(Error::Integrity("원래 네트워크 기록이 적용 영수증에 없습니다.")),
        }
    }

    /// @brief 프로젝트 원본을 한 번 봉인하고 재시도 때에는 같은 바이트만 확인한다.
    pub(super) fn seal_project_source(&self, uri: &str, raw: &[u8]) -> Result<()>
    {
        crate::archive::validate_path(uri)?;
        let mut parts = uri.rsplitn(2, '/');
        let name = parts.next().ok_or(Error::Integrity("보존할 원문 파일 이름이 없습니다."))?;
        let folder = parts.next().ok_or(Error::Integrity("보존할 원문 저장 영역이 없습니다."))?;
        let mut directory = self.root.clone();
        for part in folder.split('/')
        {
            directory.push(part);
            match fs::create_dir(&directory)
            {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error.into()),
            }
            if fs::symlink_metadata(&directory)?.is_symlink() || directory.canonicalize()? != directory
            {
                return Err(Error::Integrity("원문의 봉인 경로가 원래 프로젝트 폴더를 벗어났습니다."));
            }
        }
        let path = directory.join(name);
        match write_immutable(&path, raw)
        {
            Ok(()) => Ok(()),
            Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists =>
            {
                if !fs::symlink_metadata(&path)?.is_file() || path.canonicalize()? != path
                    || self.read_artifact_reference(&reference(uri,raw), raw.len() as u64)? != raw
                {
                    return Err(Error::Integrity("기존 파일이 검토한 원문과 다릅니다."));
                }
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// @brief 측정 기록과 함께 가져올 때도 공개 자료 가져오기와 같은 원본과 정규 자료를 사용한다.
    pub(super) fn prepare_measured_import(&self, document: &Value, parameters: &Value, base_hash: &str) -> Result<NetworkImportFiles>
    {
        validate_import_parameters(parameters)?;
        self.prepare_network_files(document, parameters, base_hash)?.map_err(|problem| match problem.code
        {
            "E_CONFLICT" => Error::Conflict(problem.message),
            "E_HASH" => Error::Integrity(problem.message),
            "E_RESOURCE" => Error::Resource(problem.message),
            "E_UNIT" => Error::Unit(problem.message),
            "E_UNSUPPORTED" => Error::Unsupported(problem.message),
            "E_VERSION" => Error::Version(problem.message),
            _ => Error::Schema(problem.message),
        })
    }

    /// @brief 선택 자료의 원문이 이 프로젝트에 속하는지 확인하고 정규 복소 자료를 읽는다.
    pub(super) fn read_network_source(&self, input: &Value) -> Result<Value>
    {
        let prefix = format!("{}/", self.api_path()?);
        for field in ["dataset", "normalized_hdf5", "raw", "diagnostics"]
        {
            if !input[field].is_null() && input[field]["uri"].as_str().is_none_or(|uri| !uri.starts_with(&prefix))
            {
                return Err(Error::Integrity("선택한 복소 자료의 원문이 현재 프로젝트에 속하지 않습니다."));
            }
        }
        let source = self.assessment_input_artifact(&input["dataset"], 4 * 1024 * 1024)?;
        if is_native_projection(input)
        {
            self.verify_native_solver_projection(input, &source)?;
        }
        Ok(source)
    }

    /// @brief 현재 개정의 라이브러리 원문과 해시 참조를 확인한다.
    pub(super) fn current_network_record(&self, expected: Uuid, identity: Uuid) -> Result<(Value,Value)>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("현재 설계 개정이 바뀌었습니다. 자료를 다시 조회하십시오."));
        }
        let document = self.read_revision(expected)?;
        let library = library(&document).map_err(problem_error)?;
        let entry = library["datasets"].as_array().into_iter().flatten().find(|row| row["id"] == json!(identity))
            .ok_or(Error::Conflict("현재 개정에 선택한 네트워크 자료가 없습니다."))?;
        Ok((self.read_network_source(entry)?,entry.clone()))
    }

    fn prepare_network_edit(&self, mut document: Value, input: &Value, base: &Value) -> Result<Candidate<PreparedNetwork>>
    {
        let input_hash = canonical_hash(&document)?;
        let parameters = &input["parameters"];
        let operation = &input["operation"];
        let candidate = match operation.as_str()
        {
            Some("evaluate") => self.prepare_network_assessment(&document,parameters,&input_hash)?,
            Some("solver") => self.prepare_solver_projection(&document,parameters,&input_hash)?,
            Some("circuit_save") => self.prepare_circuit_definition(&document,parameters,&input_hash)?,
            Some("circuit_apply") => self.prepare_circuit_application(&document,parameters,&input_hash)?,
            Some("transform") => self.prepare_network_transform(&document,parameters,&input_hash)?,
            Some("remove") => self.prepare_network_removal(&document,parameters)?,
            _ => self.network_import_candidate(&document,parameters,&input_hash)?,
        };
        let NetworkCandidate {library,mut output,files} = match candidate
        {
            Ok(prepared) => prepared,
            Err(problem) => return Ok(Err(problem)),
        };
        document["extensions"][NETWORK_LIBRARY] = library;
        if canonical_bytes(&document)?.len() > 512 * 1024
        {
            return Ok(Err(Problem::new("E_RESOURCE", "자료 참조를 포함한 프로젝트가 512 KiB를 초과했습니다.", "project")));
        }
        let review_hash = canonical_hash(&json!({"profile":IMPORT_PROFILE,"base":input_hash,"operation":operation,
            "parameters":parameters,"replacement":document["extensions"][NETWORK_LIBRARY],"engine":output["engine"]}))?;
        let output = output.as_object_mut().expect("검토 결과는 객체여야 합니다.");
        let file_interpretation = output.remove("file_interpretation").unwrap_or(Value::Null);
        let mut preview = base.clone();
        preview.as_object_mut().expect("검토 응답은 객체여야 합니다.").append(output);
        preview["operation"] = operation.clone();
        preview["review_hash"] = json!(review_hash);
        preview["can_apply"] = json!(true);
        preview["issues"] = json!([]);
        preview["artifact_count"] = json!(files.len());
        preview["source_preserved"] = json!(true);
        if canonical_bytes(&preview)?.len() > 256 * 1024
        {
            return Ok(Err(Problem::new("E_RESOURCE", "네트워크 결과의 응답 상한을 초과했습니다.", "network")));
        }
        Ok(Ok(PreparedNetwork {preview, file_interpretation, document, files}))
    }

    fn network_import_candidate(&self, document: &Value, parameters: &Value, base_hash: &str) -> Result<Candidate<NetworkCandidate>>
    {
        let NetworkImportFiles {dataset,table,entry,library,engine,files} = match self.prepare_network_files(document, parameters, base_hash)?
        {
            Ok(prepared) => prepared,
            Err(problem) => return Ok(Err(problem)),
        };
        let output = json!({"record_id":entry["id"],"descriptor":table.descriptor(&dataset),"page":table.page([0,0],0,201)?,
            "assessment":null,"diagnostics":[],"engine":engine,"file_interpretation":dataset["provenance"]["parser"]});
        Ok(Ok(NetworkCandidate {library,output,files}))
    }

    fn prepare_network_files(&self, document: &Value, parameters: &Value, base_hash: &str) -> Result<Candidate<NetworkImportFiles>>
    {
        let seed = canonical_hash(&json!({"base":base_hash,"operation":"import","parameters":parameters}))?;
        let id = Uuid::new_v5(&self.id(), format!("network:{seed}").as_bytes());
        let (mut dataset, raw) = match network_data(parameters, document, id)
        {
            Ok(value) => value,
            Err(error) => return Ok(Err(error)),
        };
        let project_path = self.api_path()?;
        let mut library = document["extensions"][NETWORK_LIBRARY].clone();
        if library.is_null()
        {
            library = json!({"schema":"rfad.network-library/0.1","datasets":[],"circuits":[],"assessments":[]});
        }
        if library["schema"] != "rfad.network-library/0.1"
        {
            return Ok(Err(Problem::new("E_VERSION", "지원하지 않는 네트워크 자료 버전입니다.", NETWORK_LIBRARY)));
        }
        let records = library["datasets"].as_array_mut().ok_or(Error::Integrity("복소 자료 목록의 원래 형식이 다릅니다."))?;
        if records.len() >= 32
        {
            return Ok(Err(Problem::new("E_RESOURCE", "자료/회로/평가 목록은 종류별 최대 32개입니다.", "datasets")));
        }
        let identity_str = id.to_string();
        if records.iter().any(|record| record["id"] == identity_str)
        {
            return Ok(Err(Problem::new("E_CONFLICT", "자료/회로/평가 식별자가 중복됩니다.", "datasets")));
        }

        let manifest = json!({"schema":"tracewave.native-network-import-source/0.1","version":env!("CARGO_PKG_VERSION"),
            "sources":{"network_import.rs":sha256(include_bytes!("network_import.rs")),
                "touchstone.rs":sha256(include_bytes!("network_import/touchstone.rs")),
                "csv.rs":sha256(include_bytes!("network_import/csv.rs")),
                "hdf5.rs":sha256(include_bytes!("network_import/hdf5.rs")),
                "hdf5_links.rs":sha256(include_bytes!("network_import/hdf5_links.rs")),
                "text.rs":sha256(include_bytes!("network_import/text.rs")),
                "measurement_review.rs":sha256(include_bytes!("measurement_review.rs")),
                "measurement_review/values.rs":sha256(include_bytes!("measurement_review/values.rs")),
                "measurement_record.rs":sha256(include_bytes!("measurement_record.rs")),
                "measurement_quantity.rs":sha256(include_bytes!("measurement_quantity.rs")),
                "measurement_form.rs":sha256(include_bytes!("measurement_form.rs")),
                "network_page.rs":sha256(include_bytes!("network_page.rs")),
                "network_page/delay.rs":sha256(include_bytes!("network_page/delay.rs")),
                "network_page/export.rs":sha256(include_bytes!("network_page/export.rs"))}});
        let manifest_bytes = canonical_bytes(&manifest)?;
        let manifest_path = format!("{project_path}/host-calculation-sources/{}.json", sha256(&manifest_bytes));
        let host = reference(&manifest_path, &manifest_bytes);
        dataset["provenance"]["host_source"] = host.clone();
        let data_bytes = canonical_bytes(&dataset)?;
        let data_limit = if dataset["port_ids"].as_array().is_some_and(|ports| ports.len() <= 4) {1024 * 1024} else {4 * 1024 * 1024};
        if data_bytes.len() > data_limit
        {
            return Ok(Err(Problem::new("E_RESOURCE", "네트워크 자료 바이트 상한을 초과했습니다.", "network")));
        }
        if canonical_bytes(&dataset["provenance"])?.len() > 64 * 1024
        {
            return Ok(Err(Problem::new("E_RESOURCE", "출처/조건 사본 64 KiB 상한을 초과했습니다.", "provenance")));
        }
        let table = NetworkPage::decode(&dataset)?;
        let hdf5 = match table.encode_hdf5(&dataset, ARTIFACT_LIMIT)
        {
            Ok(bytes) => bytes,
            Err(Error::Resource(message)) => return Ok(Err(Problem::new("E_RESOURCE", message, "network"))),
            Err(error) => return Err(error),
        };
        let directory = format!("{project_path}/network/{id}");
        let raw_path = format!("{directory}/source.bin");
        let data_path = format!("{directory}/dataset.json");
        let hdf5_path = format!("{directory}/normalized.h5");
        let entry = json!({"id":id,"name":parameters["name"],"created_revision":self.head(),"kind":"imported",
            "dataset":reference(&data_path,&data_bytes),"normalized_hdf5":reference(&hdf5_path,&hdf5),"raw":reference(&raw_path,&raw),
            "inputs":[],"circuit_id":null,"diagnostics":null});
        records.push(entry.clone());
        records.sort_unstable_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        if canonical_bytes(&library)?.len() > 128 * 1024
        {
            return Ok(Err(Problem::new("E_RESOURCE", "복소 자료 목록의 저장 상한을 초과했습니다.", NETWORK_LIBRARY)));
        }
        let engine = json!({"host_identity_hash":canonical_hash(&manifest)?,"host_source":host});
        let files = BTreeMap::from([(manifest_path, manifest_bytes),(raw_path, raw),(data_path, data_bytes),(hdf5_path, hdf5)]);
        Ok(Ok(NetworkImportFiles {dataset,table,entry,library,engine,files}))
    }
}

fn validate_import_parameters(value: &Value) -> Result<()>
{
    let parameters = value.as_object().ok_or(Error::Schema("가져오기 입력 객체가 필요합니다."))?;
    if parameters.len() != 6 || ["name","file_name","format","source_base64","mapping","declarations"]
        .iter().any(|key| !parameters.contains_key(*key))
    {
        return Err(Error::Schema("가져오기 입력의 원문 및 명시 조건 필드가 다릅니다."));
    }
    Ok(())
}

pub(super) fn reference(uri: &str, bytes: &[u8]) -> Value
{
    json!({"uri":uri,"bytes":bytes.len(),"sha256":sha256(bytes)})
}

fn network_data(input: &Value, document: &Value, id: Uuid) -> Candidate<(Value,Vec<u8>)>
{
    checked_name(&input["name"], "name")?;
    let encoded = input["source_base64"].as_str().filter(|value| value.len() <= MAX_IMPORT_BYTES.div_ceil(3) * 4)
        .ok_or_else(|| Problem::new("E_RESOURCE", "GUI 가져오기는 원문 512 KiB 이내를 지원합니다.", "source_base64"))?;
    let raw = STANDARD.decode(encoded).map_err(|_| Problem::new("E_SCHEMA", "원문 base64 형식이 유효하지 않습니다.", "source_base64"))?;
    if !(1..=MAX_IMPORT_BYTES).contains(&raw.len())
    {
        return Err(Problem::new("E_RESOURCE", "가져올 원문 파일의 크기가 범위를 벗어났습니다.", "source_base64"));
    }
    let filename = checked_name(&input["file_name"], "name")?;
    if filename.contains(['/', '\\', ':'])
    {
        return Err(Problem::new("E_SCHEMA", "파일명에는 경로를 포함하지 마십시오.", "file_name"));
    }
    let mut dataset = match input["format"].as_str()
    {
        Some("touchstone") if !input["mapping"].is_null() =>
            return Err(Problem::new("E_SCHEMA", "Touchstone에는 CSV 열 대응을 적용하지 않습니다.", "mapping")),
        Some("touchstone") => touchstone::parse(&raw, filename)?,
        Some("csv") => csv::parse(&raw, &input["mapping"])?,
        Some("hdf5") if !input["mapping"].is_null() =>
            return Err(Problem::new("E_SCHEMA", "정규 HDF5에는 CSV 열 대응을 적용하지 않습니다.", "mapping")),
        Some("hdf5") => hdf5::parse(&raw)?,
        _ => return Err(Problem::new("E_UNSUPPORTED", "지원하지 않는 가져오기 형식입니다.", "format")),
    };
    let original_conditions: serde_json::Map<_,_> = DECLARABLE.iter().map(|key| ((*key).to_owned(),dataset[*key].clone())).collect();
    let parser = if input["format"] == "hdf5"
    {
        json!({"format":"normalized_hdf5","profile":"rfad.network-data/0.1"})
    }
    else
    {
        dataset["provenance"]["file_interpretation"].clone()
    };
    let original = dataset["provenance"].clone();
    let count = dataset["port_names"].as_array().expect("복소 자료의 포트 축이 필요합니다.").len();
    if dataset["port_ids"].as_array().is_some_and(Vec::is_empty)
    {
        let port_ids = (0..count).map(|index| Uuid::new_v5(&id,format!("port:{index}").as_bytes())).collect::<Vec<_>>();
        dataset["port_ids"] = json!(port_ids);
    }
    apply_declarations(&mut dataset, &input["declarations"], document, count)?;
    dataset["provenance"] = json!({"original":original,"parser":parser,"source_file_name":filename,
        "source_sha256":sha256(&raw),"original_conditions":original_conditions,"explicit_declarations":input["declarations"]});
    Ok((dataset,raw))
}

fn library(document: &Value) -> Candidate<Value>
{
    let original = &document["extensions"][NETWORK_LIBRARY];
    if original.is_null()
    {
        return Ok(json!({"schema":LIBRARY_SCHEMA,"datasets":[],"circuits":[],"assessments":[]}));
    }
    if original["schema"] != LIBRARY_SCHEMA
    {
        return Err(Problem::new("E_VERSION", "지원하지 않는 네트워크 자료 버전입니다.", NETWORK_LIBRARY));
    }
    if ["datasets", "circuits", "assessments"].iter().any(|key| !original[*key].is_array())
    {
        return Err(Problem::new("E_HASH", "자료 목록의 원래 형식이 다릅니다.", NETWORK_LIBRARY));
    }
    Ok(original.clone())
}

fn add_record(model: &mut Value, collection: &'static str, entry: Value) -> Result<Candidate<()>>
{
    let grouped = ["datasets", "circuits", "assessments"];
    if grouped.iter().flat_map(|key| model[*key].as_array().into_iter().flatten()).any(|row| row["id"] == entry["id"])
    {
        return Ok(Err(Problem::new("E_CONFLICT", "자료/회로/평가 식별자가 중복됩니다.", collection)));
    }
    let records = model[collection].as_array_mut().ok_or(Error::Integrity("자료 목록의 형식이 다릅니다."))?;
    if records.len() >= 32
    {
        return Ok(Err(Problem::new("E_RESOURCE", "자료/회로/평가 목록은 종류별 최대 32개입니다.", collection)));
    }
    records.push(entry);
    records.sort_unstable_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
    if canonical_bytes(model)?.len() > 128 * 1024
    {
        return Ok(Err(Problem::new("E_RESOURCE", "복소 자료 목록의 저장 상한을 초과했습니다.", NETWORK_LIBRARY)));
    }
    Ok(Ok(()))
}

fn has_fields(value: &Value, expected: &[&str]) -> bool
{
    value.as_object().is_some_and(|fields| fields.len() == expected.len()
        && expected.iter().all(|name| fields.contains_key(*name)))
}

fn problem_error(problem: Problem) -> Error
{
    match problem.code
    {
        "E_UNIT" => Error::Unit(problem.message),
        "E_GEOMETRY" => Error::Geometry(problem.message),
        "E_VERSION" => Error::Version(problem.message),
        "E_HASH" => Error::Integrity(problem.message),
        "E_CONFLICT" => Error::Conflict(problem.message),
        "E_RESOURCE" => Error::Resource(problem.message),
        "E_UNSUPPORTED" => Error::Unsupported(problem.message),
        _ => Error::Schema(problem.message),
    }
}

/// @brief 원래 표본의 출처와 입력 해시를 별도 파생 자료의 이력에 추가한다.
fn append_network_operation<'a>(result: &'a mut Value, source: &Value, options: &Value, engine: &Value)
    -> Result<&'a mut Value>
{
    let provenance = result["provenance"].as_object_mut().ok_or(Error::Integrity("복소 자료의 원래 출처가 없습니다."))?;
    let operations = provenance.entry("network_operations").or_insert_with(|| json!([])).as_array_mut()
        .filter(|entries| entries.len() < 32).ok_or(Error::Resource("파생 연산의 출처 상한을 초과했습니다."))?;
    let next = operations.len();
    operations.push(json!({"input_hash":canonical_hash(source)?,"options":options,"engine":engine,
        "source_sample_origin":source["sample_origin"]}));
    Ok(&mut operations[next])
}

fn checked_name<'a>(value: &'a Value, field: &'static str) -> Candidate<&'a str>
{
    value.as_str().filter(|name| (1..=256).contains(&name.chars().count()) && *name == name.trim() && !name.chars().any(char::is_control))
        .ok_or_else(|| Problem::new("E_SCHEMA", "이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.", field))
}

fn apply_declarations(dataset: &mut Value, values: &Value, document: &Value, count: usize) -> Candidate<()>
{
    let declarations = values.as_object().filter(|fields| fields.keys().all(|key| DECLARABLE.contains(&key.as_str())))
        .ok_or_else(|| Problem::new("E_SCHEMA", "명시한 자료 조건 필드가 유효하지 않습니다.", "declarations"))?;
    for (key,value) in declarations
    {
        if key == "port_ids"
        {
            let choices = value.as_array().filter(|choices| choices.len() == count)
                .ok_or_else(|| Problem::new("E_SCHEMA", "원문 순서의 포트 대응이 필요합니다.", "declarations.port_ids"))?;
            for (index, choice) in choices.iter().enumerate()
            {
                if choice.is_null()
                {
                    continue;
                }
                let id = choice.as_str().and_then(|item| Uuid::parse_str(item).ok().filter(|id| id.to_string() == item))
                    .ok_or_else(|| Problem::new("E_SCHEMA", "정규 포트 UUID가 필요합니다.", "declarations.port_ids"))?;
                if !document["ports"].as_array().into_iter().flatten().any(|port| port["id"] == id.to_string())
                {
                    return Err(Problem::new("E_CONFLICT", "대응할 프로젝트 포트가 없습니다.", "declarations.port_ids"));
                }
                dataset["port_ids"][index] = choice.clone();
            }
            let port_ids = dataset["port_ids"].as_array().expect("검토 대상의 포트 축이 필요합니다.");
            if port_ids.iter().filter_map(Value::as_str).collect::<BTreeSet<_>>().len() != count
            {
                return Err(Problem::new("E_CONFLICT", "포트 ID가 중복됩니다.", "port_ids"));
            }
            continue;
        }
        validate_declaration(key, value, count)?;
        dataset[key] = value.clone();
    }
    Ok(())
}

fn validate_declaration(key: &str, value: &Value, count: usize) -> Candidate<()>
{
    let text = |value: &Value, length| value.as_str().is_some_and(|text|
        !text.trim().is_empty() && text.chars().count() <= length && !text.chars().any(|ch| ch < ' '));
    let ports = |field| value.as_array().filter(|rows| rows.len() == count)
        .ok_or_else(|| Problem::new("E_SCHEMA", "포트별 조건의 길이가 포트 수와 다릅니다.", field));
    match key
    {
        "port_names" | "reference_planes" =>
        {
            let (field, length) = if key == "port_names" {("port_names",256)} else {("reference_planes",4096)};
            if ports(field)?.iter().any(|item| !item.is_null() && !text(item,length))
            {
                return Err(Problem::new("E_SCHEMA", "제어 문자 없는 유한 문자열이 필요합니다.", field));
            }
        }
        "port_modes" =>
        {
            if ports("port_modes")?.iter().any(|item| {
                !matches!(item.as_str(), Some("single_ended" | "rectangular_te10" | "unknown"))
                    && !super::network_math::is_named_mode(item)
            })
            {
                return Err(Problem::new("E_UNSUPPORTED",
                    "지원하는 포트 모드는 단일종단, 직사각 도파관 TE10, 이름 있는 단일 전파 모드 또는 미정입니다.", "port_modes"));
            }
        }
        "current_orientation" =>
        {
            if ports("current_orientation")?.iter().any(|item| !matches!(item.as_str(), Some("into_dut" | "unknown")))
            {
                return Err(Problem::new("E_SCHEMA", "전류 방향은 DUT 안쪽 또는 미정이어야 합니다.", "current_orientation"));
            }
        }
        "wave_definition" if !matches!(value.as_str(), Some("power" | "pseudo" | "traveling" | "unknown")) =>
            return Err(Problem::new("E_UNSUPPORTED", "파 정의 또는 시간 규약이 지원 목록에 없습니다.", "wave_definition")),
        "phasor_convention" if !matches!(value.as_str(), Some("exp(+j*omega*t)" | "exp(-j*omega*t)" | "unknown")) =>
            return Err(Problem::new("E_UNSUPPORTED", "파 정의 또는 시간 규약이 지원 목록에 없습니다.", "wave_definition")),
        "source_refs" =>
        {
            let refs = value.as_array().filter(|items| items.len() <= 128)
                .ok_or_else(|| Problem::new("E_RESOURCE", "출처 참조 목록 상한을 초과했습니다.", "source_refs"))?;
            if refs.iter().any(|item| !text(item, 4096))
            {
                return Err(Problem::new("E_SCHEMA", "제어 문자 없는 유한 문자열이 필요합니다.", "source_refs"));
            }
        }
        "conditions" =>
        {
            if !value.is_null() && !value.is_object()
            {
                return Err(Problem::new("E_SCHEMA", "출처는 object, 조건은 object 또는 미정이어야 합니다.", "conditions"));
            }
            validate_conditions(value, 0)?;
            if canonical_bytes(value).map_or(true, |bytes| bytes.len() > 64 * 1024)
            {
                return Err(Problem::new("E_RESOURCE", "출처/조건 사본 64 KiB 상한을 초과했습니다.", "conditions"));
            }
        }
        _ => (),
    }
    Ok(())
}

fn validate_conditions(value: &Value, depth: usize) -> Candidate<()>
{
    if depth > 16
    {
        return Err(Problem::new("E_RESOURCE", "출처/조건의 깊이 상한을 초과했습니다.", "conditions"));
    }
    match value
    {
        Value::Array(items) =>
        {
            if items.len() > 1001
            {
                return Err(Problem::new("E_RESOURCE", "출처 목록 상한을 초과했습니다.", "conditions"));
            }
            for item in items
            {
                validate_conditions(item, depth + 1)?;
            }
        }
        Value::Object(fields) =>
        {
            if fields.len() > 128
            {
                return Err(Problem::new("E_RESOURCE", "출처 필드 상한을 초과했습니다.", "conditions"));
            }
            for (key,value) in fields
            {
                if key.trim().is_empty() || key.chars().count() > 256 || key.chars().any(|ch| ch < ' ')
                {
                    return Err(Problem::new("E_SCHEMA", "제어 문자 없는 유한 문자열이 필요합니다.", "conditions"));
                }
                validate_conditions(value, depth + 1)?;
            }
        }
        Value::String(text) if !text.is_empty() && (text.trim().is_empty() || text.chars().count() > 4096 || text.chars().any(|ch| ch < ' ')) =>
            return Err(Problem::new("E_SCHEMA", "제어 문자 없는 유한 문자열이 필요합니다.", "conditions")),
        _ => (),
    }
    Ok(())
}

/// @brief 공개 측정과 자료 가져오기가 같은 출처 JSON 제한을 사용하게 한다.
pub(super) fn validate_source_json(value: &Value) -> Result<()>
{
    validate_conditions(value, 0).map_err(|problem| {
        if problem.code == "E_RESOURCE"
        {
            Error::Resource(problem.message)
        }
        else
        {
            Error::Schema(problem.message)
        }
    })
}
