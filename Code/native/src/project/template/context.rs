//! @brief 템플릿 선택에 필요한 원래 도체 층, 목표와 보존 인스턴스를 읽는다.

use super::{ARC, IFA, MAX_RESULT_BYTES, PROFILE, Project, cards, input, key, preserved_origins, rows};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use std::f64::consts::PI;
use uuid::Uuid;

mod assumptions;
mod desktop_source;

impl Project
{
    /// @brief 현재 개정을 고정하고 사용자 치수와 출처를 변경하지 않은 템플릿 문맥을 제공한다.
    pub(crate) fn template_context(&self, expected: Uuid) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("템플릿 요청의 기준 개정이 현재 개정과 다릅니다."));
        }
        let document = self.read_revision(expected)?;
        let board = &document["board"];
        let board_summary = (!board.is_null()).then(|| json!({"id": board["id"], "kind": board["outline"]["kind"]}));
        let bindings: Vec<_> = rows(&document["stackup"]).iter().filter(|layer| layer["role"] == "conductor")
            .map(|layer| json!({"layer_id": layer["id"], "label": layer["name"], "material_id": layer["material_id"]}))
            .collect();
        let targets: Vec<_> = rows(&document["targets"]).iter().map(|target|
        {
            json!({"id": target["id"], "revision_id": target["revision_id"], "name": target["name"],
                "layout_note": goal_layout_note(&document, target)})
        }).collect();
        let instances: Vec<_> = preserved_origins(&document)
            .map_err(|_| Error::Integrity("보존 템플릿 인스턴스의 출처 또는 해시가 다릅니다."))?
            .iter().map(|record| instance_status(&document, record)).collect();
        let result = json!({"profile": PROFILE, "project_id": self.id(), "expected_revision": expected,
            "new_instance_id": Uuid::new_v4(), "cards": cards(), "board": board_summary, "frame_id": board["frame_id"],
            "bindings": bindings, "targets": targets, "instances": instances, "physical_defaults_supplied": false});
        if canonical_bytes(&result)?.len() > MAX_RESULT_BYTES
        {
            return Err(Error::Resource("템플릿 조회 응답이 256 KiB를 초과했습니다."));
        }
        Ok(result)
    }
}

/// @brief 보존한 문헌, 적용 입력과 현재 형상 치수를 같은 출처 표에서 대조한다.
pub(in crate::project) fn project_evidence_records(document: &Value) -> Result<Vec<Value>>
{
    use crate::project::project_evidence::display;
    let origins = preserved_origins(document)
        .map_err(|_| Error::Integrity("보존 템플릿 인스턴스의 출처 또는 해시가 다릅니다."))?;
    if origins.is_empty()
    {
        return Ok(Vec::new());
    }
    let objects: std::collections::BTreeMap<_,_> = rows(&document["geometry"]).iter().map(|row| (key(row),row)).collect();
    let dimensions = [("radius","반지름"),("width","폭"),("diameter","지름"),("start_angle","시작각"),
        ("sweep_angle","회전각"),("start","시작점"),("end","끝점"),("center","중심")];
    let mut records = Vec::new();
    for record in origins
    {
        let card = &record["card"];
        let mut values: Vec<_> = rows(&card["input_fields"]).iter().map(|field| {
            let key = field["key"].as_str().unwrap_or("");
            json!([field["label"],display(&card["reference_inputs"][key]["quantity"]),
                display(&record["inputs"][key]),"아래 생성 객체의 현재 치수 참고"])
        }).collect();
        for original in rows(&record["objects"]["geometry"]).iter().take(8)
        {
            let current = objects.get(key(original)).copied();
            let name = |object: &Value| -> Option<String> {
                ["name","label"].into_iter().find_map(|field| object[field].as_str().filter(|name| !name.is_empty()).map(str::to_owned))
            };
            let label = name(original).unwrap_or_else(|| original["kind"].as_str().unwrap_or("형상").to_owned());
            let current_name = current.map(|current| name(current).unwrap_or_else(|| label.clone()))
                .unwrap_or_else(|| "현재 개정에 없음".to_owned());
            values.push(json!([label,"생성 객체의 표시 이름",label,current_name]));
            for (key,caption) in dimensions
            {
                if let Some(original) = original.get(key)
                {
                    let edited = current.map_or_else(|| "현재 개정에 없음".to_owned(),|row| display(&row[key]));
                    values.push(json!([caption,label,display(original),edited]));
                }
            }
        }
        let source = &card["source"];
        let evidence = &card["evidence"];
        let status = instance_status(document,record);
        let mut notes = vec![source.get("scope").cloned().unwrap_or(json!(""))];
        notes.extend_from_slice(rows(&source["references"]));
        let note = |label: &str, value: &Value| json!(format!("{label} {}",value.as_str().unwrap_or("")));
        notes.extend([note("기준 개정",&record["base_revision"]),note("보존 사본 SHA-256",&record["source_document_hash"]),
            note("채택 기록 SHA-256",&record["record_hash"]),status["generation"]["summary"].clone(),
            json!(format!("생성 후 수정 또는 삭제 {}개",rows(&status["changes"]).len()))]);
        for (key,caption) in [("archive_path","원문 경로"),("archive_sha256","원문 SHA-256"),
            ("inner_member","원문 내부 항목"),("inner_sha256","내부 항목 SHA-256")]
        {
            if evidence[key].as_str().is_some_and(|value| !value.is_empty())
            {
                notes.push(note(caption,&evidence[key]));
            }
        }
        let mut assumptions = rows(&card["assumptions"]).to_vec();
        assumptions.extend_from_slice(rows(&card["limitations"]));
        if record["port_recipe"].is_null()
        {
            assumptions.push(json!("이 생성에는 급전 정의를 포함하지 않았습니다."));
        }
        for (key,caption) in [("omitted","생략"),("unknown","미정")]
        {
            assumptions.extend(rows(&evidence[key]).iter().map(|item| json!(format!("{caption}: {}",display(item)))));
        }
        assumptions::append(record, &mut notes, &mut assumptions);
        let lines = |items: &[Value]| items.iter().take(20).map(display).collect::<Vec<_>>().join("\n");
        records.push(json!({"label":card["name"],"values":values,"source":lines(&notes),"assumptions":lines(&assumptions)}));
    }
    Ok(records)
}

