//! @brief 현재 PCB 급전점과 검토 후보를 표시하고 사용자가 지정한 mm 좌표를 수집한다.

use super::CatalogView;
use crate::note::Note;
use crate::scroll_target::Target;
use gpui::{App, Context, Entity, Pixels, Point, Window, prelude::*};
use std::collections::BTreeMap;
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod diagnostics;
mod panel;
#[cfg(test)]
mod tests;

use diagnostics::Conflicts;
pub(super) use panel::port_list;

const FIELDS: [[(&str, &str); 3]; 2] = [
    [("catalog-port-start-x", "시작 X mm"), ("catalog-port-start-y", "시작 Y mm"), ("catalog-port-start-z", "시작 Z mm")],
    [("catalog-port-stop-x", "끝 X mm"), ("catalog-port-stop-y", "끝 Y mm"), ("catalog-port-stop-z", "끝 Z mm")],
];

pub(super) struct ReviewPort
{
    id: Uuid,
    name: String,
    saved: Value,
    target: Target,
    conflicts: Conflicts,
}

impl ReviewPort
{
    /// @brief 도체 참조를 유지하는 내부 ID와 편집을 열었던 버튼의 초점을 보존한다.
    pub(super) fn new(port: &Value, window: &mut Window, cx: &mut Context<CatalogView>) -> Option<Self>
    {
        let id = Uuid::parse_str(port["id"].as_str()?).ok()?;
        let name = port["name"].as_str().unwrap_or("급전").to_owned();
        let target = Target::new(cx.focus_handle().tab_index(29).tab_stop(true), window, cx);
        Some(Self { id, name, saved: port.clone(), target, conflicts: Conflicts::default() })
    }

    /// @brief 새 후보 검토가 성공하면 이전 차단과 접면 기준을 함께 교체한다.
    pub(super) fn refresh(&mut self, issues: &Value, surfaces: &BTreeMap<Uuid, [Option<f64>; 2]>)
    {
        self.conflicts = Conflicts::new(self.id, issues, surfaces.get(&self.id).copied().unwrap_or_default());
    }

    /// @brief 후보의 줄 수가 달라져도 편집을 열었던 단추를 다시 표시한다.
    pub(super) fn restore_focus(&self, window: &mut Window, cx: &mut App)
    {
        self.target.request();
        self.target.focus.focus(window, cx);
    }

    fn update_in<'a>(&self, updates: Option<&'a Value>) -> Option<&'a Value>
    {
        updates?.as_array()?.iter().find(|entry| entry["id"] == json!(self.id))
    }
}

/// @brief 현재 편집기의 거절된 원문과 직전 후보의 접면 진단을 구분한다.
#[derive(Clone, Copy)]
enum Rejected
{
    Coordinate(usize, usize),
    Reason,
}

/// @brief 검토할 때와 오류를 다시 확인할 때 같은 유한 실수 기준을 사용한다.
fn coordinate(raw: &str) -> Option<f64>
{
    raw.trim().parse::<f64>().ok().filter(|number| number.is_finite())
}

impl Rejected
{
    /// @brief 원문이 이미 고쳐졌으면 이전 입력 오류로 초점을 되돌리지 않는다.
    fn unresolved(self, raw: &str) -> bool
    {
        match self
        {
            Self::Coordinate(..) => coordinate(raw).is_none(),
            Self::Reason => raw.trim().is_empty(),
        }
    }
}

pub(super) struct PortEditor
{
    pub(super) index: usize,
    rejected: Option<Rejected>,
    pub(super) previous_scroll: Point<Pixels>,
    pub(super) reference: Option<Value>,
    points: [[Entity<Note>; 3]; 2],
    point_targets: [[Target; 3]; 2],
    reason: Entity<Note>,
    reason_target: Target,
    actions: [Target; 3],
    has_override: bool,
}

impl PortEditor
{
    /// @brief 좌표와 근거 입력을 숨기기 전에 IME 조합 상태를 확인한다.
    pub(super) fn inputs(&self) -> Vec<&Entity<Note>>
    {
        self.points.iter().flatten().chain(std::iter::once(&self.reason)).collect()
    }

