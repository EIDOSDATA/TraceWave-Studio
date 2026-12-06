//! @brief 저장 급전의 시작점과 끝점을 표시하고 같은 포트 개정에서 편집한다.

use super::{Workspace, control, field, label, rows, section_title, text, uuid};
use super::edit::Quantity;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value};
use tracewave_core::{Error, Result};
use uuid::Uuid;

pub(super) const COORDINATES: [(&str, &str, &str); 6] = [
    ("excitation_box.start.0", "excitation_box.start[0]", "시작 X"),
    ("excitation_box.start.1", "excitation_box.start[1]", "시작 Y"),
    ("excitation_box.start.2", "excitation_box.start[2]", "시작 Z"),
    ("excitation_box.stop.0", "excitation_box.stop[0]", "끝 X"),
    ("excitation_box.stop.1", "excitation_box.stop[1]", "끝 Y"),
    ("excitation_box.stop.2", "excitation_box.stop[2]", "끝 Z"),
];

/// @brief 검사 경로가 가리키는 직접 수량의 입력을 찾는다.
pub(super) fn diagnostic_coordinate(port: &Value, path: &str) -> Option<usize>
{
    COORDINATES.iter().position(|(key, diagnostic, _)| {
        *diagnostic == path && field(port, &format!("{key}.mode")) != "parameter"
    })
}

pub(super) fn summary(port: &Value) -> Div
{
    div().flex().flex_col().gap_1().child(section_title("급전 영역"))
        .children(COORDINATES.iter().map(|(key, _, title)| {
            let raw = field(port, &format!("{key}.value"));
            let value = if text(raw) == "미정"
            {
                "미정".to_owned()
            }
            else
            {
                format!("{} {}", text(raw), text(field(port, &format!("{key}.unit"))))
            };
            let source = if field(port, &format!("{key}.mode")) == "parameter" { " · 매개변수 참조" } else { "" };
            label(format!("port-region-{key}"), format!("{title} · {value}{source}"))
        }))
}

pub(super) struct RegionDraft
{
    id: Uuid,
    revision: Uuid,
    command: Uuid,
    name: String,
    coordinates: [Quantity; COORDINATES.len()],
    focus: FocusHandle,
}

impl RegionDraft
{
    fn new(port: &Value, revision: Uuid, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let id = uuid(&port["id"]).ok_or(Error::Integrity("편집할 포트의 ID가 없습니다."))?;
        let coordinates = std::array::from_fn(|index| {
            let (key, _, title) = COORDINATES[index];
            Quantity::new(port, key, title, 92 + index as isize, cx)
        });
        Ok(Self { id, revision, command: Uuid::new_v4(), name: text(&port["name"]).to_owned(), coordinates,
            focus: cx.focus_handle().tab_index(91).tab_stop(true) })
    }

    fn focus(&self, coordinate: Option<usize>, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some(input) = coordinate.and_then(|index| self.coordinates.get(index)).and_then(Quantity::input)
            .or_else(|| self.coordinates.iter().find_map(Quantity::input))
        {
            input.focus(window, cx);
        }
        else
        {
            self.focus.focus(window, cx);
        }
    }

    fn values(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut values = Map::new();
        for ((key, _, _), quantity) in COORDINATES.iter().zip(&self.coordinates)
        {
            quantity.write_value(key, &mut values, cx)?;
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("변경할 급전 좌표를 입력하십시오."));
        }
        Ok(Value::Object(values))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let committed = self.coordinates.iter().all(|quantity| quantity.committed(cx));
        div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(div().id("port-region-draft").accessibility_id("port-region-draft").role(Role::Group)
                .aria_label("급전 영역 편집").track_focus(&self.focus)
                .child(section_title("급전 영역 편집")))
            .child(label("port-region-draft-identity", format!("{} · {}", self.name, self.id)))
            .children(["시작 좌표", "끝 좌표"].into_iter().enumerate().map(|(endpoint, title)| {
                let offset = endpoint * 3;
                div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(section_title(title))
                    .children(COORDINATES[offset..offset + 3].iter().zip(&self.coordinates[offset..offset + 3])
                        .map(|((key, _, _), quantity)| quantity.render(key)))
            }))
            .child(label("port-region-draft-hint", "좌표를 비워 두면 미정으로 적용합니다.".to_owned()))
            .when_some(error, |panel, error| panel.child(div().id("port-region-draft-error")
                .accessibility_id("port-region-draft-error").role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("port-region-draft-apply", "급전 영역 적용", 98)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_port_region_draft(window, cx))))
                .child(control("port-region-draft-cancel", "취소", 99)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_port_region_draft(window, cx)))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if committed && event.keystroke.key == "escape"
                {
                    view.cancel_port_region_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    /// @brief 동일한 저장 개정에서 선택한 포트의 좌표 편집을 열고 진단 좌표에 초점을 둔다.
    pub(super) fn begin_port_region_draft(&mut self, coordinate: Option<usize>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                if revision != self.project.head() || revision != self.project.saved_revision()
                {
                    return Err(Error::Conflict("현재 개정을 저장한 뒤 급전 영역을 편집하십시오."));
                }
                let port = rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == view.selected)
                    .ok_or(Error::Conflict("편집할 포트를 선택하십시오."))?;
                RegionDraft::new(port, revision, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    draft.focus(coordinate, window, cx);
                    view.region_draft = Some(draft);
                    view.from_preflight = false;
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn apply_port_region_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.region_draft.as_ref())
        {
            self.apply_port_changes(draft.revision, draft.id, draft.command, draft.values(cx), window, cx);
        }
    }

    fn cancel_port_region_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            view.region_draft = None;
            view.error = None;
            if view.from_preflight
            {
                view.from_preflight = false;
                view.preflight.input_focus.focus(window, cx);
                self.scroll.scroll_to_bottom();
            }
            else
            {
                view.region_focus.focus(window, cx);
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}