/// @brief 목표 주파수와 현재 외곽만으로 이상적인 초기 길이의 배치 범위를 표시한다.
pub(super) fn goal_layout_note(document: &Value, target: &Value) -> Option<Value>
{
    let (frequency, source, path_m) = input::goal_quarter_wave(target)?;
    let length = path_m * 1000.0;
    if !length.is_finite() || length <= 0.0
    {
        return None;
    }
    let radius = length / PI;
    let outline = &document["board"]["outline"];
    let (outside_arc, outside_ifa) = match outline["kind"].as_str()
    {
        Some("rectangle") =>
        {
            let sides = length_mm(document, &outline["width"]).zip(length_mm(document, &outline["height"]));
            (sides.map(|(width, height)| radius > width.min(height) || 2.0 * radius > width.max(height)),
                sides.map(|(width, height)| length > width + height))
        }
        Some("circle") => (length_mm(document, &outline["radius"]).map(|board_radius| radius > board_radius), None),
        _ => (None, None),
    };
    let arc = json!({"card": ARC, "size_kind": "semicircle_radius_mm", "size_mm": radius, "outside_ideal_envelope": outside_arc});
    let mut ifa = json!({"card": IFA, "size_kind": "total_trace_path_mm", "size_mm": length, "outside_ideal_envelope": outside_ifa});
    if outline["kind"] == "circle"
    {
        ifa["board_supported"] = json!(false);
    }
    Some(json!({"profile": "rfad.goal-layout-note/0.1", "scope": "ideal_free_space_quarter_wave_geometry",
        "frequency_hz": frequency, "frequency_source": source, "target_id": target["id"],
        "target_revision_id": target["revision_id"], "candidates": [arc, ifa], "material_assigned": false,
        "physical_validation": false}))
}

/// @brief 외곽에 연결된 매개변수 또는 리터럴이 제공하는 길이만 읽는다.
fn length_mm(document: &Value, quantity: &Value) -> Option<f64>
{
    let quantity = quantity["parameter_id"].as_str().map_or(quantity, |id| &document["parameters"][id]["quantity"]);
    quantity["value_si"].as_f64().map(|metres| metres / 0.001)
}

/// @brief 인스턴스 사본에 기록된 원래 객체와 현재 개정의 수정·삭제 차이를 보고한다.
fn instance_status(document: &Value, record: &Value) -> Value
{
    let mut changes = Vec::new();
    if let Some(parameters) = record["objects"]["parameters"].as_object()
    {
        for (id, original) in parameters
        {
            let current = document["parameters"].get(id);
            if current != Some(original)
            {
                changes.push(change("parameters", id, current.is_some()));
            }
        }
    }
    for collection in ["nets", "geometry", "ports"]
    {
        for original in rows(&record["objects"][collection])
        {
            let id = key(original);
            let current = rows(&document[collection]).iter().find(|object| key(object) == id);
            if current != Some(original)
            {
                changes.push(change(collection, id, current.is_some()));
            }
        }
    }
    let card = &record["card"];
    json!({"instance_id": record["id"], "template_id": card["template_id"], "version": card["version"],
        "record_hash": record["record_hash"], "changes": changes, "support": card["support"],
        "generation": input::generation(card, &record["inputs"], &record["initial_estimate"]),
        "evaluation_status": "not_evaluated"})
}

/// @brief 원래 객체 식별자와 현재 편집 상태를 연결한다.
fn change(collection: &str, id: &str, exists: bool) -> Value
{
    let status = if exists { "modified" } else { "removed" };
    json!({"collection": collection, "id": id, "status": status})
}
