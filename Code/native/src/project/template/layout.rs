//! @brief 명시한 목표와 설치 영역에 두 내장 카드의 배치 후보를 준비한다.

use super::{ARC, Draft, IFA, Issue, MAX_RESULT_BYTES, Project, cards, context, geometry, input, rows};
use crate::project::{design_validation::layout_clearance, result_conditions::display_significant_number};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Map, Value, json};
use std::f64::consts::PI;
use uuid::Uuid;

const DIMENSIONS: [&str; 5] = ["ground_height_mm", "width_mm", "feed_gap_mm", "branch_pitch_mm", "clearance_mm"];

struct Installation
{
    region: [f64; 4],
    ground: f64,
    width: f64,
    gap: f64,
    pitch: f64,
    clearance: f64,
}

impl Project
{
    /// @brief 현재 목표의 원래 수량과 설치 영역으로 사전 검토한 후보만 반환한다.
    pub(crate) fn template_layouts(&self, data: &Value) -> Result<Value>
    {
        let required = ["expected_revision", "target_id", "binding", "instance_id", "region_mm"];
        if data.as_object().is_none_or(|object| object.len() != required.len() + DIMENSIONS.len()
            || required.into_iter().chain(DIMENSIONS).any(|field| !object.contains_key(field)))
        {
            return Err(Error::Schema("템플릿 배치 후보의 입력 필드를 확인하십시오."));
        }
        let expected = identifier(&data["expected_revision"])?;
        let target_id = identifier(&data["target_id"])?;
        let instance = identifier(&data["instance_id"])?;
        if self.head() != expected
        {
            return Err(Error::Conflict("템플릿 요청의 기준 개정이 현재 개정과 다릅니다."));
        }
        let document = self.read_revision(expected)?;
        let installation = Installation::read(data)?;
        let target = rows(&document["targets"]).iter().find(|target| target["id"] == json!(target_id))
            .ok_or(Error::Conflict("현재 개정의 설계 목표를 선택하십시오."))?;
        let note = context::goal_layout_note(&document, target)
            .ok_or(Error::Unit("목표에서 유효한 초기 길이를 계산할 수 없습니다."))?;
        let path = note["candidates"][1]["size_mm"].as_f64()
            .ok_or(Error::Integrity("초기 배치 후보의 길이가 없습니다."))?;
        let sources = installation.sources(data, target)?;
        let candidates: Vec<_> = [(ARC, "radius"), (IFA, "radiator_length")].into_iter().map(|(card_id, field)|
        {
            let card = cards().iter().find(|card| card["template_id"] == card_id).expect("내장 템플릿 카드가 필요합니다.");
            let mut row = json!({"template_id": card_id, "name": card["name"]});
            let coordinates = installation.coordinates(card_id, path);
            match installation.candidate(&document, instance, &data["binding"], card, target, sources.clone(), field, &coordinates)
            {
                Ok((requested, size_mm)) =>
                {
                    row["available"] = json!(true);
                    row["requested_inputs"] = requested;
                    row["size_mm"] = json!(size_mm);
                    row["display_values"] = Value::Object(coordinates.into_iter().map(|(name, value)|
                        (name.to_owned(), json!(display_significant_number(value, 15)))).collect());
                }
                Err(issue) =>
                {
                    row["available"] = json!(false);
                    row["code"] = json!(issue.code);
                    row["reason"] = json!(issue.message);
                }
            }
            row
        }).collect();
        let conditions: Map<_, _> = ["region_mm"].into_iter().chain(DIMENSIONS)
            .map(|name| (name.to_owned(), data[name].clone())).collect();
        let result = json!({"project_id": self.id(), "revision_id": expected, "target_id": target_id,
            "target_revision_id": target["revision_id"], "conditions": conditions, "candidates": candidates,
            "scope": "planar_geometry_clearance", "rf_evaluated": false});
        if canonical_bytes(&result)?.len() > MAX_RESULT_BYTES
        {
            return Err(Error::Resource("템플릿 후보 응답이 256 KiB를 초과했습니다."));
        }
        Ok(result)
    }
}

impl Installation
{
    /// @brief 설치 사각형과 실제 기판 치수를 임의 기본값 없이 읽는다.
    fn read(data: &Value) -> Result<Self>
    {
        let region = data["region_mm"].as_array().filter(|points| points.len() == 4)
            .ok_or(Error::Schema("설치 영역의 최소 X/Y와 최대 X/Y가 필요합니다."))?;
        let numeric = |value: &Value|
        {
            value.as_f64().filter(|value| value.is_finite() && value.abs() <= 1e6)
                .ok_or(Error::Unit("설치 치수는 유한한 밀리미터 값으로 입력하십시오."))
        };
        let region = [numeric(&region[0])?, numeric(&region[1])?, numeric(&region[2])?, numeric(&region[3])?];
        let [ground, width, gap, pitch, clearance] = DIMENSIONS.map(|name| numeric(&data[name]));
        let (ground, width, gap, pitch, clearance) = (ground?, width?, gap?, pitch?, clearance?);
        if region[2] <= region[0] || region[3] <= region[1] || ground.min(width).min(gap).min(pitch) <= 0.0 || clearance < 0.0
        {
            return Err(Error::Geometry("양의 설치 크기, 접지 높이, 선폭, 급전 간극과 가지 간격이 필요합니다."));
        }
        Ok(Self {region, ground, width, gap, pitch, clearance})
    }

