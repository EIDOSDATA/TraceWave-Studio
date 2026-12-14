//! @brief 봉인한 PCB 실행에서 XY 필드와 같은 좌표계의 기판 및 상면 시트 윤곽만 읽는다.

use crate::inspection::length_mm;
use crate::jobs::Operation;
use crate::solver::prepare_native_plan;
use crate::{Error, FieldQuery, Project, Result};
use serde_json::{Value, json};

impl Project
{
    /// @brief 전계와 같은 실행의 상면을 XY로 투영한다. 도체와 기록 단면의 교차를 뜻하지 않는다.
    /// @details 원래 계획을 메모리에서 재투영해 좌표와 객체 대응을 확인한다. 해석 작업을 접수하지 않는다.
    /// @param source 결과 선택 원본이다.
    /// @param pin 선택 당시 개정과 데이터에 고정한 식별자다.
    /// @param monitor 조회한 모니터 전체다. HDF5 참조와 성분별 Yee 위치를 함께 대조한다.
    /// @param component 해당 모니터에서 표시하는 성분의 설명이다.
    /// @param normal XY 단면의 법선 축 번호 2다.
    /// @param plane 해당 성분의 실제 Z 표본 번호다.
    /// @return 원래 해석 좌표계의 mm 단위 기판 범위와 상면 다각형, 개정과 원문 참조다.
    #[doc(hidden)]
    pub fn desktop_field_projection(
        &self, source: &Value, pin: &Value, monitor: &Value, component: &Value, normal: usize, plane: usize,
    ) -> Result<Value>
    {
        if normal != 2
        {
            return Err(Error::Unsupported("기판 상면은 XY 단면에서만 겹쳐 볼 수 있습니다."));
        }
        let resolved = self.pinned_source(source, pin)?;
        let run = resolved.producer(source)?.ok_or(Error::MissingArtifact("원래 PCB 전계 실행이 없습니다."))?;
        let (reference, plan) = self.sealed_pcb_result(run)?;
        let snapshot = &plan["snapshot"];
        let job = self.completed_solver_job(run)?;
        let Operation::SolverRun { prepared_plan, .. } = &job.operation else
        {
            return Err(Error::Integrity("전계 실행의 준비 계획이 없습니다."));
        };
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        let origin = &manifest["provenance"];
        if origin["input_scope"] != "saved_pcb" || origin["run_id"] != json!(run)
            || resolved.document != plan["source_semantics"] || resolved.dataset["provenance"] != *origin
            || origin["analysis_plan_id"] != reference["plan_id"]
            || origin["prepared_plan_id"] != prepared_plan["prepared_plan_id"]
            || origin["prepared_plan_hash"] != prepared_plan["content_hash"]
            || origin["project_id"] != snapshot["project_id"] || origin["revision_id"] != snapshot["revision_id"]
            || origin["source_hash"] != snapshot["content_hash"]
        {
            return Err(Error::Integrity("선택한 실행과 기판 형상의 원래 개정 또는 준비 기록이 다릅니다."));
        }
        let (native_bytes, native_ref) = self.read_solver_raw(job, &manifest, "case.json")?;
        let (mapping_bytes, mapping_ref) = self.read_solver_raw(job, &manifest, "projection.json")?;
        let native: Value = serde_json::from_slice(&native_bytes)?;
        let mapping: Value = serde_json::from_slice(&mapping_bytes)?;
        if native_ref["sha256"] != origin["case_sha256"] || native != plan["case"]["native"]
            || mapping != plan["case"]["projection"] || mapping["field_recording"] != manifest["field_recording"]
        {
            return Err(Error::Integrity("기판 투영과 전계 기록의 원본 해석 입력이 다릅니다."));
        }
        let description = self.solver_fields(run, FieldQuery::Describe)?;
        let z = plane_height(&description, monitor, component, plane)?;
        let document = &plan["source_semantics"];
        check_frames(document)?;
        prepare_native_plan(&plan)?;
        let mut view = top_sheets(document, &native, &mapping)?;
        view["run_id"] = json!(run);
        view["revision_id"] = snapshot["revision_id"].clone();
        view["snapshot_id"] = snapshot["snapshot_id"].clone();
        view["source_hash"] = snapshot["content_hash"].clone();
        view["case_sha256"] = native_ref["sha256"].clone();
        view["projection_sha256"] = mapping_ref["sha256"].clone();
        view["source_ref"] = monitor["source_ref"].clone();
        view["frequency_hz"] = monitor["frequency_hz"][0].clone();
        view["position_mm"] = json!(z);
        Ok(view)
    }
}