    /// @brief 편집 전 후보를 표시하고 미해결 접면의 입력에서 작업을 이어간다.
    pub(super) fn new(index: usize, port: &ReviewPort, updates: Option<&Value>, previous_scroll: Point<Pixels>,
        window: &mut Window, cx: &mut Context<CatalogView>) -> Self
    {
        let update = port.update_in(updates);
        let initial = update.unwrap_or(&port.saved);
        let points = ["start_mm", "stop_mm"].map(|endpoint| &initial[endpoint]);
        let points: [[Entity<Note>; 3]; 2] = std::array::from_fn(|endpoint|
        {
            std::array::from_fn(|axis|
            {
                let (id,name) = FIELDS[endpoint][axis];
                let value = points[endpoint][axis].as_f64().map(|coordinate| coordinate.to_string()).unwrap_or_default();
                let order = 22 + (endpoint * 3 + axis) as isize;
                cx.new(|cx| Note::new(id, name, cx).with_tab_index(order).with_value(value))
            })
        });
        let reason = initial["reason"].as_str().unwrap_or_default().to_owned();
        let reason = cx.new(|cx| Note::new("catalog-port-reason", "급전 좌표 변경 근거", cx).with_tab_index(28).with_value(reason));
        let point_targets = points.each_ref().map(|point| point.each_ref().map(|note|
        {
            Target::new(note.read(cx).focus.clone(), window, cx)
        }));
        let reason_target = Target::new(reason.read(cx).focus.clone(), window, cx);
        let actions = [29, 30, 31].map(|order|
        {
            Target::new(cx.focus_handle().tab_index(order).tab_stop(true), window, cx)
        });
        let editor = Self
        {
            index, rejected: None, previous_scroll, points, point_targets, reason, reason_target, actions,
            has_override: update.is_some(), reference: None,
        };
        editor.focus_input(port, window, cx);
        editor
    }

    /// @brief 편집 중의 오류가 남아 있으면 해당 칸을 우선하고, 없으면 마지막 검토에서 미해결인 접면으로 돌아간다.
    pub(super) fn focus_input(&self, port: &ReviewPort, window: &mut Window, cx: &mut App)
    {
        if let Some(rejected) = self.rejected
        {
            let (field, target) = match rejected
            {
                Rejected::Coordinate(point, axis) => (&self.points[point][axis], &self.point_targets[point][axis]),
                Rejected::Reason => (&self.reason, &self.reason_target),
            };
            if rejected.unresolved(field.read(cx).value())
            {
                target.request();
                target.focus.focus(window, cx);
                return;
            }
        }
        let (point, axis) = port.conflicts.first();
        self.point_targets[point][axis].focus.focus(window, cx);
    }

    /// @brief 기존 포트 ID에 새 좌표만 연결하고 나머지 후보의 변경을 유지한다.
    pub(super) fn update(&mut self, input: &Value, port: &ReviewPort, restore: bool, window: &mut Window, cx: &mut App) -> Result<Value>
    {
        self.rejected = None;
        let mut input = input.clone();
        let spec = input["specification"].as_object_mut().ok_or(Error::Schema("PCB 채택 명세가 필요합니다."))?;
        let mut updates = spec.get("port_updates").and_then(Value::as_array).cloned().unwrap_or_default();
        let position = updates.iter().position(|entry| entry["id"] == json!(port.id));
        if restore
        {
            if let Some(index) = position
            {
                updates.remove(index);
            }
        }
        else
        {
            let mut coordinates = [[0.; 3]; 2];
            for (point, row) in coordinates.iter_mut().enumerate()
            {
                for (axis, value) in row.iter_mut().enumerate()
                {
                    let text = self.points[point][axis].read(cx).value();
                    let Some(number) = coordinate(text) else
                    {
                        self.rejected = Some(Rejected::Coordinate(point, axis));
                        self.point_targets[point][axis].focus.focus(window, cx);
                        return Err(Error::Schema("선택한 급전 좌표에 유한한 숫자를 mm 단위로 입력하십시오."));
                    };
                    *value = number;
                }
            }
            let reason = self.reason.read(cx).value().trim();
            if reason.is_empty()
            {
                self.rejected = Some(Rejected::Reason);
                self.reason_target.focus.focus(window, cx);
                return Err(Error::Schema("급전 좌표를 바꾸는 근거를 입력하십시오."));
            }
            let update = json!({"id":port.id,"start_mm":coordinates[0],"stop_mm":coordinates[1],"reason":reason});
            if let Some(index) = position
            {
                updates[index] = update;
            }
            else
            {
                updates.push(update);
            }
        }
        if updates.is_empty()
        {
            spec.remove("port_updates");
        }
        else
        {
            spec.insert("port_updates".to_owned(),json!(updates));
        }
        Ok(input)
    }
}

/// @brief 다른 형상과 미결정 경고는 기존 코어 문구로 남기고 일치하는 급전만 구체화한다.
pub(super) fn issue_text(ports: &[ReviewPort], issue: &Value) -> Option<String>
{
    let (id, index) = diagnostics::endpoint(issue)?;
    let port = ports.iter().find(|port| port.id == id)?;
    let detail = port.conflicts.detail(index)?;
    Some(format!("{} · {detail} · 새 적층의 도체와 유전체 접면에 맞추세요.", port.name))
}

fn endpoints(value: &Value) -> String
{
    let format_point = |point: &Value| {
        let axes = [0,1,2].map(|axis| point[axis].as_f64().map_or_else(|| "미정".to_owned(),|number| number.to_string()));
        format!("({})",axes.join(", "))
    };
    format!("{} → {} mm",format_point(&value["start_mm"]),format_point(&value["stop_mm"]))
}
