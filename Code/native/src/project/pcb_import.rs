//! @brief 공개 PCB 원문의 선언, 유한 청크 전송과 권위 진행 기록을 보존한다.

use super::*;
use super::drawing::pcb_board::cam::input::{GERBER_FORMAT,XNC_FORMAT};
use base64::{Engine, engine::general_purpose::STANDARD};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

mod adoption;
pub(super) use adoption::scene::{attach_features as attach_scene_features, show as candidate_scene};
pub(super) use adoption::placement::Motion as PcbPlacementMotion;
mod desktop;
mod ipc;
mod manufacturing;
mod odb;
pub(super) mod patch;
mod reception;
mod vendor;
use ipc::IPC_FORMAT;
use odb::ODB_FORMAT;
pub use desktop::SelectedPcbSources;

pub(crate) const PCB_IMPORT_PROFILE: &str = "rfad.pcb-import/0.1";
pub(crate) const PCB_IMPORT_CHUNK_BYTES: usize = 256 * 1024;
pub(crate) const PCB_IMPORT_WORKSPACE_LIMIT: usize = 64;
const MAX_FILES: usize = 40;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_UPLOADS: usize = 16;
const MAX_REPORT_BYTES: usize = 768 * 1024;
const PARSE_FORMATS: &[&str] = &[BOARD_FORMAT,FOOTPRINT_FORMAT,XNC_FORMAT,GERBER_FORMAT,CAM_FORMAT,IPC_FORMAT,ODB_FORMAT];
const FORMATS: &[&str] = &["gerber_job", "gerber_x2", "ipc2581_revc", "kicad_mod", "kicad_pcb", "odbpp_zip", "xnc"];
const RENESAS_SOURCE: &str = "https://lpccs-docs.renesas.com/DA14531_HW_Design_Examples/index.html";
const VENDORS: &[(&str, &str, &str, &str)] = &[
    ("vendor_renesas_ifa", "Renesas 전폭 IFA / 2.4 GHz",
        "AN-B-027 DXF ZIP 또는 ant_ifa.dxf을 선택하세요. 그림 3의 상·하부 동박.", RENESAS_SOURCE),
    ("vendor_renesas_ifa_v1", "Renesas 축소 IFA 1 / 2.4 GHz",
        "AN-B-027 DXF ZIP 또는 ant_ifa-v1.dxf을 선택하세요. 그림 8의 동박.", RENESAS_SOURCE),
    ("vendor_renesas_ifa_v2", "Renesas 축소 IFA 2 / 2.4 GHz",
        "AN-B-027 DXF ZIP 또는 ant_ifa-v2.dxf을 선택하세요. 그림 13의 동박.", RENESAS_SOURCE),
    ("vendor_renesas_ifa_ss", "Renesas 단층 IFA / 2.4 GHz",
        "AN-B-027 DXF ZIP 또는 ant_ifa_ss.dxf을 선택하세요. 그림 28의 상부 동박.", RENESAS_SOURCE),
    ("vendor_renesas_zor", "Renesas ZOR / 2.4 GHz",
        "AN-B-027 DXF ZIP 또는 ant_zor.dxf을 선택하세요. 그림 18·23의 상·하부 DXF 동박.", RENESAS_SOURCE),
    ("vendor_ti_cc2511", "TI CC2511 USB IFA / 2.4 GHz",
        "CC2511 USB 참조 설계 ZIP 또는 IFA_USB.spl을 선택하세요. X/Y는 도체 경계 왼쪽 아래 기준입니다.",
        "https://www.ti.com/lit/an/swra117d/swra117d.pdf"),
    ("vendor_ti_cc25xx_dipole", "TI CC25xx 접힌 다이폴 / 2.4 GHz",
        "CC25xxEM 참조 설계 ZIP 또는 CC25xx_Folded_Dipole.spl을 선택하세요. X/Y는 도체 경계 왼쪽 아래 기준입니다.",
        "https://www.ti.com/lit/an/swra118/swra118.pdf"),
    ("vendor_qorvo_wb003", "Qorvo WB003 Mini-Hoe / UWB",
        "WB003.zip 또는 Mini-Hoe_Antenna_Gerbers.zip을 선택하세요. 안테나와 CPW 상면 접지, 하면 접지의 원본 원점을 사용합니다.",
        "https://www.qorvo.com/products/p/DW1000"),
];

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Upload
{
    format: String,
    status: TransferState,
    created_at: i64,
    files: Vec<UploadFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parse_job_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) applied_revision: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    source_files: Vec<SourceFile>,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum TransferState
{
    Uploading,
    Abandoned,
    Sealed,
}

