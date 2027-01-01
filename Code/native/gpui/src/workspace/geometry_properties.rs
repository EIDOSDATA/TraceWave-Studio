//! @brief 선택한 도체의 원본 속성을 확인하고 저장 개정의 편집을 검토한다.

use super::focus_reveal::FocusTarget;
use gpui::{Context, Div, Entity, FocusHandle, Pixels, Point, Window, div, prelude::*, rgb};
use serde_json::{Map, Value};
use tracewave_core::{Error, Result};
use uuid::Uuid;

use crate::note::Note;
use super::{Pane, Workspace, control, label, section_title};

mod departure;
mod editor_access;
mod recovery;
mod source;

use editor_access::Controls;
use recovery::Stage;

const FIELD_KEYS: [&str; 17] = ["name","width.value","start.0.value","start.1.value","end.0.value","end.1.value",
    "center.0.value","center.1.value","radius.value","start_angle.value","sweep_angle.value",
    "size.0.value","size.1.value","rotation.value","finished_hole_diameter.value",
    "tool_hole_diameter.value","plating_thickness.value"];

/// @brief 표시 단위와 초기 문자열을 미적용 입력과 별도로 보관한다.
struct DraftField
{
    key: String,
    title: String,
    initial: String,
    value_mode: Option<String>,
    note: Entity<Note>,
}

/// @brief 문제 경로가 기존 도체 속성창의 직접 입력란을 가리키는지 확인한다.
pub(super) fn has_geometry_input(key: &str) -> bool
{
    FIELD_KEYS.contains(&key)
}

/// @brief 편집 기준 개정과 원본 값을 저장해 유효성 오류 뒤에도 같은 초안을 유지한다.
pub(super) struct GeometryProperties
{
    revision: Uuid,
    geometry: Uuid,
    command: Uuid,
    controls: Controls,
    caption: String,
    provenance: Vec<(&'static str, String)>,
    fields: Vec<DraftField>,
    from_problem: bool,
    pub(super) coordinate_origin: Option<(FocusHandle, Point<Pixels>)>,
    stage: Stage,
    source: Option<source::SourceView>,
    source_entry: FocusTarget,
    apply_focus: FocusTarget,
    cancel_focus: FocusTarget,
}

impl GeometryProperties
{
    /// @brief 선택한 도체의 편집 명령과 입력란을 한 번 만들고 출처를 보는 동안 그대로 둔다.
    fn new(revision: Uuid, geometry: Uuid, caption: String, definitions: &[Value], requested: Option<&str>,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let lookup = |key: &str| definitions.iter().find(|field| field["key"] == key);
        let fields = FIELD_KEYS.into_iter().enumerate()
            .filter(|(_, key)| requested.is_none_or(|target| target == *key))
            .filter_map(|(index, key)|
            {
                let definition = lookup(key)?;
                if definition["readonly"] != false || definition["editor"] != "text"
                {
                    return None;
                }
                let initial = definition["value"].as_str()?.to_owned();
                let caption = crate::core_display::caption(key, definition["label"].as_str()?);
                let (title, value_mode) = if let Some(quantity) = key.strip_suffix(".value")
                {
                    let mode_key = format!("{quantity}.mode");
                    let mode = lookup(&mode_key)?["value"].as_str()?;
                    if mode != "value" && (mode != "missing" || requested.is_none())
                    {
                        return None;
                    }
                    let unit = lookup(&format!("{quantity}.unit"))?["value"].as_str()?;
                    (format!("{caption} ({unit})"), (mode == "missing").then_some(mode_key))
                }
                else
                {
                    (caption.to_owned(), None)
                };
                let id = format!("geometry-property-{key}");
                let note = cx.new(|cx| Note::new(id, title.clone(), cx).with_value(initial.clone()).with_tab_index(48 + index as isize));
                Some(DraftField { key: key.to_owned(), title, initial, value_mode, note })
            }).collect();
        let provenance = [("layer_id","층"),("material_ref","재료"),("net_id","네트"),("source_ref","출처")]
            .into_iter().filter_map(|(key, title)|
            {
                let definition = lookup(key)?;
                let value = &definition["value"];
                let display = definition["choices"].as_array().and_then(|choices|
                {
                    choices.iter().find(|choice| choice["value"] == *value).and_then(|choice| choice["label"].as_str())
                }).or_else(|| value.as_str()).filter(|value| !value.is_empty()).unwrap_or("미정");
                Some((key, format!("{title} {display}")))
            }).collect();
        Self
        {
            revision, geometry, command: Uuid::new_v4(), controls: Controls::new(revision), caption, provenance, fields,
            from_problem: requested.is_some(), coordinate_origin: None, stage: Stage::Editing, source: None,
            source_entry: FocusTarget::new(68, window, cx),
            apply_focus: FocusTarget::new(66, window, cx),
            cancel_focus: FocusTarget::new(67, window, cx),
        }
    }

