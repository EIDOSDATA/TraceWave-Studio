//! @brief 완료한 PCB 청크를 봉인하고 원문 해석을 공개 작업 수명과 연결한다.

use super::*;
use crate::project::drawing::pcb_board::cam::input::{
    gerber_identity,job_identity,read_gerber_package,read_job_package,read_xnc_package,xnc_identity,
};
use crate::project::drawing::pcb_board::import::{read_package,reader_identity};

impl Project
{
    /// @brief 다른 프로젝트를 여는 동안에도 접수한 읽기 작업을 유지한다.
    pub(crate) fn has_pcb_import_work(&self) -> bool
    {
        self.state.jobs.values().any(|job| {
            matches!(job.operation,Operation::PcbImportParse {..}) && matches!(job.state(),"queued" | "running" | "cancel_requested")
        })
    }

    /// @brief 전체 원문 해시를 검증한 뒤 보존 원문과 원래 접수 영수증을 같은 상태에 연결한다.
    pub(crate) fn admit_pcb_import_parse(&mut self, epoch: Uuid, key: &str, digest: String, id: Uuid, now: i64) -> Result<Value>
    {
        if let Some(response) = self.replay_job(epoch,key,&digest,now)?
        {
            return Ok(response);
        }
        self.check_epoch(epoch,now)?;
        let upload = self.state.pcb_imports.get(&id).ok_or_else(unknown_upload)?;
        if upload.status != TransferState::Uploading || upload.parse_job_id.is_some()
        {
            return Err(Error::Conflict("이미 봉인되었거나 폐기된 PCB 전송입니다."));
        }
        if upload.files.iter().any(|file| file.received != file.bytes)
        {
            return Err(Error::Conflict("모든 원문 바이트를 전송한 뒤 읽기를 시작하십시오."));
        }
        self.check_import_job_slot(&upload.format)?;
        let prefix = format!("{}/pcb-imports/{id}",self.api_path()?);
        let sources = self.complete_upload(id,&prefix,&upload.files)?;
        let lookup = external_key(epoch,key)?;
        let runtime = import_reader_identity(&upload.format)?;
        let job = Job::accept(digest,Some(self.head()),Operation::PcbImportParse {upload_id:id,runtime},now);
        self.publish_import_job(self.state.clone(),id,lookup,job,sources)
    }

    /// @brief 데스크톱 선택과 공개 전송이 같은 보존 한도와 작업 슬롯을 사용한다.
    pub(super) fn check_import_job_slot(&self, format: &str) -> Result<()>
    {
        if !PARSE_FORMATS.contains(&format) && !vendor::formats().any(|entry| entry == format)
        {
            return Err(Error::Unsupported("이 선언 형식의 네이티브 원문 읽기가 준비되지 않았습니다."));
        }
        if self.state.jobs.len() >= MAX_JOBS || self.receipt_count() >= MAX_RECEIPTS
            || self.state.jobs.values().filter(|job| job.state() == "queued").count() >= MAX_QUEUE
            || self.state.jobs.values().any(|job| {
                job.operation.uses_exchange_slot() && matches!(job.state(),"queued" | "running" | "cancel_requested")
            })
        {
            return Err(Error::Resource("PCB 원문 읽기와 같은 출력 작업 슬롯 또는 보존 상한을 확인하십시오."));
        }
        Ok(())
    }

    /// @brief 검증한 바이트, 읽기 작업과 원문 상태를 한 번에 게시한다.
    pub(super) fn publish_import_job(&mut self, mut state: State, id: Uuid, lookup: Uuid, job: Job,
        sources: Vec<(SourceFile,Vec<u8>)>) -> Result<Value>
    {
        let response = job.ack();
        let pending = state.pcb_imports.get_mut(&id).ok_or_else(unknown_upload)?;
        pending.status = TransferState::Sealed;
        pending.parse_job_id = Some(job.id);
        pending.source_files = sources.iter().map(|(source,_)| source.clone()).collect();
        state.jobs.insert(lookup,job);
        check_size(&serde_json::to_vec(&state)?)?;
        for (file,raw) in sources
        {
            self.seal_project_source(&file.artifact.uri,&raw)?;
        }
        self.publish_state(state)?;
        Ok(response)
    }

