//! @brief 단면과 표의 표시 순서를 분리하고 같은 기본 층의 선택과 초점을 유지한다.

use super::model::{Source, rows};
use super::section::{interval, millimeters};
use super::Workspace;
use crate::scroll_target::Target;
use crate::workspace::label;
use gpui::{Context, Div, FocusHandle, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

mod comparison;
pub(super) use comparison::Comparison;

#[cfg(test)]
mod tests;

/// @brief 단면은 위에서 아래로, 표는 저장된 순서로 탐색한다.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place
{
    Strip,
    Table,
}

/// @brief 누락되거나 중복된 ID로 임의의 행을 연결하지 않는다.
fn identities(layers: &[Value]) -> Vec<Option<Uuid>>
{
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    let mut ids = Vec::with_capacity(layers.len());
    for layer in layers
    {
        let id = layer["id"].as_str().and_then(|raw| Uuid::parse_str(raw).ok());
        if let Some(id) = id && !seen.insert(id)
        {
            duplicates.insert(id);
        }
        ids.push(id);
    }
    for id in &mut ids
    {
        if id.is_some_and(|key| duplicates.contains(&key))
        {
            *id = None;
        }
    }
    ids
}

/// @brief 방향키로 인접한 선택 가능 층을 찾고 목록 끝에서는 정지한다.
fn neighbor(order: &[Uuid], current: Uuid, place: Place, down: bool) -> Option<Uuid>
{
    let index = order.iter().position(|id| *id == current)?;
    let next = if down == (place == Place::Table)
    {
        index.checked_add(1)?
    }
    else
    {
        index.checked_sub(1)?
    };
    order.get(next).copied()
}

/// @brief 두 선택 경로가 같은 재료명과 Z 범위를 표시하도록 저장한 층에서 직접 읽는다.
pub(super) fn values(source: &Source, layer: &Value) -> [String; 4]
{
    let material = layer["material_id"].as_str()
        .and_then(|id| source.materials.get(id)).map(String::as_str).unwrap_or("미정");
    [
        layer["name"].as_str().unwrap_or("이름 미정").to_owned(),
        material.to_owned(),
        millimeters(&layer["thickness"]),
        interval(&layer["z_min"], &layer["z_max"]),
    ]
}

/// @brief 미정 두께는 영이나 단위가 붙은 실측값처럼 읽지 않는다.
fn summary(source: &Source, layer: &Value) -> String
{
    let [name, material, thickness, range] = values(source, layer);
    let unit = if layer["thickness"].is_number()
    {
        " mm"
    }
    else
    {
        ""
    };
    format!("선택한 층 · {name} · {material} · 두께 {thickness}{unit} · Z {range} mm")
}

/// @brief 설정값과 독립된 선택이므로 명목 두께의 검토·적용 요청에는 포함하지 않는다.
pub(super) struct Selection
{
    selected: Option<Uuid>,
    order: Vec<Uuid>,
    entries: HashMap<Uuid, Entry>,
    shown: comparison::Shown,
}

/// @brief 한 층의 두 입력 경로는 같은 ID를 쓰고 서로 다른 초점 핸들을 가진다.
pub(super) struct Entry
{
    pub(super) id: Uuid,
    pub(super) strip: Target,
    pub(super) table: Target,
    summary: String,
}

impl Selection
{
    /// @brief 최초 저장 개정에서 양쪽 초점을 만들고 같은 재료를 공유하는 층도 구분한다.
    pub(super) fn new(source: &Source, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let layers = rows(&source.report["stack_review"]["rows"]);
        let mut entries = HashMap::new();
        let mut order = Vec::new();
        let mut target = |index| Target::new(cx.focus_handle().tab_index(index).tab_stop(true), window, cx);
        for (index, (layer, id)) in layers.iter().zip(identities(layers)).enumerate()
        {
            let Some(id) = id else
            {
                continue;
            };
            order.push(id);
            entries.insert(id, Entry
            {
                id,
                strip: target(9 + (layers.len() - 1 - index) as isize),
                table: target(9 + (layers.len() + index) as isize),
                summary: format!("{} · 층 ID {id}", summary(source, layer)),
            });
        }
        Self { selected: None, order, entries, shown: Default::default() }
    }

    /// @brief 화면 순번이나 이름을 사용하지 않고 개정의 기본 층 ID를 대조한다.
    pub(super) fn entry(&self, layer: &Value) -> Option<&Entry>
    {
        self.entries.get(&Uuid::parse_str(layer["id"].as_str()?).ok()?)
    }

    /// @brief 이탈을 취소할 때 현재 편집기가 보유한 단면 또는 표의 초점만 복원한다.
    pub(super) fn owns(&self, focus: &FocusHandle) -> bool
    {
        self.entries.values().any(|entry| &entry.strip.focus == focus || &entry.table.focus == focus)
    }

    /// @brief 표와 단면의 선택 강조가 일치하는지 판정한다.
    pub(super) fn selected(&self, id: Uuid) -> bool
    {
        self.selected == Some(id)
    }

    /// @brief 같은 편집기에서 받은 선택만 처리하고 입력 사유와 검토 명령을 유지한다.
    pub(super) fn pick(&mut self, id: Uuid, place: Place, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let Some(entry) = self.entries.get(&id) else
        {
            return;
        };
        let target = match place
        {
            Place::Strip => &entry.strip,
            Place::Table => &entry.table,
        };
        self.selected = Some(id);
        self.shown.set(None);
        target.request();
        target.focus.focus(window, cx);
        cx.notify();
    }

    /// @brief 방향키는 단면 또는 표에 초점이 있을 때만 사용한다.
    pub(super) fn step(&mut self, down: bool, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        let current = self.entries.values().find_map(|entry|
        {
            if entry.strip.focus.is_focused(window)
            {
                Some((entry.id, Place::Strip))
            }
            else if entry.table.focus.is_focused(window)
            {
                Some((entry.id, Place::Table))
            }
            else
            {
                None
            }
        });
        let Some((id, place)) = current else
        {
            return false;
        };
        if let Some(next) = neighbor(&self.order, id, place, down)
        {
            self.pick(next, place, window, cx);
        }
        true
    }

    /// @brief 좁은 창에서 단면이나 표가 본문 밖으로 이동해도 선택 근거를 읽게 한다.
    pub(super) fn pinned(&self) -> Div
    {
        let text = self.selected.and_then(|id| self.entries.get(&id))
            .map(|entry| entry.summary.clone())
            .unwrap_or_else(|| "단면이나 구성 표에서 기본 층을 선택하세요.".to_owned());
        div().w_full().flex().items_center().gap_1().px_2().py_1()
            .bg(rgb(0xe6f0fc)).border_l_2().border_color(rgb(0x125ba3))
            .child(label("stack-selected-layer", text.clone()).aria_label(text)
                .flex_1().min_w_0().text_color(rgb(0x183f67)))
            .child(label("stack-layer-keys", "↑ ↓ 층 이동".to_owned()).flex_none())
    }
}

impl Workspace
{
    /// @brief 이전 화면의 단추나 폐기 확인창 뒤의 선택 요청은 현재 편집기에 전달하지 않는다.
    pub(super) fn pick_stack_layer(
        &mut self, id: Uuid, handle: &FocusHandle, place: Place, window: &mut Window, cx: &mut Context<Self>,
    )
    {
        let Some(editor) = &mut self.stack_editor else
        {
            return;
        };
        if editor.departure.is_some() || editor.fields(cx).is_err()
        {
            return;
        }
        let Some(entry) = editor.selection.entries.get(&id) else
        {
            return;
        };
        let expected = match place
        {
            Place::Strip => &entry.strip.focus,
            Place::Table => &entry.table.focus,
        };
        if expected == handle
        {
            editor.selection.pick(id, place, window, cx);
        }
    }
}
