//! @brief 바뀐 매개변수가 저장된 기판, 재료, 도체와 급전의 실제 값에 미치는 영향을 검사한다.

use crate::{Error, Result};
use geo::{Coord, LineString, Polygon, Validation};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

const COLLECTIONS: &[&str] = &["materials", "stackup", "nets", "geometry", "ports", "targets", "connections", "manufacturing_profiles"];

pub(in crate::project) fn occupied(document: &Value, id: &str) -> bool
{
    document["project_id"] == id || document["revision_id"] == id || document["board"]["id"] == id
        || rows(&document["parent_revision_ids"]).iter().any(|parent| parent == id)
        || document["frames"].as_object().into_iter().flat_map(|frames| frames.values()).any(|frame| frame["id"] == id)
        || COLLECTIONS.iter().any(|key| rows(&document[*key]).iter().any(|item| item["id"] == id))
        || rows(&document["board"]["cutouts"]).iter().any(|item| item["id"] == id)
        || document["pcb"].as_object().into_iter().flat_map(|tables| tables.values()).flat_map(rows).any(|item| item["id"] == id)
}

pub(super) fn validate(before: &Value, after: &Value, changes: &[Uuid]) -> Result<()>
{
    let mut changed = BTreeSet::new();
    for id in changes
    {
        let id = id.to_string();
        let from = &before["parameters"][&id]["quantity"];
        let to = &after["parameters"][&id]["quantity"];
        if from["value_si"] != to["value_si"] || from["dimension"] != to["dimension"]
        {
            changed.insert(id);
        }
    }
    if changed.is_empty()
    {
        return Ok(());
    }

    let view = ReferenceCheck { before, after, changed };
    view.visit(&after["board"], "board")?;
    view.visit(&after["pcb"], "pcb")?;
    for collection in COLLECTIONS
    {
        for row in rows(&after[*collection])
        {
            let path = format!("{collection}.{}", row["id"].as_str().unwrap_or_default());
            view.visit(row, &path)?;
        }
    }
    let setup = &after["extensions"][crate::physical_setup::KEY];
    if view.relates(setup)
    {
        view.visit(setup, "extensions.rfad.physical_setup")?;
        crate::physical_setup::validate(after, setup)?;
    }
    view.board()?;
    view.materials_and_stackup()?;
    view.geometry_and_ports()?;
    if view.affects_copper_fill()
    {
        return Err(Error::Unsupported("활성 구리면의 재채움을 검증한 뒤 이 매개변수 변경을 적용할 수 있습니다.").at_field("parameters"));
    }
    Ok(())
}

struct ReferenceCheck<'a>
{
    before: &'a Value,
    after: &'a Value,
    changed: BTreeSet<String>,
}

impl ReferenceCheck<'_>
{
    /// @brief 기존 참조를 지우거나 허용된 차원을 바꿔 원본 의미를 훼손하는 변경을 거절한다.
    fn visit(&self, value: &Value, field: &str) -> Result<()>
    {
        if let Some(id) = value["parameter_id"].as_str().filter(|id| self.changed.contains(*id))
        {
            let current = &self.after["parameters"][id];
            if current.is_null()
            {
                return Err(Error::at_path("E_SCHEMA", "참조한 매개변수가 없습니다.", field));
            }
            let previous = &self.before["parameters"][id]["quantity"];
            if !previous.is_null() && previous["dimension"] != current["quantity"]["dimension"]
            {
                return Err(Error::at_path("E_UNIT", "필드의 물리 차원과 수량이 일치하지 않습니다.", field));
            }
        }
        if let Some(fields) = value.as_object()
        {
            for (key, child) in fields
            {
                self.visit(child, &format!("{field}.{key}"))?;
            }
        }
        else if let Some(items) = value.as_array()
        {
            for (index, child) in items.iter().enumerate()
            {
                self.visit(child, &format!("{field}[{index}]"))?;
            }
        }
        Ok(())
    }

    fn relates(&self, value: &Value) -> bool
    {
        value["parameter_id"].as_str().is_some_and(|id| self.changed.contains(id))
            || value.as_object().is_some_and(|fields| fields.values().any(|child| self.relates(child)))
            || value.as_array().is_some_and(|items| items.iter().any(|child| self.relates(child)))
    }

    fn scalar(&self, value: &Value) -> Option<f64>
    {
        let quantity = value["parameter_id"].as_str().map_or(value, |id| &self.after["parameters"][id]["quantity"]);
        quantity["value_si"].as_f64()
    }

