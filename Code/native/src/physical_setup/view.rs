//! @brief 현재 물리 구성의 공개 편집 양식과 단면 검토를 읽는다.

use super::*;

/// @brief 원본의 편집값과 기준 단면, 포함 상태를 변경 없이 조회한다.
pub(crate) fn read(document: &Value, section: Section, id: Option<Uuid>, cad_configured: bool) -> Result<Value>
{
    let setup = model(document)?;
    let selected = record(&setup, section, id)?;
    let exists = !selected.is_null();
    let row = if exists {selected} else {empty_record(section)};
    let mut records = Map::new();
    for collection in [Section::Surface, Section::Scenario, Section::Part]
    {
        records.insert(collection.name().to_owned(), json!(rows(&setup, collection.collection().expect("목록 이름이 필요합니다."))?
            .iter().map(|item| json!({"id":item["id"],"name":item["name"]})).collect::<Vec<_>>()));
    }
    let replacements = rows(&setup, "parts")?.iter().filter(|item| item["kind"] == "step" && item["id"] != json!(id))
        .map(|item| json!({"id":item["id"],"name":item["name"]})).collect::<Vec<_>>();
    let step = row.get("step").filter(|source| !source.is_null()).map(|source| json!({"name":source["name"],"sha256":source["sha256"]}));
    Ok(json!({
        "profile":PROFILE,"project_id":document["project_id"],"revision_id":document["revision_id"],
        "section":section.name(),"record_id":id,"exists":exists,"records":records,
        "fields":descriptors(document, &setup, section, &row)?,"replacement_sources":replacements,
        "source_refs":row.get("source_refs").cloned().unwrap_or_else(|| json!([])),"step":step,
        "cad_configured":cad_configured,"active_scenario_id":setup["active_scenario_id"],
        "stack_review":stack_review(document, &setup)?,"em_status":em_exclusions(&setup)?,
        "condition_status":"project_conditions_unconfirmed",
    }))
}

fn label(key: &str) -> &'static str
{
    match key
    {
        "name" => "이름",
        "kind" => "종류",
        "side" => "면",
        "coverage" => "피복 범위",
        "material_id" => "재료",
        "scenario_id" => "설치 시나리오",
        "visible" => "3D 표시",
        "include_in_em" => "해석 포함",
        "include_in_export" => "STEP 출력 포함",
        "nominal" => "명목 총두께",
        "scope" => "총두께 범위",
        "offset" => "외면에서 간격",
        "thickness" => "최종 두께",
        "supply_thickness" => "공급 두께 (본드플라이용)",
        "x" => "X",
        "y" => "Y",
        "z" => "Z",
        "width" => "폭",
        "height" => "길이",
        "depth" => "높이",
        "yaw" => "Z축 회전",
        "case_thickness" => "벽과 덮개 두께 (케이스용)",
        "instance_replacements" => "말단 교체 및 원본과 새 면 대응",
        "instance_offsets" => "STEP 말단 배치와 원점, 평면, 축 맞춤",
        "openings" => "개구 (mm, 줄마다 X Y 폭 길이)",
        "active_scenario_id" => "활성 시나리오",
        _ => unreachable!("등록하지 않은 물리 구성의 편집 필드입니다."),
    }
}

fn descriptors(document: &Value, setup: &Value, section: Section, row: &Value) -> Result<Vec<Value>>
{
    section.fields().iter().map(|&key| {
        let mut descriptor = if let Some(choices) = options(document, setup, section, key)
        {
            json!({"kind":"choice","choices":choices,"value":row[key].as_str().unwrap_or("")})
        }
        else if FLAGS.contains(&key)
        {
            json!({"kind":"bool","value":row[key]})
        }
        else
        {
            match key
            {
                "name" => json!({"kind":"text","value":row[key]}),
                "openings" => json!({"kind":"lines","value":opening_text(document, &row[key])?}),
                "instance_offsets" | "instance_replacements" => json!({"kind":"lines","value":instance_text(&row[key], key)}),
                key =>
                {
                    let original = row.get(key).cloned().unwrap_or_else(|| missing(key));
                    json!({"kind":"quantity","unit":unit(key).1,"value":display_quantity(document, &original, key)?,"original":original})
                }
            }
        };
        descriptor["key"] = json!(key);
        descriptor["label"] = json!(label(key));
        Ok(descriptor)
    }).collect()
}

fn opening_text(document: &Value, openings: &Value) -> Result<String>
{
    openings.as_array().into_iter().flatten().map(|row| {
        let columns = RECTANGLE.iter().map(|&key| {
            let value = display_quantity(document, &row[key], key)?;
            Ok(if value.is_empty() {"-".to_owned()} else {value})
        }).collect::<Result<Vec<_>>>()?;
        Ok(columns.join(" "))
    }).collect::<Result<Vec<_>>>().map(|lines| lines.join("\n"))
}

fn path_text(path: &Value) -> String
{
    path.as_array().into_iter().flatten().map(Value::to_string).collect::<Vec<_>>().join(".")
}