#[derive(Clone, Deserialize, Serialize)]
struct UploadFile
{
    path: String,
    bytes: u64,
    sha256: String,
    received: u64,
    chunks: Vec<Artifact>,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
struct Artifact
{
    uri: String,
    bytes: u64,
    sha256: String,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
struct SourceFile
{
    path: String,
    artifact: Artifact,
}

/// @brief 전송만 변경하는 공개 요청의 원문을 검증할 때까지 빌려 쓴다.
pub(crate) enum PcbTransfer<'a>
{
    Begin {input: &'a Value, workspace_full: bool},
    Chunk {upload: Uuid, path: &'a Value, offset: &'a Value, content: &'a Value},
    Abandon(Uuid),
}

pub(crate) fn pcb_import_capabilities() -> Value
{
    let formats: BTreeSet<_> = FORMATS.iter().copied().chain(VENDORS.iter().map(|row| row.0)).collect();
    let parse_formats: Vec<_> = PARSE_FORMATS.iter().copied().chain(vendor::formats()).collect();
    let apply_formats: Vec<_> = [BOARD_FORMAT,FOOTPRINT_FORMAT,XNC_FORMAT,GERBER_FORMAT,CAM_FORMAT,IPC_FORMAT,ODB_FORMAT]
        .into_iter().chain(vendor::formats()).collect();
    json!({"profile":PCB_IMPORT_PROFILE,"formats":formats,"parse_formats":parse_formats,"runtime_configured":true,"max_files":MAX_FILES,
        "source_and_report_bytes":MAX_BYTES,"chunk_bytes":PCB_IMPORT_CHUNK_BYTES,"preview_required":true,
        "atomic_apply":true,"apply_formats":apply_formats,"manufacturing_verified":false,"physics_verified":false})
}

/// @brief 보존 ZIP에 원래 PCB의 레코드 교체와 정확한 역방향 명령을 고정한다.
pub(crate) fn archive_pcb_import_commands(before: &Value, after: &Value, reason: &str) -> Result<(Value,Value)>
{
    let forward = patch::build(before,after,"import.apply",reason)?;
    let inverse = patch::build(after,before,"history.restore",reason)?;
    Ok((json!({"type":"pcb.features.replace","payload":forward.payload}),
        json!({"type":"pcb.features.replace","payload":inverse.payload})))
}

impl Project
{
    /// @brief 현재 원본의 기판, 좌표계, 층·넷과 저장된 전송 진행을 읽는다.
    pub fn pcb_import_context(&self) -> Result<Value>
    {
        let document = self.read_revision(self.head())?;
        let uploads: Vec<_> = self.state.pcb_imports.iter().map(|(id,upload)| {
            let name = &upload.files.first().ok_or(Error::Integrity("보존 전송에 원문 선언이 없습니다."))?.path;
            let label = if upload.files.len() > 1
            {
                format!("{name} 외 {}개",upload.files.len()-1)
            }
            else
            {
                name.clone()
            };
            Ok(json!({"upload_id":id,"format":upload.format,"status":upload.status,"parse_job_id":upload.parse_job_id,
                "applied_revision":upload.applied_revision,"created_at":upload.created_at,"label":label}))
        }).collect::<Result<_>>()?;
        let vendors: Vec<_> = VENDORS.iter().map(|(format,label,description,source_url)| {
            json!({"format":format,"label":label,"description":description,"source_url":source_url})
        }).collect();
        let result = json!({"profile":PCB_IMPORT_PROFILE,"project_id":self.id(),"revision_id":self.head(),
            "board_id":document["board"]["id"],"frame_id":document["frames"]["board"]["id"],
            "layers":project_fields(&document["stackup"],&["id","name","role","order"]),
            "artwork_layers":project_fields(&document["pcb"]["artwork_layers"],&["id","name","role","side","use_state"]),
            "nets":project_fields(&document["nets"],&["id","name"]),"uploads":uploads,
            "limits":{"files":MAX_FILES,"source_and_report_bytes":MAX_BYTES,"chunk_bytes":PCB_IMPORT_CHUNK_BYTES},
            "vendor_patterns":vendors,"runtime_configured":true});
        if canonical_bytes(&result)?.len() > 512 * 1024
        {
            return Err(Error::Resource("가져오기 작업과 현재 층·넷이 공개 조회 상한을 초과했습니다."));
        }
        Ok(result)
    }

    /// @brief 선택 프로젝트가 보존한 전송 파일의 선언과 접수 길이를 반환한다.
    pub fn pcb_import_get(&self, id: Uuid) -> Result<Value>
    {
        let upload = self.state.pcb_imports.get(&id).ok_or_else(unknown_upload)?;
        let files: Vec<_> = upload.files.iter().map(|file| {
            json!({"path":file.path,"bytes":file.bytes,"sha256":file.sha256,"received":file.received})
        }).collect();
        let job = upload.parse_job_id.map(|id| self.state.jobs.values().find(|job| job.id == id)
            .ok_or(Error::Integrity("봉인 원문과 연결한 읽기 작업이 없습니다."))).transpose()?;
        let completed_job = job.filter(|job| job.state() == "completed");
        let completed = completed_job.and_then(|job| job.events.last())
            .and_then(|event| event.get("operation_result"));
        let error = job.and_then(|job| job.events.iter().rev().find_map(|event| event.get("error")));
        let mut result = json!({"profile":PCB_IMPORT_PROFILE,"upload_id":id,"format":upload.format,"status":upload.status,
            "files":files,"parse_job_id":upload.parse_job_id,"parse_state":job.map(Job::state),
            "result":completed,"applied_revision":upload.applied_revision,"error":error});
        if let (Some(job),Some(completed)) = (completed_job,completed)
        {
            let report = self.read_pcb_import_report(id,upload,job,completed)?;
            result["mapping_sources"] = reception::mapping_sources(&report)?;
            result["parsed"] = report;
        }
        if canonical_bytes(&result)?.len() > MAX_REPORT_BYTES
        {
            return Err(Error::Resource("PCB 읽기 보고서와 원문 대응의 조회 상한을 초과했습니다."));
        }
        Ok(result)
    }

    /// @brief 다른 출처의 요청과 구분해 같은 epoch와 키의 전송 응답을 다시 제공한다.
    pub(crate) fn pcb_import_receipt(&self, key: Uuid, now: i64) -> Result<Value>
    {
        let receipt = self.state.pcb_import_receipts.get(&key);
        if let Some(record) = self.state.receipts.get(&key)
            && matches!(record.native_command,Some(NativeCommand::PcbImport {..}))
        {
            let (status,response) = if record.public.as_ref().is_some_and(|public| public.expires_at > now)
            {
                ("found",Some(adoption::apply_response(record)?))
            }
            else
            {
                ("expired",None)
            };
            return Ok(json!({"authoritative":true,"status":status,"response":response,"may_resubmit":false}));
        }
        if let Some(job) = self.state.jobs.get(&key)
        {
            if matches!(job.operation,Operation::PcbImportParse {..})
            {
                let (status,response) = if job.expires_at > now {("found",Some(job.ack()))} else {("expired",None)};
                return Ok(json!({"authoritative":true,"status":status,"response":response,"may_resubmit":false}));
            }
        }
        if receipt.is_none() && (self.response_receipt(key).is_some() || self.state.receipts.contains_key(&key)
            || self.state.jobs.contains_key(&key))
        {
            return Err(Error::Conflict("다른 기능에서 발급한 가져오기 영수증입니다."));
        }
        let (status,response) = match receipt
        {
            Some(record) if record.expires_at > now => ("found",Some(&record.response)),
            Some(_) => ("expired",None),
            None => ("unresolved",None),
        };
        Ok(json!({"authoritative":true,"status":status,"response":response,"may_resubmit":false}))
    }

    /// @brief 청크를 불변 파일로 게시한 뒤 진행과 영수증을 같은 상태에 원자 기록한다.
    pub(crate) fn pcb_import_transfer(&mut self, epoch: Uuid, key: &str, digest: String,
        transfer: PcbTransfer<'_>, now: i64) -> Result<Value>
    {
        let key = external_key(epoch,key)?;
        if let Some(receipt) = self.state.pcb_import_receipts.get(&key)
        {
            check_cached_request(receipt.expires_at,&receipt.digest,&digest,now)?;
            return Ok(receipt.response.clone());
        }
        self.reject_other_response_key(key,&digest,now)?;
        if self.state.receipts.contains_key(&key) || self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."));
        }
        self.check_epoch(epoch,now)?;
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("PCB 원문 전송 영수증의 보존 상한에 도달했습니다."));
        }
        let mut state = self.state.clone();
        let mut pending_chunk = None;
        let response = match transfer
        {
            PcbTransfer::Begin {input,workspace_full} =>
            {
                let (format,files) = declared_files(input)?;
                if workspace_full || state.pcb_imports.len() >= MAX_UPLOADS
                {
                    return Err(Error::Resource("가져오기 원문 보존은 작업영역 64개/프로젝트 16개입니다."));
                }
                let id = Uuid::new_v4();
                state.pcb_imports.insert(id,Upload {format,status:TransferState::Uploading,created_at:now,files,
                    parse_job_id:None,applied_revision:None,source_files:Vec::new()});
                json!({"upload_id":id,"status":"uploading","chunk_bytes":PCB_IMPORT_CHUNK_BYTES})
            }
            PcbTransfer::Chunk {upload:id,path,offset,content} =>
            {
                let name = source_filename(path)?;
                let offset = offset.as_u64().ok_or(Error::Schema("전송 위치는 음수가 아닌 정수입니다."))?;
                let raw = decode_chunk(content)?;
                let session = state.pcb_imports.get_mut(&id).ok_or_else(unknown_upload)?;
                let (index,file) = session.files.iter_mut().enumerate().find(|(_,file)| file.path == name)
                    .ok_or_else(wrong_progress)?;
                let bytes = raw.len() as u64;
                if session.status != TransferState::Uploading || file.received != offset
                {
                    return Err(wrong_progress());
                }
                let received = file.received.checked_add(bytes).filter(|length| *length <= file.bytes).ok_or_else(wrong_progress)?;
                let sha256 = sha256(&raw);
                let uri = format!("{}/pcb-imports/{id}/chunks/{index}/{offset}-{sha256}.bin",self.api_path()?);
                file.chunks.push(Artifact {uri:uri.clone(),bytes,sha256});
                file.received = received;
                pending_chunk = Some((uri,raw));
                json!({"upload_id":id,"path":file.path,"received":received,"complete":received == file.bytes})
            }
            PcbTransfer::Abandon(id) =>
            {
                let upload = state.pcb_imports.get_mut(&id).ok_or_else(unknown_upload)?;
                if upload.status != TransferState::Uploading
                {
                    return Err(Error::Conflict("전송 중인 원문만 폐기 상태로 바꿀 수 있습니다."));
                }
                upload.status = TransferState::Abandoned;
                json!({"upload_id":id,"status":"abandoned","raw_preserved":true})
            }
        };
        state.pcb_import_receipts.insert(key,ResponseReceipt {digest,expires_at:now+RETENTION_SECONDS,response:response.clone()});
        if let Some((uri,raw)) = pending_chunk
        {
            check_size(&serde_json::to_vec(&state)?)?;
            self.seal_project_source(&uri,&raw)?;
        }
        self.publish_state(state)?;
        Ok(response)
    }
}

/// @brief 원문의 표시 이름을 보존하고 별칭이나 경로를 사용한 선언을 거른다.
fn source_filename(value: &Value) -> Result<&str>
{
    let name = value.as_str().filter(|name| (1..=120).contains(&name.chars().count()) && !name.contains('/'))
        .ok_or(Error::Schema("가져올 원문은 유효한 단일 파일명이어야 합니다."))?;
    crate::archive::validate_path(name)?;
    Ok(name)
}

fn declared_files(input: &Value) -> Result<(String,Vec<UploadFile>)>
{
    let format = input["format"].as_str().ok_or(Error::Unsupported("지원하는 PCB 가져오기 형식을 선택하십시오."))?;
    let vendor = VENDORS.iter().any(|row| row.0 == format);
    if !vendor && !FORMATS.contains(&format)
    {
        return Err(Error::Unsupported("지원하는 PCB 가져오기 형식을 선택하십시오."));
    }
    let rows = input["files"].as_array().filter(|rows| (1..=MAX_FILES).contains(&rows.len()))
        .ok_or(Error::Resource("가져오기 원문은 1~40개 파일입니다."))?;
    if (vendor || format == "odbpp_zip") && rows.len() != 1
    {
        return Err(Error::Schema("선택한 형식의 원문 또는 ZIP 하나를 선택하십시오."));
    }
    let mut files = Vec::with_capacity(rows.len());
    let mut names = BTreeSet::new();
    let mut total = 0;
    for row in rows
    {
        if !row.as_object().is_some_and(|row| row.len() == 3 && ["path","bytes","sha256"].iter().all(|name| row.contains_key(*name)))
        {
            return Err(Error::Schema("원문 파일의 이름, 바이트 수 및 SHA-256을 선언하십시오."));
        }
        let path = source_filename(&row["path"])?;
        let hash = row["sha256"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Schema("원문 선언에는 소문자 SHA-256이 필요합니다."))?;
        let bytes = row["bytes"].as_u64().filter(|bytes| (1..=MAX_BYTES).contains(bytes))
            .ok_or(Error::Resource("원문 파일의 크기가 유효하지 않습니다."))?;
        let alias: String = path.nfc().case_fold().collect();
        if !names.insert(alias)
        {
            return Err(Error::Resource("원문 파일명이 중복됩니다."));
        }
        total += bytes;
        if total > MAX_BYTES
        {
            return Err(Error::Resource("가져올 원문 합계가 16 MiB를 초과했습니다."));
        }
        files.push(UploadFile {path:path.to_owned(),bytes,sha256:hash.to_owned(),received:0,chunks:Vec::new()});
    }
    Ok((format.to_owned(),files))
}

fn decode_chunk(value: &Value) -> Result<Vec<u8>>
{
    let error = || Error::Resource("원문 청크는 256 KiB 이하의 정규 base64여야 합니다.");
    let encoded = value.as_str().filter(|data| (1..=PCB_IMPORT_CHUNK_BYTES.div_ceil(3)*4).contains(&data.len()))
        .ok_or_else(error)?;
    let raw = STANDARD.decode(encoded).map_err(|_| error())?;
    if raw.is_empty() || raw.len() > PCB_IMPORT_CHUNK_BYTES || STANDARD.encode(&raw) != encoded
    {
        return Err(error());
    }
    Ok(raw)
}

fn unknown_upload() -> Error
{
    Error::Conflict("이 가져오기 원문이 선택한 프로젝트에 속하지 않습니다.")
}

fn wrong_progress() -> Error
{
    Error::Conflict("원문 전송 위치, 파일 또는 상태가 달라졌습니다. 권위 진행 상태를 조회하십시오.")
}

fn project_fields(source: &Value, keys: &[&str]) -> Vec<Value>
{
    source.as_array().into_iter().flatten().map(|row| {
        Value::Object(keys.iter().map(|key| ((*key).to_owned(),row[key].clone())).collect())
    }).collect()
}