    /// @brief 선언한 파일·오프셋의 순서와 각 불변 청크를 대조하고 전체 해시를 확인한다.
    fn complete_upload(&self, id: Uuid, prefix: &str, files: &[UploadFile]) -> Result<Vec<(SourceFile,Vec<u8>)>>
    {
        let mut sources = Vec::with_capacity(files.len());
        let mut total = 0u64;
        for (index,file) in files.iter().enumerate()
        {
            total = total.checked_add(file.bytes).filter(|total| *total <= MAX_BYTES)
                .ok_or(Error::Resource("원문 봉인 합계가 16 MiB를 초과했습니다."))?;
            let name = json!(file.path);
            let name = source_filename(&name)?;
            let mut raw = Vec::with_capacity(file.bytes as usize);
            for chunk in &file.chunks
            {
                let suffix = format!("/pcb-imports/{id}/chunks/{index}/{}-{}.bin",raw.len(),chunk.sha256);
                if !chunk.uri.ends_with(&suffix) || !crate::archive::valid_digest(&chunk.sha256)
                    || (raw.len() as u64).checked_add(chunk.bytes).is_none_or(|count| count > file.bytes)
                {
                    return Err(Error::Integrity("청크의 원래 위치, 길이 또는 해시가 다릅니다."));
                }
                raw.extend(self.read_import_artifact(chunk,PCB_IMPORT_CHUNK_BYTES as u64)?);
            }
            let hash = sha256(&raw);
            if raw.len() as u64 != file.bytes || hash != file.sha256
            {
                return Err(Error::Integrity("전송 전체 길이 또는 선언 SHA-256이 다릅니다."));
            }
            sources.push((SourceFile {path:name.to_owned(),artifact:Artifact {
                uri:format!("{prefix}/raw/{name}"),bytes:file.bytes,sha256:hash,
            }},raw));
        }
        if sources.is_empty()
        {
            return Err(Error::Integrity("봉인할 PCB 전송의 원문 파일이 없습니다."));
        }
        Ok(sources)
    }

    /// @brief 편집 작업과 분리된 읽기 작업에서 고정 원문 보고서를 검증해 게시한다.
    pub(in crate::project) fn execute_pcb_import_parse(&self, job: &Job, id: Uuid, runtime: &Value) -> Result<Value>
    {
        let upload = self.state.pcb_imports.get(&id).ok_or_else(unknown_upload)?;
        if upload.status != TransferState::Sealed || upload.parse_job_id != Some(job.id) || *runtime != import_reader_identity(&upload.format)?
        {
            return Err(Error::Integrity("봉인 원문, 소유 작업 또는 parser 식별자가 다릅니다."));
        }
        let (prefix,total) = source_set(id,&upload.source_files)?;
        let parsed = if upload.format == CAM_FORMAT
        {
            let data = upload.source_files.iter().map(|file| self.read_import_artifact(&file.artifact,MAX_BYTES))
                .collect::<Result<Vec<_>>>()?;
            let files = upload.source_files.iter().zip(&data).map(|(file,raw)| (file.path.as_str(),raw.as_slice()))
                .collect::<Vec<_>>();
            read_job_package(&files,MAX_REPORT_BYTES)?
        }
        else
        {
            let [file] = upload.source_files.as_slice() else
            {
                return Err(Error::Unsupported("선택한 기판 형식의 원문 파일 하나를 지정하십시오."));
            };
            let raw = self.read_import_artifact(&file.artifact,MAX_BYTES)?;
            match upload.format.as_str()
            {
                XNC_FORMAT => read_xnc_package(&file.path,&raw,MAX_REPORT_BYTES)?,
                GERBER_FORMAT => read_gerber_package(&file.path,&raw,MAX_REPORT_BYTES)?,
                IPC_FORMAT => ipc::package(&file.path,&raw)?,
                ODB_FORMAT => odb::package(&file.path,&raw)?,
                format if vendor::formats().any(|entry| entry == format) => vendor::package(format,&file.path,&raw)?,
                _ => read_package(&upload.format,&file.path,&raw)?,
            }
        };
        let report_bytes = canonical_bytes(&parsed)?;
        if report_bytes.len() > MAX_REPORT_BYTES || total+report_bytes.len() as u64 > MAX_BYTES
        {
            return Err(Error::Resource("PCB 원문과 읽기 보고서 합계 또는 보고서 응답 상한을 초과했습니다."));
        }
        let loss_count = parsed["losses"].as_array().map_or(0,Vec::len);
        let report = Artifact {uri:format!("{prefix}/parsed/{}.json",job.run_id),
            bytes:report_bytes.len() as u64,sha256:sha256(&report_bytes)};
        let artifacts = report_artifacts(&report,&upload.source_files);
        let result = json!({"profile":PCB_IMPORT_PROFILE,"upload_id":id,"format":upload.format,"status":"parsed_unapplied",
            "report":report,"source_files":upload.source_files,"runtime":runtime,"loss_count":loss_count,
            "artifacts":artifacts,"manufacturing_verified":false,"physics_verified":false});
        self.seal_project_source(&report.uri,&report_bytes)?;
        Ok(result)
    }

