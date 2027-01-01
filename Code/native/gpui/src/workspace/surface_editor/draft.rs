//! @brief 표면층의 수량·이름·개구·사유를 한글 조합 가능한 독립 입력란으로 유지한다.

use super::Workspace;
use super::model::{Fields, rows, text};
use crate::note::Note;
use crate::scroll_target::Target;
use gpui::{App, Context, Div, Entity, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;
use std::collections::HashMap;
use tracewave_core::{Error, Result};

/// @brief 항목별 초점과 스크롤 구독의 수명을 해당 편집란에 한정한다.
pub(super) struct Input
{
    note: Entity<Note>,
    id: String,
    target: Target,
    scroll: ScrollHandle,
    _watch: Subscription,
}

/// @brief 선택 항목과 체크 상태를 참조 개정의 입력과 분리한다.
pub(super) struct Draft
{
    pub fields: Fields,
    pub notes: HashMap<String, Input>,
    pub options: HashMap<String, Vec<Target>>,
    pub openings: Vec<Input>,
    pub reason: Input,
}

impl Input
{
    /// @brief 조합과 선택 변경을 감시하되 값이 바뀐 경우에만 이전 검토를 해제한다.
    fn new(id: String, title: String, initial: &str, index: isize, scroll: &ScrollHandle,
        window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let note = cx.new(|cx| Note::new(id.clone(), title, cx)
            .with_tab_index(index).with_value(initial.to_owned()));
        let target = Target::new(note.read(cx).focus.clone(), window, cx);
        let watch = cx.observe(&note, |workspace, _, cx|
        {
            if let Some(editor) = &mut workspace.surface_editor
            {
                editor.invalidate(cx);
            }
        });
        Self
        {
            note,
            id,
            target,
            scroll: scroll.clone(),
            _watch: watch,
        }
    }

    /// @brief 여러 개구를 하나의 입력기로 합쳐서 줄바꿈을 잃는 일을 방지한다.
    fn opening(index: usize, line: &str, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self::new(format!("surface-opening-{index}"), format!("개구 {} · X Y 폭 길이 (mm)", index + 1),
            line, 120 + 2 * index as isize, scroll, window, cx)
    }

    /// @brief 코어에는 확정된 문자열만 전달한다.
    fn committed(&self, cx: &App) -> Result<String>
    {
        self.note.read(cx).committed_value().map(str::to_owned)
            .ok_or(Error::Conflict("한글 조합을 확정하거나 취소한 뒤 진행하십시오."))
    }

    /// @brief 좁은 창에서도 입력란을 초점 순회로 찾을 수 있게 한다.
    pub(super) fn render(&self) -> Div
    {
        let row = div().id(format!("{}-row", self.id)).min_w_0().w_full().child(self.note.clone());
        self.target.track(&self.scroll, row)
    }

    /// @brief 개구 순번이 같아도 입력기가 바뀌면 이전 단추를 재사용하지 않는다.
    pub(super) fn row_id(&self, group: &'static str) -> gpui::ElementId
    {
        (group, self.note.entity_id()).into()
    }

    /// @brief 행 교체 뒤 이전 진단으로 다른 입력에 초점을 두지 않도록 입력기 핸들을 확인한다.
    pub(super) fn handle(&self) -> gpui::FocusHandle
    {
        self.target.focus.clone()
    }

    /// @brief 편집 시작 시 해당 입력에 초점을 둔다.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.target.request();
        self.target.focus.focus(window, cx);
    }
}

impl Draft
{
    /// @brief 입력기의 이름과 단위는 코어 양식에서 읽는다.
    pub(super) fn new(report: &Value, initial: &Fields, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let mut notes = HashMap::new();
        let mut options = HashMap::new();
        let mut flag_order = 110;
        for (index, field) in rows(&report["fields"]).iter().enumerate()
        {
            // @brief 같은 선택지의 초점을 유지하고 좁은 창에서 실제 단추까지 스크롤한다.
            let mut target = |order| Target::new(cx.focus_handle().tab_index(order).tab_stop(true), window, cx);
            if field["kind"] == "choice"
            {
                let order = 20 + index as isize * 6;
                let buttons = rows(&field["choices"]).iter().enumerate()
                    .map(|(i, _)| target(order + i as isize)).collect();
                options.insert(text(&field["key"]).to_owned(), buttons);
                continue;
            }
            if field["kind"] == "bool"
            {
                options.insert(text(&field["key"]).to_owned(), vec![target(flag_order)]);
                flag_order += 1;
                continue;
            }
            if !matches!(text(&field["kind"]), "text" | "quantity")
            {
                continue;
            }
            let key = text(&field["key"]);
            let mut title = text(&field["label"]).to_owned();
            if let Some(unit) = field["unit"].as_str()
            {
                title.push_str(&format!(" ({unit})"));
            }
            let input = Input::new(format!("surface-{key}"), title, text(&field["value"]),
                20 + index as isize * 6, scroll, window, cx);
            notes.insert(key.to_owned(), input);
        }
        let openings = initial.openings.iter().enumerate()
            .map(|(index, line)| Input::opening(index, line, scroll, window, cx)).collect();
        let reason = Input::new("surface-reason".to_owned(), "변경 사유".to_owned(), "", 145, scroll, window, cx);
        Self
        {
            fields: initial.clone(),
            notes,
            options,
            openings,
            reason,
        }
    }

    /// @brief 숨은 입력까지 포함하여 원본과 검토 당시의 값을 비교한다.
    pub(super) fn current(&self, cx: &App) -> Result<Fields>
    {
        let mut current = self.fields.clone();
        for (key, field) in &self.notes
        {
            current.values.insert(key.clone(), Value::String(field.committed(cx)?));
        }
        current.openings = self.openings.iter().map(|line| line.committed(cx)).collect::<Result<_>>()?;
        current.reason = self.reason.committed(cx)?;
        Ok(current)
    }

    /// @brief 이전 행을 유지하면서 개구를 추가하거나 지정한 한 행만 제거한다.
    pub(super) fn change_row(&mut self, remove: Option<usize>, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<()>
    {
        let mut lines = self.current(cx)?.openings;
        let focus = if let Some(index) = remove
        {
            if index >= lines.len()
            {
                return Err(Error::Conflict("선택한 개구가 없습니다."));
            }
            lines.remove(index);
            index.min(lines.len().saturating_sub(1))
        }
        else
        {
            if lines.len() >= 8
            {
                return Err(Error::Schema("개구는 표면층마다 최대 여덟 개입니다."));
            }
            lines.push(String::new());
            lines.len() - 1
        };
        self.openings = lines.iter().enumerate()
            .map(|(index, line)| Input::opening(index, line, scroll, window, cx)).collect();
        self.openings.get(focus).unwrap_or(&self.reason).focus(window, cx);
        Ok(())
    }
}