/// @brief 같은 모니터 ID를 가진 다른 실행의 표본이나 다른 성분의 단면 위치를 받아들이지 않는다.
fn plane_height(description: &Value, monitor: &Value, component: &Value, plane: usize) -> Result<f64>
{
    if description["status"] != "available"
        || !description["monitors"].as_array().is_some_and(|rows| rows.contains(monitor))
        || !monitor["components"].as_array().is_some_and(|rows| rows.contains(component))
    {
        return Err(Error::Integrity("전계의 원문이나 성분별 좌표가 선택한 실행과 다릅니다."));
    }
    let axes = &component["coordinates_mm"];
    if ["x", "y"].iter().any(|axis| axes[*axis].as_array().is_none_or(|values| values.len() < 2))
    {
        return Err(Error::Unsupported("상면을 겹쳐 보려면 X와 Y에 각각 두 개 이상의 실제 표본이 필요합니다."));
    }
    axes["z"].get(plane).and_then(Value::as_f64).filter(|value| value.is_finite())
        .ok_or(Error::Geometry("선택한 전계 성분에 해당 Z 표본이 없습니다."))
}

/// @brief 원점과 축 방향을 그대로 사용할 수 있는 오른손 기판 좌표계만 허용한다.
fn check_frames(document: &Value) -> Result<()>
{
    let board = &document["frames"]["board"];
    let world = &document["frames"]["world"];
    if !board["id"].is_string() || !world["id"].is_string() || board["id"] == world["id"]
        || board["id"] != document["board"]["frame_id"] || board["parent_frame_id"] != world["id"]
        || !world["parent_frame_id"].is_null()
    {
        return Err(Error::Integrity("기판의 기준 좌표계 연결이 다릅니다."));
    }
    for frame in [board, world]
    {
        let rotation: [[f64; 3]; 3] = serde_json::from_value(frame["rotation"].clone())?;
        let origin: [f64; 3] = serde_json::from_value(frame["translation_si"].clone())?;
        if frame["handedness"] != "right" || origin != [0.; 3]
            || rotation != [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
        {
            return Err(Error::Unsupported("기판과 전계의 원점 또는 축 방향이 다릅니다."));
        }
    }
    Ok(())
}

/// @brief 검증된 네이티브 형상의 실제 속성 번호로 시트를 찾아 기판 좌표계의 다각형을 보존한다.
fn top_sheets(document: &Value, native: &Value, mapping: &Value) -> Result<Value>
{
    let board = &document["board"];
    let outline = &board["outline"];
    if outline["kind"] != "rectangle" || mapping["conductor_model"] != "conducting_sheet"
    {
        return Err(Error::Unsupported("직사각 기판에 기록한 도체 시트의 상면 투영만 지원합니다."));
    }
    let length = |value: &Value| length_mm(document, value)?.ok_or(Error::Unit("기판의 실제 길이가 없습니다."));
    let width = length(&outline["width"])?;
    let height = length(&outline["height"])?;
    let layer = document["stackup"].as_array().and_then(|rows| rows.last())
        .filter(|row| row["role"] == "conductor" && row["id"].is_string())
        .ok_or(Error::MissingArtifact("기판의 상부 동박층이 없습니다."))?;
    let contact = length(&layer["z_min"])?;
    let properties = native["properties"].as_array().ok_or(Error::Integrity("원래 해석의 형상이 없습니다."))?;
    let sources = mapping["property_sources"].as_array().filter(|rows| rows.len() == properties.len())
        .ok_or(Error::Integrity("해석 형상과 원본 객체의 대응 수가 다릅니다."))?;
    let mut sheets = Vec::new();
    let mut sheet_z = None;
    for (index, (shape, source)) in properties.iter().zip(sources).enumerate()
    {
        if source["property_index"] != json!(index)
        {
            return Err(Error::Integrity("도체 시트의 속성 번호가 원래 형상 순서와 다릅니다."));
        }
        if source["layer_id"] != layer["id"]
        {
            continue;
        }
        let z = shape["z_mm"].as_f64().ok_or(Error::Integrity("상면의 시트 위치가 없습니다."))?;
        if shape["model"] != "conducting_sheet" || !source["geometry_id"].is_string()
            || shape["z_mm"] != source["conducting_sheet"]["sheet_z_mm"]
            || (z - contact).abs() > 1e-8 || sheet_z.is_some_and(|prior| prior != z)
            || shape["polygons_mm"].as_array().is_none_or(|rings| rings.is_empty())
        {
            return Err(Error::Integrity("상부 도체의 실제 시트 위치, 형상 또는 출처가 다릅니다."));
        }
        sheet_z = Some(z);
        sheets.push(json!({"geometry_id":source["geometry_id"], "layer_id":layer["id"],
            "polygons_mm":shape["polygons_mm"]}));
    }
    let z = sheet_z.ok_or(Error::MissingArtifact("이 실행에는 상면에 표시할 도체 시트가 없습니다."))?;
    Ok(json!({"board_id":board["id"], "board_bounds_mm":[[0.,width],[0.,height]],
        "sheet_z_mm":z, "sheets":sheets}))
}

#[cfg(test)]
mod tests;
