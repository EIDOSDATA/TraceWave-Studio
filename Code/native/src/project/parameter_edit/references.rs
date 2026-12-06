//! @brief 바뀐 매개변수가 저장된 기판, 재료, 도체와 급전의 실제 값에 미치는 영향을 검사한다.

use crate::{Error, Result};
use geo::{Coord, LineString, Polygon, Validation};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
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

/// @brief 선택한 매개변수 또는 그 파생 수식의 값을 사용하는 저장 도체를 원본 순서로 읽는다.
pub(in crate::project) fn related_conductors(document: &Value, parameter: &str) -> Vec<Value>
{
    let mut dependents = BTreeMap::<&str, Vec<&str>>::new();
    for (id, record) in document["parameters"].as_object().into_iter().flatten()
    {
        for dependency in rows(&record["expression"]["dependencies"]).iter().filter_map(Value::as_str)
        {
            dependents.entry(dependency).or_default().push(id);
        }
    }

    let mut related = BTreeSet::from([parameter]);
    let mut pending = vec![parameter];
    while let Some(id) = pending.pop()
    {
        for dependent in dependents.get(id).into_iter().flatten().copied()
        {
            if related.insert(dependent)
            {
                pending.push(dependent);
            }
        }
    }

    rows(&document["geometry"]).iter().filter(|row| contains_parameter(row, &|id| related.contains(id)))
        .map(|row| json!({"id":row["id"],"name":row["name"],"kind":row["kind"]})).collect()
}

fn contains_parameter(value: &Value, includes: &impl Fn(&str) -> bool) -> bool
{
    value["parameter_id"].as_str().is_some_and(includes)
        || value.as_object().is_some_and(|fields| fields.values().any(|child| contains_parameter(child, includes)))
        || value.as_array().is_some_and(|items| items.iter().any(|child| contains_parameter(child, includes)))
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
        contains_parameter(value, &|id| self.changed.contains(id))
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
        if rows(&self.after["stackup"]).iter().any(|row| self.relates(row))
        {
            super::super::design_edit::validate_intervals(self.after)?;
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

}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn related_conductors_follow_saved_expression_dependencies()
    {
        let document = json!({
            "parameters": {
                "base": {},
                "derived": {"expression": {"dependencies": ["base"]}},
                "nested": {"expression": {"dependencies": ["derived"]}},
                "independent": {}
            },
            "geometry": [
                {"id": "first", "kind": "pad", "center": [{"parameter_id": "base"}, {"value_si": 0.001}]},
                {"id": "second", "kind": "line_path", "width": {"parameter_id": "nested"}},
                {"id": "third", "kind": "pad", "size": [{"parameter_id": "independent"}, {"value_si": 0.002}]},
                {"id": "fourth", "kind": "line_path", "name": "base", "width": {"value_si": 0.001}}
            ]
        });
        let ids = |parameter| related_conductors(&document, parameter).into_iter()
            .map(|row| row["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids("base"), vec![json!("first"), json!("second")]);
        assert_eq!(ids("derived"), vec![json!("second")]);
        assert_eq!(ids("independent"), vec![json!("third")]);
    }
}
