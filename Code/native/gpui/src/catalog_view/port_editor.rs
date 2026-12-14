//! @brief 현재 PCB 급전점과 검토 후보를 표시하고 사용자가 지정한 mm 좌표를 수집한다.

use super::CatalogView;
use crate::note::Note;
use crate::workspace::{control, label, section_title};
use gpui::{App, Context, Entity, FocusHandle, Pixels, Point, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const FIELDS: [[(&str, &str); 3]; 2] = [
    [("catalog-port-start-x", "시작 X mm"), ("catalog-port-start-y", "시작 Y mm"), ("catalog-port-start-z", "시작 Z mm")],
    [("catalog-port-stop-x", "끝 X mm"), ("catalog-port-stop-y", "끝 Y mm"), ("catalog-port-stop-z", "끝 Z mm")],
];

pub(super) struct ReviewPort
{
    id: Uuid,
    name: String,
    saved: Value,
    pub(super) focus: FocusHandle,
}

impl ReviewPort
{
    /// @brief 도체 참조를 유지하는 내부 ID와 편집을 열었던 버튼의 초점을 보존한다.
    pub(super) fn new(port: &Value, cx: &App) -> Option<Self>
    {
        let id = Uuid::parse_str(port["id"].as_str()?).ok()?;
        let name = port["name"].as_str().unwrap_or("급전").to_owned();
        Some(Self {id,name,saved:port.clone(),focus:cx.focus_handle().tab_stop(true)})
    }

    fn update_in<'a>(&self, updates: Option<&'a Value>) -> Option<&'a Value>
    {
        updates?.as_array()?.iter().find(|entry| entry["id"] == json!(self.id))
    }
}

pub(super) struct PortEditor
{
    pub(super) index: usize,
    pub(super) previous_scroll: Point<Pixels>,
    pub(super) reference: Option<Value>,
    points: [[Entity<Note>; 3]; 2],
    reason: Entity<Note>,
    has_override: bool,
}

impl PortEditor
{
    /// @brief 좌표와 근거 입력을 숨기기 전에 IME 조합 상태를 확인한다.
    pub(super) fn inputs(&self) -> Vec<&Entity<Note>>
    {
        self.points.iter().flatten().chain(std::iter::once(&self.reason)).collect()
    }
    pub(super) fn new(index: usize, port: &ReviewPort, updates: Option<&Value>, previous_scroll: Point<Pixels>,
        window: &mut Window, cx: &mut Context<CatalogView>) -> Self
    {
        let update = port.update_in(updates);
        let initial = update.unwrap_or(&port.saved);
        let points = ["start_mm", "stop_mm"].map(|endpoint| &initial[endpoint]);
        let points = std::array::from_fn(|endpoint| {
            std::array::from_fn(|axis| {
                let (id,name) = FIELDS[endpoint][axis];
                let value = points[endpoint][axis].as_f64().map(|coordinate| coordinate.to_string()).unwrap_or_default();
                cx.new(|cx| Note::new(id,name,cx).with_value(value))
            })
        });
        let reason = initial["reason"].as_str().unwrap_or_default().to_owned();
        let reason = cx.new(|cx| Note::new("catalog-port-reason","급전 좌표 변경 근거",cx).with_value(reason));
        points[0][0].read(cx).focus.clone().focus(window,cx);
        Self { index, previous_scroll, points, reason, has_override: update.is_some(), reference: None }
    }