/// @brief 원본의 말단 배치 및 교체를 공개 편집 문자열에 맞춰 보여 준다.
pub(super) fn instance_text(records: &Value, key: &str) -> String
{
    records.as_array().into_iter().flatten().map(|row| {
        let path = path_text(&row["path"]);
        if key == "instance_replacements"
        {
            let donor = row["source_part_id"].as_str().unwrap_or_default();
            let faces = row["faces"].as_array().into_iter().flatten().map(|pair| format!("{}={}", pair[0], pair[1]));
            return [path, donor.to_owned()].into_iter().chain(faces).collect::<Vec<_>>().join(" ");
        }
        if let Some(mate) = row.get("mate")
        {
            return format!("{path} {} {} = {} {} {}", mate["kind"].as_str().unwrap_or_default(),
                mate["face"], path_text(&mate["target_path"]), mate["target_face"], mate["sense"].as_str().unwrap_or_default());
        }
        let (position, separator) = match row.get("target_origin_mm")
        {
            Some(target) => (target, " = "),
            None => (&row["translation_mm"], " "),
        };
        let transform = [position, &row["rotation_deg"]].into_iter().flat_map(|axis| {
            axis.as_array().into_iter().flatten().filter_map(Value::as_f64)
        }).map(|number| display_number(number, 17)).collect::<Vec<_>>().join(" ");
        format!("{path}{separator}{transform}")
    }).collect::<Vec<_>>().join("\n")
}

pub(crate) fn stack_review(document: &Value, setup: &Value) -> Result<Value>
{
    let mut layers = Vec::new();
    let mut intervals = Vec::new();
    let mut thicknesses = Vec::new();
    for layer in document["stackup"].as_array().into_iter().flatten()
    {
        let lower = quantity_value(document, &layer["z_min"], "z")?;
        let thickness = quantity_value(document, &layer["thickness"], "thickness")?;
        let upper = lower.zip(thickness).map(|(lower, thickness)| lower + thickness);
        layers.push(json!({"id":layer["id"],"name":layer["name"],"role":layer["role"],"material_id":layer["material_id"],
            "z_min":lower,"z_max":upper,"thickness":thickness,"thickness_input":layer["thickness"]}));
        intervals.push(lower.zip(upper));
        thicknesses.push(thickness);
    }
    let base = if !intervals.is_empty() && intervals.iter().all(Option::is_some)
    {
        let first = intervals.first().copied().flatten().expect("첫 기본 층 위치가 필요합니다.");
        let last = intervals.last().copied().flatten().expect("마지막 기본 층 위치가 필요합니다.");
        Some([first.0, last.1])
    }
    else
    {
        None
    };
    let mut gaps = Vec::new();
    if base.is_some()
    {
        for (index, pair) in intervals.windows(2).enumerate()
        {
            let before = pair[0].expect("확인한 적층 위치가 필요합니다.").1;
            let after = pair[1].expect("확인한 적층 위치가 필요합니다.").0;
            let gap = after - before;
            let ulp = |number: f64| number.abs().next_up() - number.abs();
            if gap > 8. * ulp(after).max(ulp(before))
            {
                gaps.push(json!({"from":layers[index]["id"],"to":layers[index+1]["id"],"length_si":gap}));
            }
        }
    }
    let mut extent = base;
    let mut surfaces = Vec::new();
    for row in rows(setup, "surfaces")?
    {
        let offset = quantity_value(document, &row["offset"], "offset")?;
        let thickness = quantity_value(document, &row["thickness"], "thickness")?;
        let interval = base.zip(offset.zip(thickness)).and_then(|([lower, upper], (offset, thickness))| {
            let ends = if row["side"] == "top"
            {
                [upper + offset, upper + offset + thickness]
            }
            else
            {
                [lower - offset - thickness, lower - offset]
            };
            (ends.iter().all(|value| value.is_finite()) && ends[1] > ends[0]).then_some(ends)
        });
        extent = extent.zip(interval).map(|(bounds, surface)| [bounds[0].min(surface[0]), bounds[1].max(surface[1])]);
        surfaces.push(json!({"id":row["id"],"name":row["name"],"side":row["side"],"thickness_si":thickness,"interval_si":interval}));
    }
    let nominal = if setup["stack"].is_null() {None} else {quantity_value(document, &setup["stack"]["nominal"], "nominal")?};
    let total = extent.map(|ends| ends[1] - ends[0]);
    let base_extent = base.map(|ends| ends[1] - ends[0]);
    let measured = match setup["stack"]["scope"].as_str()
    {
        Some("base") => base_extent,
        Some("with_surfaces") => total,
        _ => None,
    };
    let base_sum = if thicknesses.is_empty() {None} else {thicknesses.into_iter().sum::<Option<f64>>()};
    Ok(json!({"rows":layers,"base_si":base,"base_sum_si":base_sum,"base_extent_si":base_extent,"gaps":gaps,
        "surfaces":surfaces,"full_extent_si":total,"nominal_difference_si":measured.zip(nominal).map(|(measured, nominal)| measured-nominal)}))
}

pub(crate) fn em_exclusions(setup: &Value) -> Result<Value>
{
    let mut excluded = Vec::new();
    for (section, collection, supported) in [
        ("surface", "surfaces", &["solder_mask", "coverlay", "adhesive", "bondply", "coating"][..]),
        ("part", "parts", &["dielectric_case", "isolated_pec_box", "grounded_pec_box"][..]),
    ]
    {
        for row in rows(setup, collection)?.iter().filter(|row| section == "surface"
            || row["scenario_id"] == setup["active_scenario_id"])
        {
            let enabled = row["include_in_em"] == true;
            if !enabled || row["kind"].as_str().is_none_or(|kind| !supported.contains(&kind))
            {
                excluded.push(json!({"id":row["id"],"section":section,
                    "reason":if enabled {"unsupported_in_profile"} else {"excluded_by_user"}}));
            }
        }
    }
    Ok(json!(excluded))
}