    fn point(&self, value: &Value) -> Vec<Option<f64>>
    {
        rows(value).iter().map(|coordinate| self.scalar(coordinate)).collect()
    }

    fn positive(&self, value: &Value, field: &str, strict: bool) -> Result<Option<f64>>
    {
        let value = self.scalar(value);
        if value.is_some_and(|number| number < 0.0 || strict && number == 0.0)
        {
            return Err(Error::at_path("E_SCHEMA", "수량이 허용된 양수 또는 비음수 범위를 벗어났습니다.", field));
        }
        Ok(value)
    }

    fn range(&self, value: &Value, field: &str) -> Result<()>
    {
        let min = self.positive(&value["min"], &format!("{field}.min"), true)?;
        let max = self.positive(&value["max"], &format!("{field}.max"), true)?;
        if min.zip(max).is_some_and(|(min, max)| min >= max)
        {
            return Err(Error::at_path("E_SCHEMA", "주파수 유효 범위의 상한은 하한보다 커야 합니다.", field));
        }
        Ok(())
    }

    fn board(&self) -> Result<()>
    {
        let outline = &self.after["board"]["outline"];
        if self.relates(outline)
        {
            for key in ["width", "height", "radius"]
            {
                self.positive(&outline[key], &format!("board.outline.{key}"), true)?;
            }
            self.polygon(outline, "board.outline")?;
        }
        for cut in rows(&self.after["board"]["cutouts"]).iter().chain(rows(&self.after["pcb"]["holes"]))
            .chain(rows(&self.after["pcb"]["keepouts"]))
        {
            let shape = &cut["shape"];
            if self.relates(shape)
            {
                self.positive(&shape["diameter"], "pcb.shape.diameter", true)?;
                self.polygon(shape, "pcb.shape")?;
            }
        }
        Ok(())
    }

    fn materials_and_stackup(&self) -> Result<()>
    {
        for material in rows(&self.after["materials"]).iter().filter(|row| self.relates(row))
        {
            let base = format!("materials.{}", material["id"].as_str().unwrap_or_default());
            self.positive(&material["epsilon_r"], &format!("{base}.epsilon_r"), true)?;
            self.positive(&material["tan_delta"], &format!("{base}.tan_delta"), false)?;
            self.positive(&material["conductivity"], &format!("{base}.conductivity"), false)?;
            self.range(&material["validity_hz"], &format!("{base}.validity_hz"))?;
        }
        let stack = rows(&self.after["stackup"]);
        if !stack.iter().any(|row| self.relates(row))
        {
            return Ok(());
        }
        let mut previous: Option<f64> = None;
        for row in stack
        {
            let base = format!("stackup.{}", row["id"].as_str().unwrap_or_default());
            let thickness = self.positive(&row["thickness"], &format!("{base}.thickness"), true)?;
            if let Some((lower, thickness)) = self.scalar(&row["z_min"]).zip(thickness)
            {
                let upper = lower + thickness;
                if !upper.is_finite() || upper <= lower
                {
                    return Err(Error::at_path("E_SCHEMA", "층의 상부 위치를 float64로 표현할 수 없습니다.", &base));
                }
                if previous.is_some_and(|prior| lower < prior - 8.0 * ulp(prior).max(ulp(lower)))
                {
                    return Err(Error::at_path("E_GEOMETRY", "적층 순서가 z 위치와 다르거나 층 부피가 겹칩니다.", &base));
                }
                previous = Some(upper);
            }
        }
        Ok(())
    }

    fn geometry_and_ports(&self) -> Result<()>
    {
        for row in rows(&self.after["geometry"]).iter().filter(|row| self.relates(row))
        {
            let field = format!("geometry.{}", row["id"].as_str().unwrap_or_default());
            self.geometry(row, &field)?;
        }
        for row in rows(&self.after["ports"]).iter().filter(|row| self.relates(row))
        {
            let field = format!("ports.{}", row["id"].as_str().unwrap_or_default());
            self.positive(&row["resistance"], &format!("{field}.resistance"), true)?;
            self.range(&row["validity_hz"], &format!("{field}.validity_hz"))?;
            if row.get("excitation_box").is_some()
            {
                let first = self.point(&row["excitation_box"]["start"]);
                let second = self.point(&row["excitation_box"]["stop"]);
                if first == second && first.iter().all(Option::is_some)
                {
                    return Err(Error::at_path("E_PORT", "급전 영역의 두 끝점은 같을 수 없습니다.", &format!("{field}.excitation_box")));
                }
            }
        }
        Ok(())
    }

