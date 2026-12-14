//! @brief 원본 이름과 편집 이력을 제외하고 해석에 들어간 치수·좌표·물성을 비교한다.

use crate::inspection::length_mm;
use serde_json::{Value, json};

/// @brief 길이 변수는 입력 개정에서만 해석하고 층의 실제 순서를 보존한다.
pub(super) fn board(document: &Value, case: &Value) -> Option<(Value, String)>
{
    let outline = &document["board"]["outline"];
    if outline["kind"] != "rectangle"
    {
        return None;
    }
    let length = |value: &Value| length_mm(document, value).ok().flatten();
    let width = length(&outline["width"])?;
    let height = length(&outline["height"])?;
    let mut layers = Vec::new();
    for layer in document["stackup"].as_array()?
    {
        let role = layer["role"].as_str()?;
        let z = length(&layer["z_min"])?;
        let thickness = length(&layer["thickness"])?;
        layers.push(json!({"role":role, "z_mm":z, "thickness_mm":thickness}));
    }
    let mut shapes = Vec::new();
    for region in case["properties"].as_array()?
    {
        shapes.push(shape(region)?);
    }
    if layers.is_empty() || shapes.is_empty()
    {
        return None;
    }
    let label = format!("{width} × {height} mm · {}층", layers.len());
    let value = json!({"size_mm":[width, height], "layers":layers, "shapes":shapes});
    Some((value, label))
}

/// @brief 도체의 유한 전도도와 두께는 물성에서 별도로 판정한다.
fn shape(region: &Value) -> Option<Value>
{
    match region["model"].as_str()?
    {
        "pec" | "dielectric" =>
        {
            let start = point(&region["start_mm"])?;
            let stop = point(&region["stop_mm"])?;
            Some(json!({"start_mm":start, "stop_mm":stop}))
        }
        "pec_polygon" =>
        {
            let vertices = region["vertices_mm"].as_array().filter(|points| !points.is_empty())?;
            let z = region["z_mm"].as_f64()?;
            Some(json!({"polygons_mm":[vertices], "z_mm":z}))
        }
        "pec_polygon_set" | "conducting_sheet" =>
        {
            let polygons = region["polygons_mm"].as_array().filter(|polygons| !polygons.is_empty())?;
            let z = region["z_mm"].as_f64()?;
            Some(json!({"polygons_mm":polygons, "z_mm":z}))
        }
        _ => None,
    }
}

/// @brief 누락된 좌표를 임의의 원점으로 채우지 않는다.
fn point(value: &Value) -> Option<[f64; 3]>
{
    serde_json::from_value(value.clone()).ok()
}

/// @brief 같은 이름과 기준면이라도 주입 위치 또는 방향이 다른 포트를 구분한다.
pub(super) fn ports(case: &Value) -> Option<(Value, String)>
{
    let mut values = Vec::new();
    let mut labels = Vec::new();
    for (index, port) in case["ports"].as_array()?.iter().enumerate()
    {
        let start = point(&port["start_mm"])?;
        let stop = point(&port["stop_mm"])?;
        let axis = port["axis"].as_u64().filter(|axis| *axis < 3)?;
        let plane = port["reference_plane"].as_str().filter(|text| !text.trim().is_empty())?;
        let z = port["resistance_ohm"].as_f64()?;
        values.push(json!({
            "start_mm":start, "stop_mm":stop, "axis":axis,
            "reference_plane":plane, "resistance_ohm":z
        }));
        labels.push(format!("{}번 {z} Ω · {plane}", index + 1));
    }
    if values.is_empty()
    {
        return None;
    }
    Some((Value::Array(values), labels.join(" · ")))
}

/// @brief 전체 재료 목록 대신 계산 영역별로 소비한 유전율과 등가 전도도, 시트 두께를 보존한다.
pub(super) fn materials(case: &Value) -> Option<(Value, String)>
{
    let mut values = Vec::new();
    let mut labels = Vec::new();
    let mut sheets = 0;
    let mut metals = 0;
    for region in case["properties"].as_array()?
    {
        let value = match region["model"].as_str()?
        {
            "pec" | "pec_polygon" | "pec_polygon_set" =>
            {
                metals += 1;
                json!({"model":"pec"})
            }
            "conducting_sheet" =>
            {
                sheets += 1;
                let sigma = region["conductivity_s_m"].as_f64()?;
                let thickness = region["thickness_m"].as_f64()?;
                json!({"model":"conducting_sheet", "conductivity_s_m":sigma, "thickness_m":thickness})
            }
            "dielectric" =>
            {
                let epsilon = region["epsilon_r"].as_f64()?;
                let sigma = region["conductivity_s_m"].as_f64()?;
                labels.push(format!("εr {epsilon} · σ {sigma} S·m⁻¹"));
                json!({"model":"dielectric", "epsilon_r":epsilon, "conductivity_s_m":sigma})
            }
            _ => return None,
        };
        values.push(value);
    }
    if values.is_empty()
    {
        return None;
    }
    if sheets > 0
    {
        labels.push(format!("도전 시트 {sheets}개"));
    }
    if metals > 0
    {
        labels.push(format!("완전도체 {metals}개"));
    }
    Some((Value::Array(values), labels.join(" · ")))
}

/// @brief 계산에 투영된 설치물의 근거가 없는 경우에는 기판 단독으로 추정하지 않는다.
pub(super) fn environment(document: &Value) -> Option<(Value, String)>
{
    if !document["environment"].as_array()?.is_empty()
        || document["extensions"].get("rfad.physical_setup").is_some() || document.get("pcb").is_some()
    {
        return None;
    }
    Some((json!([]), "외부 설치물 없음".to_owned()))
}
