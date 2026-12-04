//! @brief 저장한 원본을 OCCT 작업자 입력으로 투영하고 검증한 출력만 게시한다.

use crate::canonical::sha256;
use crate::inspection::length_mm;
use crate::mesh::{CAD_PROFILE, validate_mesh_bytes};
use crate::project::read_limited;
use crate::{Error, Project, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use time::OffsetDateTime;
use uuid::Uuid;

const FILE_LIMIT: u64 = 64 * 1024 * 1024;
const ASSEMBLY_LIMIT: u64 = 128 * 1024 * 1024;
const CAD_LIMIT: Duration = Duration::from_secs(120);

impl Project
{
    /// @brief 저장 개정에 고정한 네이티브 CAD 작업을 실행하고 게시 매니페스트 경로를 반환한다.
    pub fn build_cad(&self, executable: &Path) -> Result<PathBuf>
    {
        let executable = executable.canonicalize()?;
        let worker_hash = sha256(&read_limited(&executable, FILE_LIMIT)?);
        let revision = self.saved_revision();
        let source = self.read_revision(revision)?;
        let run = Uuid::new_v4();
        let source_hash = canonical_hash(&source)?;
        let snapshot = json!({
            "project_id":self.id(),"revision_id":revision,"snapshot_id":Uuid::new_v4(),
            "content_hash":source_hash,"schema_version":source["schema_version"],
            "canonical_version":"rfad.canonical/1.0","sealed_at":OffsetDateTime::now_utc().unix_timestamp(),
        });
        let (worker_input, mut maps) = projection(&source, &snapshot, run)?;
        let raw = canonical_bytes(&worker_input)?;
        let input_hash = sha256(&raw);
        let stage = tempfile::tempdir_in(&self.root)?;
        let input_path = stage.path().join("input.json");
        let output = stage.path().join("output");
        fs::write(&input_path, &raw)?;
        fs::create_dir(&output)?;
        run_worker(&executable, &[], &input_path, &output, stage.path())?;
        if worker_hash != sha256(&read_limited(&executable, FILE_LIMIT)?)
        {
            return Err(Error::Integrity("실행 중 CAD 작업자 파일이 바뀌었습니다."));
        }

        let mesh_bytes = read_limited(&output.join("mesh.json"), 16 * 1024 * 1024)?;
        let vias: Vec<_> = worker_input["shapes"].as_array().into_iter().flatten()
            .filter(|entity| entity["kind"] == "via").map(|entity| &entity["id"]).collect();
        if !vias.is_empty()
        {
            let mesh_json: Value = serde_json::from_slice(&mesh_bytes)?;
            bind_drilled_sources(&mut maps, &mesh_json, &vias)?;
        }
        let bodies = validate_mesh_bytes(&mesh_bytes, &snapshot, run, serde_json::from_value(maps.clone())?)?;
        let validation: Value = serde_json::from_slice(&read_limited(&output.join("validation.json"), 1024 * 1024)?)?;
        if validation["status"] != "passed_same_kernel" || validation["run_id"] != json!(run)
            || validation["body_count"].as_u64() != Some(bodies.len() as u64)
        {
            return Err(Error::Integrity("CAD 재수신 검증이 실행이나 표시 몸체와 다릅니다."));
        }
        fs::write(output.join("sidecar.json"), canonical_bytes(&json!({
            "schema":"rfad.step-sidecar/0.1","profile":CAD_PROFILE,"unit":"mm",
            "status":"generated_unverified","snapshot":snapshot,"run_id":run,
            "source_semantics":source,"body_map":maps,"projection_sha256":input_hash,
            "verification":validation,
        }))?)?;
        let relative = format!("projects/{}/artifacts/{run}", self.id());
        let mut artifacts = Vec::new();
        for (file, role, kind) in [
            ("model.step", "step", "model/step"),
            ("model.brep", "brep", "application/vnd.opencascade.brep"),
            ("mesh.json", "display_mesh", "application/json"),
            ("validation.json", "validation", "application/json"),
            ("sidecar.json", "sidecar", "application/json"),
        ]
        {
            let bytes = read_limited(&output.join(file), FILE_LIMIT)?;
            if bytes.is_empty() || (role == "step" && !step_ap242(&bytes))
            {
                return Err(Error::Integrity("CAD 출력이 비었거나 STEP AP242 형식이 다릅니다."));
            }
            artifacts.push(json!({
                "artifact_id":Uuid::new_v4(),"uri":format!("{relative}/{file}"),
                "sha256":sha256(&bytes),"bytes":bytes.len(),"producer":"tracewave-cad-worker",
                "role":role,"media_type":kind,"run_id":run,"snapshot_id":snapshot["snapshot_id"],
                "status":"generated_unverified","profile_id":CAD_PROFILE,
            }));
        }
        let manifest = json!({
            "schema":"rfad.cad-manifest/0.1","status":"generated_unverified","run_id":run,
            "snapshot":snapshot,"input_sha256":input_hash,"artifacts":artifacts,
            "runtime":{"engine":"OCCT","version":validation["occt"],"worker_sha256":worker_hash},
        });
        fs::write(output.join("manifest.json"), canonical_bytes(&manifest)?)?;
        let path = self.root.join(&relative);
        fs::create_dir_all(path.parent().expect("CAD 게시 경로에 상위 폴더가 필요합니다."))?;
        fs::rename(output, &path)?;
        Ok(path.join("manifest.json"))
    }

    /// @brief 지정한 외부 부품의 원본과 중첩 조립 STEP을 현재 저장 개정에 함께 게시한다.
    pub fn assemble_cad(&self, executable: &Path, request: &Path) -> Result<PathBuf>
    {
        let executable = executable.canonicalize()?;
        let worker_hash = sha256(&read_limited(&executable, FILE_LIMIT)?);
        let request = request.canonicalize()?;
        let base = request.parent().ok_or(Error::Schema("조립 요청에 상위 폴더가 필요합니다."))?;
        let source_bytes = read_limited(&request, 1024 * 1024)?;
        let mut input: Value = serde_json::from_slice(&source_bytes)?;
        if input["schema"] != "tracewave.cad-assembly/0.1"
        {
            return Err(Error::Version("지원하지 않는 조립 요청 형식입니다."));
        }
        let parts = input["parts"].as_array_mut().filter(|items| (1..128).contains(&items.len()))
            .ok_or(Error::Resource("조립에 외부 부품 한 개 이상이 필요합니다."))?;
        let revision = self.saved_revision();
        let source_hash = canonical_hash(&self.read_revision(revision)?)?;
        let stage = tempfile::tempdir_in(&self.root)?;
        let originals = stage.path().join("originals");
        fs::create_dir(&originals)?;
        let mut references = Vec::with_capacity(parts.len());
        let mut remaining = ASSEMBLY_LIMIT;
        for (index, part) in parts.iter_mut().enumerate()
        {
            let uri = part["uri"].as_str().ok_or(Error::Schema("외부 STEP의 상대 경로가 필요합니다."))?;
            let path = assembly_part(base, uri)?;
            let bytes = read_limited(&path, FILE_LIMIT.min(remaining))?;
            if bytes.is_empty()
            {
                return Err(Error::Schema("외부 STEP 부품이 비었습니다."));
            }
            remaining -= bytes.len() as u64;
            let copied = format!("originals/{index}.step");
            fs::write(stage.path().join(&copied), &bytes)?;
            references.push(json!({
                "id":part["id"],"source_uri":uri,"uri":copied,"bytes":bytes.len(),"sha256":sha256(&bytes),
            }));
            part["uri"] = json!(copied);
        }
        let input_path = stage.path().join("input.json");
        let projected = canonical_bytes(&input)?;
        fs::write(&input_path, &projected)?;
        let output = stage.path().join("output");
        fs::create_dir(&output)?;
        run_worker(&executable, &["assemble"], &input_path, &output, stage.path())?;
        if worker_hash != sha256(&read_limited(&executable, FILE_LIMIT)?)
        {
            return Err(Error::Integrity("실행 중 CAD 작업자 파일이 바뀌었습니다."));
        }
        let step = read_limited(&output.join("assembly.step"), FILE_LIMIT)?;
        let validation = read_limited(&output.join("assembly-validation.json"), 4 * 1024 * 1024)?;
        let checked: Value = serde_json::from_slice(&validation)?;
        if !step_ap242(&step) || checked["status"] != "passed_same_kernel"
            || checked["placement_count"].as_u64().is_none_or(|count| count == 0)
        {
            return Err(Error::Integrity("조립 STEP 또는 재수신 검증 자료가 유효하지 않습니다."));
        }
        for (index, reference) in references.iter().enumerate()
        {
            let bytes = read_limited(&originals.join(format!("{index}.step")), FILE_LIMIT)?;
            if reference["sha256"].as_str() != Some(&sha256(&bytes))
            {
                return Err(Error::Integrity("작업 중 외부 STEP 사본이 바뀌었습니다."));
            }
        }
        let run = Uuid::new_v4();
        let path = self.root.join("projects").join(self.id().to_string()).join("artifacts").join(run.to_string());
        let files = [("request.json", &source_bytes), ("input.json", &projected),
            ("assembly.step", &step), ("assembly-validation.json", &validation)];
        let files: Vec<_> = files.into_iter().map(|(name, bytes)| json!({
            "uri":name,"bytes":bytes.len(),"sha256":sha256(bytes),
        })).collect();
        fs::write(output.join("request.json"), source_bytes)?;
        fs::rename(input_path, output.join("input.json"))?;
        fs::rename(originals, output.join("originals"))?;
        fs::write(output.join("manifest.json"), canonical_bytes(&json!({
            "schema":"tracewave.cad-assembly-result/0.1","status":"generated_unverified","run_id":run,
            "project_id":self.id(),"revision_id":revision,"source_hash":source_hash,"worker_sha256":worker_hash,
            "original_parts":references,"artifacts":files,
        }))?)?;
        fs::create_dir_all(path.parent().expect("조립 게시 경로에 상위 폴더가 필요합니다."))?;
        fs::rename(output, &path)?;
        Ok(path.join("manifest.json"))
    }
}

fn assembly_part(base: &Path, uri: &str) -> Result<PathBuf>
{
    if uri.contains(['\\', ':', '\0']) || uri.split('/').any(|segment| matches!(segment, "" | "." | ".."))
    {
        return Err(Error::Schema("부품의 작업 폴더 내부 상대 경로가 필요합니다."));
    }
    let path = base.join(uri).canonicalize()?;
    if !path.starts_with(base) || !path.is_file()
    {
        return Err(Error::Schema("부품은 작업 폴더 내부의 STEP 파일이어야 합니다."));
    }
    Ok(path)
}

fn run_worker(executable: &Path, arguments: &[&str], input: &Path, output: &Path, root: &Path) -> Result<()>
{
    let mut child = Command::new(executable).args(arguments).arg(input).arg(output).current_dir(root)
        .stdin(Stdio::null()).stdout(Stdio::null())
        .stderr(File::create(root.join("stderr.log"))?).spawn()?;
    let started = Instant::now();
    loop
    {
        match child.try_wait()
        {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err(Error::Geometry("OCCT 작업자가 형상 생성에 실패했습니다.")),
            Ok(None) if started.elapsed() < CAD_LIMIT =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            result =>
            {
                let _ = child.kill();
                child.wait()?;
                result?;
                return Err(Error::Resource("CAD 작업자 실행 시간이 초과됐습니다."));
            }
        }
    }
}

fn projection(source: &Value, snapshot: &Value, run: Uuid) -> Result<(Value, Value)>
{
    let board = &source["board"];
    if source.get("pcb").is_some() || source["extensions"].get("rfad.physical_setup").is_some()
    {
        return Err(Error::Unsupported("PCB 제조·외부 환경을 포함하는 CAD 투영을 지원하지 않습니다."));
    }
    let frame = &source["frames"]["board"];
    if frame["id"] != board["frame_id"]
        || frame["translation_si"] != json!([0.0, 0.0, 0.0])
        || frame["rotation"] != json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    {
        return Err(Error::Unsupported("항등 기판 좌표계가 필요합니다."));
    }
    let board_id = &board["id"];
    let cutouts = project_cutouts(source, board, frame)?;
    let cut_ids: Vec<_> = cutouts.iter().map(|cut| cut["id"].clone()).collect();
    let outline = &board["outline"];
    let projected = match outline["kind"].as_str()
    {
        Some("rectangle") => json!({"id":board_id,"width_mm":required_length(source, &outline["width"])?,
            "height_mm":required_length(source, &outline["height"])?}),
        Some("circle") => json!({"id":board_id,"kind":"circle","center_mm":position(source, &outline["center"])?,
            "radius_mm":required_length(source, &outline["radius"])?}),
        _ => return Err(Error::Unsupported("사각형과 원형 기판의 CAD 투영을 지원합니다.")),
    };
    let mut layers = Vec::new();
    let mut shapes = Vec::new();
    let mut maps = Vec::new();
    for layer in source["stackup"].as_array().ok_or(Error::Schema("CAD 적층이 필요합니다."))?
    {
        let id = &layer["id"];
        let role = &layer["role"];
        layers.push(json!({"id":id,"role":role,"material_id":layer["material_id"],
            "z_min_mm":required_length(source, &layer["z_min"])?,
            "thickness_mm":required_length(source, &layer["thickness"])?}));
        if role == "dielectric"
        {
            let mut sources = vec![board_id, id];
            sources.extend(&cut_ids);
            sources.sort_by_key(|value| value.as_str());
            maps.push(json!({"id":id,"layer_id":id,"role":role,"source_entity_ids":sources}));
        }
    }
    for geometry in source["geometry"].as_array().ok_or(Error::Schema("CAD 도체 목록이 필요합니다."))?
    {
        if geometry["include_in_export"] == false
        {
            continue;
        }
        if geometry["frame_id"] != frame["id"]
        {
            return Err(Error::Unsupported("기판 좌표계의 도체만 투영할 수 있습니다."));
        }
        let id = &geometry["id"];
        let layer = &geometry["layer_id"];
        let mut entity = json!({"id":id,"layer_id":layer,"kind":geometry["kind"],
            "material_ref":geometry["material_ref"],"net_id":geometry["net_id"]});
        match geometry["kind"].as_str()
        {
            Some("line_path") =>
            {
                entity["width_mm"] = json!(required_length(source, &geometry["width"])?);
                entity["start_mm"] = json!(position(source, &geometry["start"])?);
                entity["end_mm"] = json!(position(source, &geometry["end"])?);
            }
            Some("arc_path") =>
            {
                entity["width_mm"] = json!(required_length(source, &geometry["width"])?);
                entity["center_mm"] = json!(position(source, &geometry["center"])?);
                entity["radius_mm"] = json!(required_length(source, &geometry["radius"])?);
                entity["start_angle_deg"] = json!(degrees(source, &geometry["start_angle"])?);
                entity["sweep_angle_deg"] = json!(degrees(source, &geometry["sweep_angle"])?);
            }
            Some("pad") =>
            {
                entity["pad_shape"] = geometry["pad_shape"].clone();
                entity["center_mm"] = json!(position(source, &geometry["center"])?);
                entity["size_mm"] = json!(position(source, &geometry["size"])?);
                entity["rotation_deg"] = json!(degrees(source, &geometry["rotation"])?);
            }
            Some("via") =>
            {
                entity["center_mm"] = json!(position(source, &geometry["center"])?);
                entity["end_layer_id"] = geometry["end_layer_id"].clone();
                entity["finished_hole_diameter_mm"] = json!(required_length(source, &geometry["finished_hole_diameter"])?);
                entity["plating_thickness_mm"] = json!(required_length(source, &geometry["plating_thickness"])?);
                entity["tool_hole_diameter_mm"] = json!(length_mm(source, &geometry["tool_hole_diameter"])?);
                entity["pad_ids"] = geometry["pad_ids"].clone();
                entity["fill"] = geometry["fill"].clone();
            }
            _ => return Err(Error::Unsupported("CAD 투영은 선·원호·패드·관통 비아를 지원합니다.")),
        }
        shapes.push(entity);
        maps.push(json!({"id":id,"layer_id":layer,"role":"conductor","source_entity_ids":[id]}));
    }
    let mut input = json!({
        "schema":"rfad.cad-input/0.1","profile":CAD_PROFILE,"unit":"mm","angle_unit":"deg","tolerance_mm":1e-6,
        "project_id":snapshot["project_id"],"revision_id":snapshot["revision_id"],"source_hash":snapshot["content_hash"],
        "snapshot":snapshot,"run_id":run,"board":projected,"layers":layers,"shapes":shapes,"omissions":[],
        "transform":{"rotation":frame["rotation"],"translation_mm":[0.0, 0.0, 0.0]},
    });
    if !cutouts.is_empty()
    {
        input["mechanical"] = json!({"cutouts":cutouts});
    }
    Ok((input, Value::Array(maps)))
}

fn project_cutouts(source: &Value, board: &Value, frame: &Value) -> Result<Vec<Value>>
{
    let Some(cutouts) = board.get("cutouts") else
    {
        return Ok(Vec::new());
    };
    let cutouts = cutouts.as_array().filter(|cuts| cuts.len() <= 16)
        .ok_or(Error::Resource("기판 내부 절삭은 최대 16개를 지원합니다."))?;
    let mut projected = Vec::with_capacity(cutouts.len());
    for cut in cutouts
    {
        if cut["frame_id"] != frame["id"] || cut["surface_cut_ids"].as_array().is_none_or(|ids| !ids.is_empty())
        {
            return Err(Error::Unsupported("기판 좌표계에서 별도 도체 절삭을 요구하지 않는 내부 절삭만 지원합니다."));
        }
        let shape = &cut["shape"];
        let geometry = match shape["kind"].as_str()
        {
            Some("circle") => json!({
                "kind":"circle","center_mm":position(source, &shape["center"])?,
                "diameter_mm":required_length(source, &shape["diameter"])?,
            }),
            Some("capsule") => json!({
                "kind":"capsule","center_mm":position(source, &shape["center"])?,
                "finished_length_mm":required_length(source, &shape["finished_length"])?,
                "finished_width_mm":required_length(source, &shape["finished_width"])?,
                "rotation_deg":degrees(source, &shape["rotation"])?,
            }),
            Some("polygon") if shape["holes"].as_array().is_some_and(Vec::is_empty) =>
            {
                let outer = shape["outer"].as_array().filter(|points| (3..=64).contains(&points.len()))
                    .ok_or(Error::Geometry("기판 절삭 다각형의 외곽은 3~64점이어야 합니다."))?;
                let outer: Vec<_> = outer.iter().map(|point| position(source, point)).collect::<Result<_>>()?;
                json!({"kind":"polygon","outer_mm":outer})
            }
            _ => return Err(Error::Unsupported("원형·캡슐·단일 다각형의 내부 절삭을 지원합니다.")),
        };
        projected.push(json!({"id":cut["id"],"shape":geometry}));
    }
    Ok(projected)
}

fn bind_drilled_sources(maps: &mut Value, mesh: &Value, vias: &[&Value]) -> Result<()>
{
    let bodies = mesh["bodies"].as_array().ok_or(Error::Integrity("절삭한 CAD 몸체 목록이 필요합니다."))?;
    let maps = maps.as_array_mut().expect("투영한 CAD 몸체 목록이 필요합니다.");
    for map in maps
    {
        let actual = bodies.iter().find(|body| body["id"] == map["id"])
            .ok_or(Error::Integrity("절삭 뒤 CAD 몸체 ID가 다릅니다."))?;
        let actual = actual["source_entity_ids"].as_array()
            .ok_or(Error::Integrity("절삭한 CAD 몸체의 출처 목록이 필요합니다."))?;
        let required = map["source_entity_ids"].as_array().expect("투영한 원본 출처가 필요합니다.");
        if !required.iter().all(|id| actual.contains(id))
            || actual.iter().any(|id| !required.contains(id) && !vias.contains(&id))
        {
            return Err(Error::Integrity("절삭한 CAD 몸체의 원본 또는 공구 식별자가 다릅니다."));
        }
        map["source_entity_ids"] = Value::Array(actual.clone());
    }
    Ok(())
}

fn required_length(doc: &Value, value: &Value) -> Result<f64>
{
    length_mm(doc, value)?.ok_or(Error::Unit("CAD에 필요한 길이 수량이 미정입니다."))
}

fn position(doc: &Value, value: &Value) -> Result<[f64; 2]>
{
    if value.as_array().is_none_or(|point| point.len() != 2)
    {
        return Err(Error::Schema("CAD에 필요한 평면 좌표가 없습니다."));
    }
    Ok([required_length(doc, &value[0])?, required_length(doc, &value[1])?])
}

fn degrees(doc: &Value, value: &Value) -> Result<f64>
{
    let quantity = value["parameter_id"].as_str()
        .map_or(value, |id| &doc["parameters"][id]["quantity"]);
    if quantity["dimension"] != "angle"
    {
        return Err(Error::Unit("CAD 원호의 각도 수량이 필요합니다."));
    }
    quantity["value_si"].as_f64().map(f64::to_degrees)
        .ok_or(Error::Unit("CAD 원호의 각도가 미정입니다."))
}

fn step_ap242(bytes: &[u8]) -> bool
{
    let header = &bytes[..bytes.len().min(65536)];
    header.starts_with(b"ISO-10303-21;")
        && header.windows(b"AP242_MANAGED_MODEL_BASED_3D_ENGINEERING".len())
            .any(|part| part == b"AP242_MANAGED_MODEL_BASED_3D_ENGINEERING")
}