    fn geometry(&self, row: &Value, field: &str) -> Result<()>
    {
        match row["kind"].as_str()
        {
            Some("line_path") =>
            {
                self.positive(&row["width"], &format!("{field}.width"), true)?;
                let start = self.point(&row["start"]);
                let end = self.point(&row["end"]);
                if start == end && start.iter().all(Option::is_some)
                {
                    return Err(Error::at_path("E_GEOMETRY", "선 패턴의 길이는 0보다 커야 합니다.", field));
                }
            }
            Some("arc_path") =>
            {
                let width = self.positive(&row["width"], &format!("{field}.width"), true)?;
                let radius = self.positive(&row["radius"], &format!("{field}.radius"), true)?;
                if self.scalar(&row["sweep_angle"]).is_some_and(|value| value == 0.0 || value.abs() > std::f64::consts::TAU)
                {
                    return Err(Error::at_path("E_GEOMETRY", "원호 sweep은 0이 아니고 한 바퀴 이하여야 합니다.", &format!("{field}.sweep_angle")));
                }
                if width.zip(radius).is_some_and(|(width, radius)| width >= 2.0 * radius)
                {
                    return Err(Error::at_path("E_GEOMETRY", "원호 선폭이 내부 반지름을 없애거나 뒤집습니다.", &format!("{field}.width")));
                }
            }
            Some("planar_region") => self.polygon(row, field)?,
            Some("pad") =>
            {
                let size = self.point(&row["size"]);
                let key = format!("{field}.size");
                if size.iter().flatten().any(|value| *value <= 0.0)
                {
                    return Err(Error::at_path("E_GEOMETRY", "패드 치수는 양수여야 합니다.", &key));
                }
                if row["pad_shape"] == "circle" && let [Some(first), Some(second)] = size.as_slice()
                    && (first-second).abs() > first.abs().max(second.abs())*1e-12
                {
                    return Err(Error::at_path("E_GEOMETRY", "원형 패드의 두 치수는 같은 지름이어야 합니다.", &key));
                }
            }
            Some("via") =>
            {
                for key in ["finished_hole_diameter", "plating_thickness", "tool_hole_diameter"]
                {
                    self.positive(&row[key], &format!("{field}.{key}"), true)?;
                }
            }
            _ => (),
        }
        Ok(())
    }

    fn polygon(&self, row: &Value, field: &str) -> Result<()>
    {
        if row.get("outer").is_none()
        {
            return Ok(());
        }
        let ring = |points: &Value| rows(points).iter().map(|point| {
            match self.point(point).as_slice()
            {
                [Some(x), Some(y)] => Some(Coord { x: *x, y: *y }),
                _ => None,
            }
        }).collect::<Option<Vec<_>>>().map(LineString::new);
        let outer = ring(&row["outer"]);
        let holes = rows(&row["holes"]).iter().map(ring).collect::<Option<Vec<_>>>();
        if let Some((outer, holes)) = outer.zip(holes) && !Polygon::new(outer, holes).is_valid()
        {
            return Err(Error::at_path("E_GEOMETRY", "다각형의 외곽과 구멍의 위치를 확인하십시오.", field));
        }
        Ok(())
    }

    fn affects_copper_fill(&self) -> bool
    {

        let changed_shape = ["board", "stackup", "pcb", "geometry", "ports"].iter().any(|key| self.relates(&self.after[*key]));
        changed_shape && has_active_pour(self.after)
    }
}

/// @brief 저장된 정밀 편집의 후속 기록으로 아직 살아 있는 구리면을 구분한다.
pub(in crate::project) fn has_active_pour(document: &Value) -> bool
{
    let records = rows(&document["extensions"]["rfad.precision-origin"]["records"]);
    records.iter().any(|record| {
        record["operation"] == "copper_pour" && !records.iter().filter(|later| {
            matches!(later["operation"].as_str(), Some("copper_pour" | "restore_copper_outline"))
        }).any(|later| later["engine"]["pour_parent"] == record["id"])
    })
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn ulp(value: f64) -> f64
{
    let value = value.abs();
    if value == f64::MAX { value - value.next_down() } else { value.next_up() - value }
}