    pub(super) fn read_import_artifact(&self, item: &Artifact, limit: u64) -> Result<Vec<u8>>
    {
        crate::archive::validate_path(&item.uri)?;
        let path = self.root.join(&item.uri);
        if !fs::symlink_metadata(&path)?.file_type().is_file() || path.canonicalize()? != path
        {
            return Err(Error::Integrity("PCB 보존 원문이 실제 소유한 일반 파일과 다릅니다."));
        }
        self.read_artifact_reference(&serde_json::to_value(item)?,limit)
    }

    /// @brief 재열기 때 parser를 실행하지 않고 이전 작업의 보고서와 출처를 검증한다.
    pub(super) fn read_pcb_import_report(&self, id: Uuid, upload: &Upload, job: &Job, result: &Value) -> Result<Value>
    {
        let Operation::PcbImportParse {upload_id,runtime} = &job.operation else
        {
            return Err(Error::Integrity("PCB 원문 읽기 작업의 종류가 다릅니다."));
        };
        if result["upload_id"] != json!(id) || result["format"] != upload.format || result["profile"] != PCB_IMPORT_PROFILE
            || result["status"] != "parsed_unapplied" || result["source_files"] != serde_json::to_value(&upload.source_files)?
            || *upload_id != id || result["runtime"] != *runtime
        {
            return Err(Error::Integrity("PCB 읽기 결과와 원래 출처가 다릅니다."));
        }
        let report: Artifact = serde_json::from_value(result["report"].clone())?;
        let (prefix,total) = source_set(id,&upload.source_files)?;
        if report.uri != format!("{prefix}/parsed/{}.json",job.run_id)
            || total.checked_add(report.bytes).is_none_or(|sum| sum > MAX_BYTES)
            || result["artifacts"] != serde_json::to_value(report_artifacts(&report,&upload.source_files))?
        {
            return Err(Error::Integrity("PCB 읽기 보고서의 소유 경로가 다릅니다."));
        }
        let bytes = self.read_import_artifact(&report,MAX_REPORT_BYTES as u64)?;
        let parsed: Value = serde_json::from_slice(&bytes)?;
        if parsed["schema"] != "rfad.pcb-parse/0.1" || parsed["format"] != upload.format || parsed["raw_preservation_required"] != true
            || parsed["manufacturing_verified"] != false || parsed["physics_verified"] != false
        {
            return Err(Error::Integrity("봉인한 PCB 원문 읽기 보고서의 형식이 다릅니다."));
        }
        let records = parsed["records"].as_array().filter(|records| records.len() == upload.source_files.len())
            .ok_or(Error::Integrity("PCB 읽기 보고서가 봉인한 전체 파일을 참조해야 합니다."))?;
        let paths: BTreeSet<_> = records.iter().filter_map(|record| record["path"].as_str()).collect();
        if paths.len() != upload.source_files.len() || upload.source_files.iter().any(|file| !paths.contains(file.path.as_str()))
            || parsed["losses"].as_array().is_none_or(|rows| json!(rows.len()) != result["loss_count"])
        {
            return Err(Error::Integrity("PCB 읽기 보고서의 원문 대응 또는 손실 기록 수가 다릅니다."));
        }
        Ok(parsed)
    }
}

