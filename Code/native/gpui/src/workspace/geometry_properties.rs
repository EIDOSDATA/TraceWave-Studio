//! @brief 선택한 도체의 원본 속성을 확인하고 저장 개정의 편집을 검토한다.

use gpui::{Context, Div, Entity, Window, div, prelude::*, rgb};
use serde_json::{Map, Value};
use tracewave_core::{Error, Result};
use uuid::Uuid;

use crate::note::Note;
use super::{Workspace, control, label, section_title};

struct DraftField
{
    key: String,
    initial: String,
    note: Entity<Note>,
}

/// @brief 편집 기준 개정과 원본 값을 저장해 유효성 오류 뒤에도 같은 초안을 유지한다.
pub(super) struct GeometryProperties
{
    revision: Uuid,
    geometry: Uuid,
    command: Uuid,
    caption: String,
    provenance: Vec<(&'static str, String)>,
    fields: Vec<DraftField>,
    applied: bool,
}

impl GeometryProperties
{
    fn new(revision: Uuid, geometry: Uuid, caption: String, definitions: &[Value], cx: &mut Context<Workspace>) -> Self
    {
        let lookup = |key: &str| definitions.iter().find(|field| field["key"] == key);
        let fields = ["name","width.value","start.0.value","start.1.value","end.0.value","end.1.value",
            "center.0.value","center.1.value","radius.value","start_angle.value","sweep_angle.value",
            "size.0.value","size.1.value","rotation.value","finished_hole_diameter.value",
            "tool_hole_diameter.value","plating_thickness.value"]
            .into_iter().enumerate().filter_map(|(index,key)| {
                let definition = lookup(key)?;
                if definition["readonly"] != false || definition["editor"] != "text"
                {
                    return None;
                }
                let initial = definition["value"].as_str()?.to_owned();
                let caption = definition["label"].as_str()?;
                let title = if let Some(quantity) = key.strip_suffix(".value")
                {
                    let mode = lookup(&format!("{quantity}.mode"))?;
                    if mode["value"] != "value"
                    {
                        return None;
                    }
                    let unit = lookup(&format!("{quantity}.unit"))?["value"].as_str()?;
                    format!("{caption} ({unit})")
                }
                else
                {
                    caption.to_owned()
                };
                let id = format!("geometry-property-{key}");
                let note = cx.new(|cx| Note::new(id,title,cx).with_value(initial.clone()).with_tab_index(48 + index as isize));
                Some(DraftField {key:key.to_owned(),initial,note})
            }).collect();
        let provenance = [("layer_id","층"),("material_ref","재료"),("net_id","네트"),("source_ref","출처")]
            .into_iter().filter_map(|(key,title)| {
                let definition = lookup(key)?;
                let value = &definition["value"];
                let display = definition["choices"].as_array().and_then(|choices| {
                    choices.iter().find(|choice| choice["value"] == *value).and_then(|choice| choice["label"].as_str())
                }).or_else(|| value.as_str()).filter(|value| !value.is_empty()).unwrap_or("미정");
                Some((key,format!("{title} {display}")))
            }).collect();
        Self {revision,geometry,command:Uuid::new_v4(),caption,provenance,fields,applied:false}
    }

    fn changes(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut changed = Map::new();
        for field in &self.fields
        {
            let value = field.note.read(cx).committed_value()
                .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 적용하십시오."))?;
            if value != field.initial
            {
                changed.insert(field.key.clone(),Value::String(value.to_owned()));
            }
        }
        if changed.is_empty()
        {
            return Err(Error::Conflict("변경된 도체 속성이 없습니다."));
        }
        Ok(Value::Object(changed))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let button = if self.applied { "미저장 속성 저장" } else { "적용 후 저장" };
        div().w_full().min_w_0().flex().flex_col().gap_2().border_1().border_color(rgb(0xd0d8e3)).p_3()
            .child(section_title("도체 속성"))
            .child(label("geometry-property-selection",self.caption.clone()))
            .children(self.provenance.iter().map(|(key,text)| label(format!("geometry-origin-{key}"),text.clone())))
            .children(self.fields.iter().map(|field| field.note.clone()))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("apply-geometry-properties",button,66)
                    .on_click(cx.listener(|workspace,_,window,cx| workspace.save_geometry_properties(window,cx))))
                .when(!self.applied, |actions| actions.child(control("cancel-geometry-properties","취소",67)
                    .on_click(cx.listener(|workspace,_,window,cx| workspace.close_geometry_properties(window,cx))))))
    }
}

impl Workspace
{
    pub(super) fn open_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        let Some(geometry) = self.selected else
        {
            return;
        };
        let revision = self.project.head();
        match self.project.geometry_property_fields(revision,geometry)
        {
            Ok(definitions) =>
            {
                let caption = self.drawing.name(geometry).map_or_else(|| geometry.to_string(),str::to_owned);
                let editor = GeometryProperties::new(revision,geometry,caption,&definitions,cx);
                if let Some(first) = editor.fields.first()
                {
                    first.note.read(cx).focus.clone().focus(window,cx);
                }
                self.geometry_properties = Some(editor);
                self.error = None;
            }
            Err(error) =>
            {
                self.error = Some(error.to_string());
            }
        }
        cx.notify();
    }

    fn save_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.geometry_properties.take() else
        {
            return;
        };
        let result = (|| -> Result<()> {
            if !editor.applied
            {
                let changed = editor.changes(cx)?;
                self.project.apply_geometry_properties(editor.revision,editor.geometry,editor.command,&changed)?;
                editor.applied = true;
            }
            self.finish_edit()
        })();
        match result
        {
            Ok(()) => self.close_geometry_properties(window,cx),
            Err(error) =>
            {
                self.geometry_properties = Some(editor);
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }

    fn close_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.geometry_properties = None;
        self.error = None;
        if let Some(focus) = self.geometry_property_focus.clone()
        {
            focus.focus(window,cx);
        }
        cx.notify();
    }
}
