//! @brief 입력칸과 초점을 한 쌍으로 유지하고 검토에 실패한 탭을 다시 연다.

use super::validation::{self, Field, Problem};
use super::{CatalogView, FIELDS, MaterialEditor, Note};
use crate::scroll_target::Target;
use gpui::{App, Context, Div, Entity, ScrollHandle, Window};
use serde_json::{Value, json};

/// @brief 창 크기가 바뀌거나 숨은 탭에서 돌아와도 편집 중인 값과 초점을 함께 표시한다.
pub(super) struct Entry
{
    pub(super) note: Entity<Note>,
    target: Target,
}

impl Entry
{
    /// @brief 사용자가 값을 고치면 직전 검토의 진단이 여전히 해당 칸에 유효한지 다시 확인한다.
    pub(super) fn new(note: Entity<Note>, window: &mut Window, cx: &mut Context<CatalogView>) -> Self
    {
        let focus = note.read(cx).focus.clone();
        cx.observe(&note, |_, _, cx| cx.notify()).detach();
        Self { note, target: Target::new(focus, window, cx) }
    }

    /// @brief 창의 고정 도구와 아래 상태 영역 사이에서 가려진 입력칸만 드러낸다.
    pub(super) fn show(&self, scroll: &ScrollHandle) -> Div
    {
        self.target.track(scroll, self.note.clone())
    }
}

impl MaterialEditor
{
    /// @brief 새 재료와 선택한 기존 층 ID의 대응만 공개 PCB 검토 입력으로 전달한다.
    fn input(&self, cx: &App) -> Result<Value, Problem>
    {
        let name = validation::material_name(self.name.note.read(cx).value())?;
        let mut choices = json!({});
        for (index, property) in self.properties.iter().enumerate()
        {
            let mut choice = validation::property(index, property.mode,
                property.value.note.read(cx).value(), property.reason.note.read(cx).value())?;
            if let Some(observation) = &property.observation
            {
                choice["record_id"] = observation["item"]["id"].clone();
            }
            choices[FIELDS[index].0] = choice;
        }
        let validity = validation::band(self.band.min.note.read(cx).value(), self.band.max.note.read(cx).value(),
            self.band.reason.note.read(cx).value())?;
        let mut specification = json!({"catalog_id":self.catalog_id,"source":null,"materials":[{
            "key":"observation","name":name,"properties":choices,"validity_hz":validity
        }]});
        if self.layer != 0
        {
            specification["material_assignments"][&self.layers[self.layer].0] = json!("observation");
        }
        Ok(json!({"expected_revision":self.expected_revision,"selection_id":self.selection_id,"specification":specification}))
    }

    /// @brief 새 오류는 검토할 때만 표시한다. 이미 고친 칸의 안내는 입력 중에도 해제한다.
    pub(in crate::catalog_view) fn message(&self, cx: &App) -> Option<String>
    {
        let field = self.invalid?;
        let issue = self.input(cx).err()?;
        (issue.field == field).then_some(issue.message)
    }

    /// @brief 검토 오류가 있는 입력만 드러내며 숨겨진 관측 원문과 직접 입력값을 수정하지 않는다.
    pub(in crate::catalog_view) fn prepare(&mut self, window: &mut Window, cx: &mut Context<CatalogView>) -> Option<Value>
    {
        self.invalid = None;
        match self.input(cx)
        {
            Ok(input) => Some(input),
            Err(issue) =>
            {
                self.invalid = Some(issue.field);
                self.active = issue.field.tab(self.active);
                self.search.open = false;
                let entry = match issue.field
                {
                    Field::Name => &self.name,
                    Field::Value(index) => &self.properties[index].value,
                    Field::Reason(index) => &self.properties[index].reason,
                    Field::Minimum => &self.band.min,
                    Field::Maximum => &self.band.max,
                    Field::BandReason => &self.band.reason,
                };
                entry.target.request();
                entry.target.focus.focus(window, cx);
                cx.notify();
                None
            }
        }
    }
}