    /// @brief 중심선 전체 길이를 반원 또는 단락 가지와 수평 가지에 분배한다.
    fn coordinates(&self, card: &str, path: f64) -> Vec<(&'static str, f64)>
    {
        let [left, bottom, right, _] = self.region;
        let base = bottom + self.ground;
        let half = self.width / 2.0;
        if card == ARC
        {
            let radius = path / PI;
            let center_x = (left + right) / 2.0;
            return vec![("center_x", center_x), ("center_y", base + self.gap + self.width), ("radius", radius),
                ("start_angle", 0.0), ("sweep_angle", 180.0), ("width", self.width),
                ("feed_start_x", center_x + radius), ("feed_start_y", base + self.gap), ("feed_width", self.width)];
        }
        let short = left + self.width;
        let rise = (self.gap + 2.0 * self.width).max(path - (right - half - short));
        vec![("ground_left", left), ("ground_bottom", bottom), ("ground_width", right - left), ("ground_height", self.ground),
            ("radiator_start_x", short), ("radiator_y", base + rise), ("radiator_length", path - rise),
            ("trace_width", self.width), ("short_x", short), ("short_start_y", base), ("feed_x", short + self.pitch),
            ("feed_start_y", base + self.gap + half), ("pad_width", self.width), ("pad_height", self.width)]
    }

    /// @brief 사용자가 제출한 영역과 설치 치수를 후보 수량의 원래 근거로 기록한다.
    fn sources(&self, data: &Value, target: &Value) -> Result<Value>
    {
        let raw = rows(&data["region_mm"]).iter().map(|coordinate|
        {
            String::from_utf8(canonical_bytes(coordinate)?)
                .map_err(|_| Error::Integrity("설치 영역의 원래 수량을 인코딩할 수 없습니다."))
        }).collect::<Result<Vec<_>>>()?;
        let [ground, width, gap, pitch, clearance] = [self.ground, self.width, self.gap, self.pitch, self.clearance]
            .map(|value| display_significant_number(value, 6));
        let project = target["id"].as_str().unwrap_or_default();
        let revision = target["revision_id"].as_str().unwrap_or_default();
        Ok(json!([format!("설치 제안 / 목표 {project} / 개정 {revision}"),
            format!("설치 영역 mm [{}], 접지 높이 {ground}, 선폭 {width}, 간극 {gap}, 가지 간격 {pitch}, 여유 {clearance}", raw.join(", "))]))
    }

    /// @brief 실제 기하 생성기를 사용하고 계산에 넘기기 전 원래 설치물과 간격을 검수한다.
    fn candidate(&self, document: &Value, instance: Uuid, binding: &Value, card: &Value, target: &Value, sources: Value,
        size_field: &str, coordinates: &[(&str, f64)]) -> Draft<(Value, f64)>
    {
        geometry::validate_binding(document, binding, card)?;
        let mut request = Map::new();
        for &(key, value) in coordinates
        {
            let field = rows(&card["input_fields"]).iter().find(|row| row["key"] == key)
                .ok_or_else(|| Issue::plain("E_HASH", "내장 카드에 배치 치수의 정의가 없습니다."))?;
            let unit = field["display_unit"].as_str().unwrap_or_default();
            let dimension = field["dimension"].as_str().unwrap_or_default();
            let scale = crate::project::network_import::quantity::unit_scale(unit, dimension)
                .ok_or_else(|| Issue::plain("E_UNIT", "카드의 배치 치수 단위를 읽을 수 없습니다."))?;
            request.insert(key.to_owned(), input::quantity(value * scale, dimension, unit, "estimated", sources.clone()));
        }
        request.insert(size_field.to_owned(), json!({"source": "target_quarter_wave"}));
        let request = Value::Object(request);
        let (normalized, _) = input::normalize(card, &request, "explicit_geometry", &Value::Null, std::slice::from_ref(target))?;
        let additions = geometry::generate(document, instance, binding, card, &normalized)?;
        let mut probe = document.clone();
        let parameters = probe["parameters"].as_object_mut()
            .ok_or_else(|| Issue::plain("E_SCHEMA", "배치 후보의 원래 매개변수 사전이 필요합니다."))?;
        parameters.extend(additions["parameters"].as_object().expect("생성 매개변수 사전이 필요합니다.").clone());
        if let Some(rejection) = layout_clearance(document, &probe, &additions["geometry"], binding, self.region, self.clearance)?
        {
            return Err(Issue::plain(rejection.code, rejection.message));
        }
        let size_mm = input::literal(&normalized[size_field], "length", size_field)? * 1000.0;
        Ok((request, size_mm))
    }
}

/// @brief 공개 배치 입력의 UUID 표기가 정규 문자열인지 확인한다.
fn identifier(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|name| Uuid::parse_str(name).ok().filter(|id| id.to_string() == name))
        .ok_or(Error::Schema("정규 UUID 문자열이 필요합니다."))
}