pub(super) fn import_reader_identity(format: &str) -> Result<Value>
{
    match format
    {
        XNC_FORMAT => xnc_identity(),
        GERBER_FORMAT => gerber_identity(),
        CAM_FORMAT => job_identity(),
        IPC_FORMAT => ipc::identity(),
        ODB_FORMAT => odb::identity(),
        BOARD_FORMAT | FOOTPRINT_FORMAT => reader_identity(),
        format if vendor::formats().any(|entry| entry == format) => vendor::identity(format),
        _ => Err(Error::Unsupported("이 선언 형식의 네이티브 원문 읽기가 준비되지 않았습니다.")),
    }
}

/// @brief 여러 원문이 같은 소유 전송에 속하고 실제 파일 이름과 보존 바이트가 대응하는지 검사한다.
fn source_set(id: Uuid, sources: &[SourceFile]) -> Result<(&str,u64)>
{
    let prefix = sources.first().and_then(|file| file.artifact.uri.rsplit_once("/raw/")).map(|(prefix,_)| prefix)
        .filter(|prefix| prefix.starts_with("projects/") && prefix.ends_with(&format!("/pcb-imports/{id}")))
        .ok_or(Error::Integrity("봉인 원문의 소유 경로가 다릅니다."))?;
    if sources.len() > MAX_FILES
    {
        return Err(Error::Resource("봉인 원문의 파일 수 상한을 초과했습니다."));
    }
    let mut total = 0u64;
    let mut names = BTreeSet::new();
    for file in sources
    {
        crate::archive::validate_path(&file.artifact.uri)?;
        let name = json!(file.path);
        let name = source_filename(&name)?;
        let key: String = name.nfc().case_fold().collect();
        if file.artifact.uri != format!("{prefix}/raw/{name}") || !names.insert(key)
            || !crate::archive::valid_digest(&file.artifact.sha256)
        {
            return Err(Error::Integrity("봉인 원문의 파일명 또는 등록 SHA-256이 다릅니다."));
        }
        total = total.checked_add(file.artifact.bytes).filter(|total| *total <= MAX_BYTES && file.artifact.bytes > 0)
            .ok_or(Error::Resource("봉인 원문 합계가 16 MiB 상한을 초과했습니다."))?;
    }
    Ok((prefix,total))
}

fn report_artifacts<'a>(report: &'a Artifact, sources: &'a [SourceFile]) -> Vec<&'a Artifact>
{
    std::iter::once(report).chain(sources.iter().map(|file| &file.artifact)).collect()
}