    /// @brief 끝점 X부터 실제로 편집 가능한 좌표 입력을 찾는다. 원호는 중심과 각도를 기존 단위로 편집한다.
    pub(super) fn coordinate_focus(&self, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        ["end.0.value", "end.1.value", "start.0.value", "start.1.value", "center.0.value", "center.1.value",
            "sweep_angle.value", "start_angle.value"].into_iter().find_map(|key|
        {
            self.fields.iter().find(|field| field.key == key).map(|field| field.note.read(cx).focus.clone())
        })
    }

    /// @brief 한글 조합이 끝난 입력 중 원래 문자열과 다른 항목만 적용한다.
    fn changes(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut changed = Map::new();
        for field in &self.fields
        {
            let value = field.note.read(cx).committed_value()
                .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 적용하십시오."))?;
            if value != field.initial
            {
                if let Some(mode) = &field.value_mode
                {
                    changed.insert(mode.clone(), Value::String("value".to_owned()));
                }
                changed.insert(field.key.clone(), Value::String(value.to_owned()));
            }
        }
        if changed.is_empty()
        {
            return Err(Error::Conflict("변경된 도체 속성이 없습니다."));
        }
        Ok(Value::Object(changed))
    }

    /// @brief 입력과 단추의 외부 자동화 이름은 유지하고 현재 편집 단계에만 내부 노드를 연결한다.
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(source) = &self.source
        {
            return source.render(&self.caption, cx);
        }
        let controls = self.controls;
        let notice = if self.stage == Stage::Refresh
        {
            "저장한 속성입니다. 화면을 다시 읽은 뒤 편집할 수 있습니다."
        }
        else
        {
            "적용한 속성입니다. 저장을 완료한 뒤 다시 편집할 수 있습니다."
        };
        let panel = div().id(controls.id()).w_full().min_w_0().flex().flex_col().gap_2()
            .border_1().border_color(rgb(0xd0d8e3)).p_3()
            .on_key_down(cx.listener(move |workspace, event: &gpui::KeyDownEvent, window, cx|
            {
                controls.key_down(workspace, event, window, cx);
            }))
            .child(section_title("도체 속성"))
            .child(label("geometry-property-selection", self.caption.clone()))
            .children(self.provenance.iter().map(|(key, text)| label(format!("geometry-origin-{key}"), text.clone())))
            .when(!self.stage.applied(), |panel| panel.children(self.fields.iter().map(|field|
            {
                super::compact_design::tracked_input(&field.note, cx)
            })))
            .when(self.stage.applied(), |panel| panel
                .child(label("geometry-properties-read-only", notice.to_owned()))
                .children(self.fields.iter().map(|field|
                {
                    label(format!("geometry-property-{}", field.key),
                        format!("{} · {}", field.title, field.note.read(cx).value()))
                })))
            .child(self.editor_actions(cx));
        div().w_full().min_w_0().child(panel)
    }
}