    /// @brief 기존 포트 ID에 새 좌표만 연결하고 나머지 후보의 변경을 유지한다.
    pub(super) fn update(&self, input: &Value, port: &ReviewPort, restore: bool, cx: &App) -> Result<Value>
    {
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
            let reason = self.reason.read(cx).value().trim();
            if reason.is_empty()
            {
                return Err(Error::Schema("급전 좌표를 바꾸는 근거를 입력하십시오."));
            }
            let coordinates = |notes: &[Entity<Note>; 3]| -> Result<Vec<f64>> {
                notes.iter().map(|note| note.read(cx).value().trim().parse::<f64>().ok().filter(|number| number.is_finite())
                    .ok_or(Error::Schema("급전의 양 끝점에 유한한 mm 좌표를 각각 세 개 입력하십시오."))).collect()
            };
            let update = json!({"id":port.id,"start_mm":coordinates(&self.points[0])?,"stop_mm":coordinates(&self.points[1])?,"reason":reason});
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

    pub(super) fn panel(&self, port: &ReviewPort, cx: &mut Context<CatalogView>) -> gpui::Stateful<gpui::Div>
    {
        div().id("catalog-port-input").accessibility_id("catalog-port-input").role(Role::Group).aria_label("급전 좌표 설정")
            .flex().flex_col().gap_2().child(label("catalog-port-input-name",port.name.clone()))
            .when(port.saved["parameter_bound"] == true, |panel| panel.child(label("catalog-port-parameters",
                "좌표 변경을 채택하면 기존 좌표의 매개변수 참조가 입력한 값으로 바뀝니다.".to_owned())))
            .children(self.points.iter().map(|point| div().grid().grid_cols(3).gap_2().children(point.iter().cloned())))
            .child(self.reason.clone())
            .child(div().flex().flex_wrap().gap_2()
                .child(control("catalog-review-port","급전 변경 검토",24)
                    .on_click(cx.listener(|view, _, window, cx| view.review_port(false,window,cx))))
                .when(self.has_override, |row| row.child(control("catalog-reset-port","기존 급전 좌표로 검토",25)
                    .on_click(cx.listener(|view, _, window, cx| view.request(super::Destination::ResetPort, window, cx)))))
                .child(control("catalog-close-port","이전 후보로 돌아가기",26)
                    .on_click(cx.listener(|view, _, window, cx| view.request(super::Destination::Return, window, cx)))))
    }
}

/// @brief 프로젝트 급전의 기존 좌표와 사용자가 검토한 후보 좌표를 함께 읽을 수 있게 한다.
pub(super) fn port_list(ports: &[ReviewPort], updates: Option<&Value>, show_controls: bool, cx: &mut Context<CatalogView>) -> gpui::Div
{
    let mut list = div().flex().flex_col().gap_1().child(section_title("기존 급전"));
    for (index,port) in ports.iter().enumerate()
    {
        let before = endpoints(&port.saved);
        let text = port.update_in(updates).map_or_else(|| format!("{} · {before}",port.name),
            |update| format!("{} · 기존 {before} · 후보 {}",port.name,endpoints(update)));
        let mut row = div().flex().flex_wrap().items_center().gap_2().child(div().id(("catalog-project-port",index))
            .accessibility_id(format!("catalog-project-port-{index}")).role(Role::Label).aria_value(text.clone()).child(text));
        if show_controls
        {
            row = row.child(div().id(("catalog-edit-port",index)).accessibility_id(format!("catalog-edit-port-{index}"))
                .role(Role::Button).aria_label(format!("{} 좌표 설정",port.name)).track_focus(&port.focus)
                .border_1().border_color(rgb(0x8298aa)).px_2().py_0p5().rounded(px(4.)).cursor_pointer()
                .focus(|style| style.border_color(rgb(0x125ba3))).child("급전 좌표 설정")
                .on_click(cx.listener(move |view, _, window, cx| view.edit_port(index,window,cx))));
        }
        list = list.child(row);
    }
    list
}

fn endpoints(value: &Value) -> String
{
    let format_point = |point: &Value| {
        let axes = [0,1,2].map(|axis| point[axis].as_f64().map_or_else(|| "미정".to_owned(),|number| number.to_string()));
        format!("({})",axes.join(", "))
    };
    format!("{} → {} mm",format_point(&value["start_mm"]),format_point(&value["stop_mm"]))
}