/// @brief 원문 파일의 실제 층명·넷과 확인할 손실을 대응 폼의 기존 계약으로 반환한다.
pub(super) fn mapping_sources(report: &Value) -> Result<Value>
{
    let records = report["records"].as_array().ok_or(Error::Integrity("PCB 읽기 보고서에 원문 레코드가 없습니다."))?;
    let mut layers = Choices::default();
    let mut nets = Choices::default();
    let mut ipc_profile = false;
    let mut manufacturing_profile = false;
    let mut contact_count = 0;
    let mut stack_count = 0;
    let mut component_count = 0;
    let mut region_count = 0;
    for record in records
    {
        let data = &record["data"];
        if matches!(data["schema"].as_str(),Some("rfad.xnc-read/0.1" | "rfad.gerber-job-read/0.1"))
        {
            continue;
        }
        if data["schema"] == "rfad.gerber-read/0.1"
        {
            let file = record["path"].as_str().ok_or(Error::Integrity("Gerber 원문의 대응 이름이 필요합니다."))?;
            gerber_mapping(file,data,&mut layers,&mut nets)?;
            continue;
        }
        if data["schema"] == "rfad.vendor-pattern-read/0.1"
        {
            for region in rows(&data["regions"])
            {
                let name = region["layer"].as_str().ok_or(Error::Integrity("공급사 동박의 원문 층 이름이 필요합니다."))?;
                let side = region["side"].as_str().filter(|side| matches!(*side,"top" | "bottom"))
                    .ok_or(Error::Integrity("공급사 동박의 원래 면을 확인할 수 없습니다."))?;
                layers.add(name,json!({"source":name,"label":name,"role":"conductor","side":side}))?;
            }
            add_net(&mut nets,"",None)?;
            continue;
        }
        if matches!(data["schema"].as_str(),Some("rfad.ipc2581-read/0.1" | "rfad.odbpp-read/0.1"))
        {
            manufacturing_profile = data["editable_profile"].is_object();
            ipc_profile = manufacturing_profile && data["schema"] == "rfad.ipc2581-read/0.1";
            for row in rows(&data["editable_traces"])
            {
                manufacturing_layer(&mut layers,&row["layer"])?;
                manufacturing_net(&mut nets,&row["net"])?;
            }
            let earlier_layers = layers.rows.len();
            let earlier_nets = nets.rows.len();
            for pad in rows(&data["editable_pads"])
            {
                manufacturing_layer(&mut layers,&pad["layer"])?;
                manufacturing_net(&mut nets,&pad["net"])?;
                contact_count += 1;
            }
            for hole in rows(&data["editable_holes"])
            {
                for name in rows(&hole["span"])
                {
                    manufacturing_layer(&mut layers,name)?;
                }
                if hole["plating"] == "plated"
                {
                    manufacturing_net(&mut nets,&hole["net"])?;
                }
                contact_count += 1;
            }
            let contact_layers = layers.rows.len();
            let contact_nets = nets.rows.len();
            let mut region_layers = BTreeSet::new();
            let mut region_nets = BTreeSet::new();
            for region in rows(&data["editable_regions"])
            {
                let layer = manufacturing_layer(&mut layers,&region["layer"])?;
                let net = manufacturing_net(&mut nets,&region["net"])?;
                region_layers.insert(layer);
                region_nets.insert(net);
                region_count += 1;
            }
            layers.source_scopes(earlier_layers,contact_layers,&region_layers);
            nets.source_scopes(earlier_nets,contact_nets,&region_nets);
            stack_count += rows(&data["editable_stack"]).count();
            component_count += rows(&data["editable_components"]).count();
            continue;
        }
        if data["schema"] != "rfad.kicad-read/0.1"
        {
            return Err(Error::Unsupported("PCB 원문 대응 형식이 준비되지 않았습니다."));
        }
        let conductor: Vec<_> = rows(&data["layers"]).filter_map(|row| row["name"].as_str())
            .filter(|name| name.ends_with(".Cu")).collect();
        let conductor = if conductor.is_empty() {vec!["F.Cu","B.Cu"]} else {conductor};
        for item in rows(&data["shapes"])
        {
            if item["pad_type"] != "np_thru_hole"
            {
                let names: Vec<_> = if let Some(names) = item["layers"].as_array()
                {
                    names.iter().filter_map(Value::as_str).collect()
                }
                else
                {
                    item["layer"].as_str().into_iter().collect()
                };
                let all_copper = names.contains(&"*.Cu");
                for name in names
                {
                    add_material_layer(&mut layers,name)?;
                }
                if all_copper
                {
                    for name in &conductor
                    {
                        add_material_layer(&mut layers,name)?;
                    }
                }
            }
            let code = item["net_code"].as_u64().unwrap_or(0).to_string();
            let name = &item["net_name"];
            add_net(&mut nets,&code,name.as_str())?;
        }
        for item in rows(&data["keepouts"])
        {
            let name = item["layer"].as_str().ok_or(Error::Integrity("금지 영역에 원문 층이 필요합니다."))?;
            layers.add(name,json!({"source":name,"label":name,"role":"conductor","side":null}))?;
        }
        for item in rows(&data["artwork"])
        {
            if let Some(name) = item["layer"].as_str().filter(|name| name.ends_with(".Mask") || name.ends_with(".Paste"))
            {
                add_material_layer(&mut layers,name)?;
            }
        }
    }
    let losses = rows(&report["losses"]).map(|row| {
        let code = row["code"].as_str().unwrap_or("unknown");
        let message = row["message"].as_str().filter(|message| !message.is_empty()
            && ["vendor_","cam_","xnc_","ipc2581_","odbpp_"].iter().any(|prefix| code.starts_with(prefix))).map_or_else(
                || format!("원문에 보존되는 미지원 항목: {code}"),str::to_owned);
        Ok(json!({"id":canonical_hash(row)?,"message":message,"original":row}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(json!({"layers":layers.rows,"nets":nets.rows,"losses":losses,"manufacturing_profile_available":manufacturing_profile,
        "ipc_profile_available":ipc_profile,"region_count":region_count,"contact_count":contact_count,"stack_count":stack_count,
        "component_count":component_count}))
}

fn manufacturing_layer<'a>(layers: &mut Choices, value: &'a Value) -> Result<&'a str>
{
    let name = value.as_str().ok_or(Error::Integrity("제조 원문의 도체층 이름이 필요합니다."))?;
    layers.add(name,json!({"source":name,"label":name,"role":"conductor","side":null}))?;
    Ok(name)
}

fn manufacturing_net<'a>(nets: &mut Choices, value: &'a Value) -> Result<&'a str>
{
    let name = value.as_str().ok_or(Error::Integrity("제조 원문의 넷 값이 필요합니다."))?;
    add_net(nets,name,(!name.is_empty()).then_some(name))?;
    Ok(name)
}

/// @brief Gerber 속성에 실제 기록된 제조 역할과 객체별 연결 후보만 제공한다.
fn gerber_mapping(file: &str, data: &Value, layers: &mut Choices, nets: &mut Choices) -> Result<()>
{
    let function = data["file_attributes"][".FileFunction"].as_array();
    let role = function.and_then(|rows| rows.first()).and_then(Value::as_str);
    match role
    {
        Some("Copper") =>
        {
            layers.add(file,json!({"source":file,"label":file,"role":"conductor","side":null}))?;
            for object in rows(&data["objects"])
            {
                let name = object["attributes"][".N"].as_array().and_then(|names| names.first())
                    .and_then(Value::as_str).unwrap_or("");
                add_net(nets,name,(!name.is_empty()).then_some(name))?;
            }
        }
        Some("Soldermask" | "Paste") =>
        {
            let role = if role == Some("Soldermask") {"solder_mask"} else {"solder_paste"};
            let side = function.and_then(|rows| {
                if rows.iter().any(|row| row == "Top")
                {
                    Some("top")
                }
                else
                {
                    rows.iter().any(|row| row == "Bot" || row == "Bottom").then_some("bottom")
                }
            });
            layers.add(file,json!({"source":file,"label":file,"role":role,"side":side}))?;
        }
        _ => ()
    }
    Ok(())
}

fn add_net(nets: &mut Choices, key: &str, name: Option<&str>) -> Result<()>
{
    let label = name.filter(|name| !name.is_empty()).unwrap_or("이름과 연결 미정");
    let label = if !key.is_empty() && key.chars().all(char::is_numeric)
    {
        format!("{label} (코드 {key})")
    }
    else
    {
        label.to_owned()
    };
    nets.add(key,json!({"source":key,"label":label,"source_name":name}))
}

fn add_material_layer(layers: &mut Choices, name: &str) -> Result<()>
{
    if name.starts_with("*.")
    {
        return Ok(());
    }
    let (role,side) = if name.ends_with(".Cu")
    {
        ("conductor",None)
    }
    else if name.ends_with(".Mask") || name.ends_with(".Paste")
    {
        let role = if name.ends_with(".Mask") {"solder_mask"} else {"solder_paste"};
        (role,Some(if name.starts_with("F.") {"top"} else {"bottom"}))
    }
    else
    {
        return Ok(());
    };
    layers.add(name,json!({"source":name,"label":name,"role":role,"side":side}))
}

/// @brief 최초 출현 순서를 보존하며 원문 코드 또는 이름의 중복 정의를 대조한다.
#[derive(Default)]
struct Choices
{
    rows: Vec<Value>,
    keys: BTreeMap<String,usize>,
}

impl Choices
{
    fn add(&mut self, key: &str, item: Value) -> Result<()>
    {
        if let Some(index) = self.keys.get(key)
        {
            if self.rows[*index] != item
            {
                return Err(Error::Conflict("같은 파일 층 또는 넷의 원래 대응이 다릅니다."));
            }
        }
        else
        {
            self.keys.insert(key.to_owned(),self.rows.len());
            self.rows.push(item);
        }
        Ok(())
    }

    /// @brief 동박 중심선에 없는 항목을 실제 접촉과 채움에서 쓰인 범위로 표시한다.
    fn source_scopes(&mut self, earlier: usize, contacts: usize, regions: &BTreeSet<&str>)
    {
        for (offset,row) in self.rows[earlier..].iter_mut().enumerate()
        {
            if row["source"].as_str().is_some_and(|name| regions.contains(name))
            {
                row["regions_only"] = json!(true);
            }
            if earlier+offset < contacts
            {
                row["contacts_only"] = json!(true);
            }
        }
    }
}

fn rows(value: &Value) -> impl Iterator<Item=&Value>
{
    value.as_array().into_iter().flatten()
}