impl Workspace
{
    /// @brief 현재 선택의 속성을 한 번만 열어 기존 초안을 늦게 도착한 진입 요청으로 바꾸지 않는다.
    pub(super) fn open_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::Design || self.has_input_review() || self.design_is_editing()
        {
            return;
        }
        self.cancel_board_drag(cx);
        let Some(geometry) = self.selected else
        {
            return;
        };
        let revision = self.project.head();
        self.begin_geometry_properties(revision, geometry, None, window, cx);
    }

    /// @brief 문제의 직접 입력란이 현재 개정에 있는지 확인하고 같은 속성 편집을 연다.
    pub(super) fn open_geometry_input_from_problem(&mut self, revision: Uuid, geometry: Uuid, key: &str,
        window: &mut Window, cx: &mut Context<Self>)
    {
        if self.design_is_editing()
        {
            self.error = Some("설계 화면에서 열어 둔 편집을 마친 뒤 입력란을 여십시오.".to_owned());
            cx.notify();
            return;
        }
        self.cancel_board_drag(cx);
        self.begin_geometry_properties(revision, geometry, Some(key), window, cx);
    }

    /// @brief 편집 가능한 입력을 확인한 뒤 속성을 표시하고 첫 입력란에 초점을 둔다.
    fn begin_geometry_properties(&mut self, revision: Uuid, geometry: Uuid, requested: Option<&str>,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let result = (|| -> Result<GeometryProperties>
        {
            let definitions = self.project.geometry_property_fields(revision, geometry)?;
            let caption = self.drawing.name(geometry).or_else(|| definitions.iter()
                .find(|field| field["key"] == "name").and_then(|field| field["value"].as_str()).filter(|name| !name.is_empty()))
                .map_or_else(|| geometry.to_string(), str::to_owned);
            let editor = GeometryProperties::new(revision, geometry, caption, &definitions, requested, window, cx);
            if requested.is_some() && editor.fields.is_empty()
            {
                return Err(Error::Unsupported("이 검사 입력은 도체 창의 직접 입력란에서 편집할 수 없습니다."));
            }
            Ok(editor)
        })();
        match result
        {
            Ok(editor) =>
            {
                if editor.from_problem
                {
                    self.pane = Pane::Design;
                    self.selected = self.drawing.has_entity(geometry).then_some(geometry);
                    self.scroll_to_design(cx);
                }
                if let Some(first) = editor.fields.first()
                {
                    first.note.read(cx).focus.clone().focus(window, cx);
                }
                self.geometry_properties = Some(editor);
                self.compact_design.edit_properties();
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 검토에서 요청한 경우에도 같은 명령과 개정으로 한 번 적용하고 저장한다.
    pub(super) fn save_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(mut editor) = self.geometry_properties.take() else
        {
            return;
        };
        let result = (|| -> Result<()>
        {
            if !editor.stage.applied()
            {
                let changed = editor.changes(cx)?;
                let receipt = self.project.apply_geometry_properties(editor.revision, editor.geometry, editor.command, &changed)?;
                editor.stage = Stage::Save;
                editor.controls = Controls::new(receipt.new_revision);
            }
            editor.source = None;
            if !editor.controls.matches_revision(self.project.head())
            {
                return Err(Error::Conflict("속성을 적용한 개정과 현재 편집 개정이 다릅니다. 저장 상태를 확인하십시오."));
            }
            if editor.from_problem
            {
                self.selected = Some(editor.geometry);
            }
            self.finish_edit()
        })();
        match result
        {
            Ok(()) => self.finish_geometry_properties(editor, window, cx),
            Err(error) =>
            {
                let message = self.property_error(&mut editor, error, window, cx);
                self.geometry_properties = Some(editor);
                self.error = Some(message);
                cx.notify();
            }
        }
    }

    /// @brief Esc와 취소 단추는 변경된 입력이 있으면 해당 값을 확인한 뒤 닫는다.
    fn cancel_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.geometry_properties.as_ref().is_some_and(|editor| !editor.stage.applied())
            && !self.request_target_departure(super::TargetDeparture::Dismiss, window, cx)
        {
            self.close_geometry_properties(window, cx);
        }
    }

    /// @brief 기존 직접 취소와 검토에서 명시한 입력 버리기를 같은 복귀 경로에 연결한다.
    pub(super) fn close_geometry_properties(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.geometry_properties.as_ref().is_some_and(|editor| editor.stage.applied())
        {
            return;
        }
        if let Some(editor) = self.geometry_properties.take()
        {
            self.finish_geometry_properties(editor, window, cx);
        }
    }

    /// @brief 문제에서 연 입력과 도구 막대에서 연 좌표는 각각 원래 진입점에 복귀한다.
    fn finish_geometry_properties(&mut self, editor: GeometryProperties, window: &mut Window, cx: &mut Context<Self>)
    {
        self.error = None;
        if editor.from_problem
        {
            self.open_problems(window, cx);
            return;
        }
        if let Some((focus, offset)) = editor.coordinate_origin
        {
            self.scroll.set_offset(offset);
            focus.focus(window, cx);
        }
        else if let Some(focus) = &self.geometry_property_focus
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}
