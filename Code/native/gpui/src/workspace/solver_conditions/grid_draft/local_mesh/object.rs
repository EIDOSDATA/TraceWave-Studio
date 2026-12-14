//! @brief 국부 격자의 급전, 비아와 표면층 개구를 동일한 저장 원본으로 선택한다.

use super::{RuleTarget, Workspace, control, issue, label, text, uuid};
use crate::workspace::named_control;
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::Result;
use uuid::Uuid;

const PAGE: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ObjectKind
{
    Port,
    Via,
    Opening,
}

impl ObjectKind
{
    pub(super) const ALL: [Self; 3] = [Self::Port, Self::Via, Self::Opening];

    pub(super) fn key(self) -> &'static str
    {
        match self
        {
            Self::Port => "port",
            Self::Via => "via",
            Self::Opening => "surface_opening",
        }
    }

    pub(super) fn add_title(self) -> (&'static str, &'static str)
    {
        match self
        {
            Self::Port => ("solver-local-mesh-add", "급전 규칙 추가"),
            Self::Via => ("solver-local-via-add", "비아 규칙 추가"),
            Self::Opening => ("solver-local-opening-add", "개구 규칙 추가"),
        }
    }

    fn label(self) -> &'static str
    {
        match self
        {
            Self::Port => "급전",
            Self::Via => "비아",
            Self::Opening => "표면층 개구",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Reference
{
    id: Uuid,
    opening: Option<String>,
}

impl Reference
{
    fn read(kind: ObjectKind, row: &Value, key: &str) -> Option<Self>
    {
        let id = uuid(&row[key])?;
        let opening = if kind == ObjectKind::Opening
        {
            Some(row["opening_sha256"].as_str()?.to_owned())
        }
        else
        {
            None
        };
        Some(Self { id, opening })
    }

    fn detail(&self) -> String
    {
        self.opening.as_ref().map_or_else(|| self.id.to_string(), |hash| format!("{} · {hash}", self.id))
    }
}

pub(super) struct ObjectDraft
{
    pub(super) kind: ObjectKind,
    options: Vec<(Reference, String)>,
    chosen: Option<Reference>,
    page: usize,
    targets: [FocusHandle; PAGE],
    previous: FocusHandle,
    next: FocusHandle,
}

impl ObjectDraft
{
    pub(super) fn new(kind: ObjectKind, targets: &[Value], previous: &Value, cx: &mut Context<Workspace>) -> Self
    {
        let chosen = Reference::read(kind, previous, "object_id");
        let options: Vec<_> = targets.iter().filter(|target| target["kind"] == kind.key())
            .filter_map(|target| Some((Reference::read(kind, target, "id")?, text(&target["name"]).to_owned()))).collect();
        let page = options.iter().position(|(reference, _)| chosen.as_ref() == Some(reference)).unwrap_or_default() / PAGE;
        let focus = std::array::from_fn(|index| cx.focus_handle().tab_index(62 + index as isize).tab_stop(true));
        Self { kind, options, chosen, page, targets: focus, previous: cx.focus_handle().tab_index(60).tab_stop(true),
            next: cx.focus_handle().tab_index(61).tab_stop(true) }
    }

    pub(super) fn has_selection(&self) -> bool
    {
        self.chosen.is_some()
    }

    /// @brief 같은 이름의 대상도 ID와 개구 해시로 구분하고 페이지만 넘긴 경우에는 변경으로 보지 않는다.
    pub(super) fn review_target(&self, previous: &Value) -> (&'static str, String, String)
    {
        let describe = |reference: Option<&Reference>|
        {
            let Some(reference) = reference else
            {
                return "선택 안 함".to_owned();
            };
            let name = self.options.iter().find(|(option, _)| option == reference)
                .map_or("저장 원본", |(_, name)| name.as_str());
            format!("{name} · {}", reference.detail())
        };
        let original = Reference::read(self.kind, previous, "object_id");
        (self.kind.label(), describe(original.as_ref()), describe(self.chosen.as_ref()))
    }

    pub(super) fn choice_focus(&self) -> Option<FocusHandle>
    {
        let base = self.page * PAGE;
        if base >= self.options.len()
        {
            return None;
        }
        let index = self.options[base..].iter().take(PAGE).position(|(reference, _)| self.chosen.as_ref() == Some(reference))
            .unwrap_or_default();
        Some(self.targets[index].clone())
    }

    /// @brief 원래 ID 및 개구 해시를 함께 유지해 같은 표면층의 두 개구를 구별한다.
    pub(super) fn fields(&self, index: usize) -> Result<Map<String, Value>>
    {
        let selection = self.chosen.as_ref().ok_or_else(|| issue(index, "국부 격자의 대상 원본을 선택하십시오.", "object_id"))?;
        let mut fields = Map::from_iter([("kind".to_owned(), json!(self.kind.key())), ("object_id".to_owned(), json!(selection.id))]);
        if let Some(hash) = &selection.opening
        {
            fields.insert("opening_sha256".to_owned(), json!(hash));
        }
        Ok(fields)
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let base = self.page * PAGE;
        let end = (base + PAGE).min(self.options.len());
        let choices = self.options[base..end].iter().enumerate().map(|(index, (reference, name))| {
            let id = reference.opening.as_ref().map_or_else(|| format!("solver-local-target-{}", reference.id),
                |hash| format!("solver-local-target-{}-{hash}", reference.id));
            let active = self.chosen.as_ref() == Some(reference);
            named_control(id, name.clone(), 62 + index as isize).role(Role::RadioButton)
                .aria_label(format!("{name} · {}", reference.detail()))
                .track_focus(&self.targets[index]).aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.choose_local_target(base + index, cx)))
        });
        div().flex().flex_col().gap_2()
            .when(self.options.len() > PAGE, |pane| pane.child(div().flex().flex_wrap().gap_2()
                .child(label("solver-local-target-page", format!("{}~{end}번 · 총 {}개", base + 1, self.options.len())))
                .when(base > 0, |row| row.child(control("solver-local-target-previous", "이전 대상", 60).track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.page_local_target(false, window, cx)))))
                .when(end < self.options.len(), |row| row.child(control("solver-local-target-next", "다음 대상", 61).track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.page_local_target(true, window, cx)))))))
            .child(div().id("solver-local-target-options").accessibility_id("solver-local-target-options")
                .role(Role::Group).aria_label(format!("{} 원본 목록", self.kind.label()))
                .flex().flex_wrap().gap_2().children(choices))
            .when_some(self.chosen.as_ref(), |pane, reference| {
                let title = self.options.iter().find(|(option, _)| option == reference).map_or("저장 원본", |(_, name)| name);
                pane.child(label("solver-local-target-selected", format!("{title} · {}", reference.detail())))
            })
    }
}

impl Workspace
{
    fn object_rule(&mut self) -> Option<&mut ObjectDraft>
    {
        let local = &mut self.conditions.as_mut()?.grid_draft.as_mut()?.local;
        match &mut local.edit.as_mut()?.target
        {
            RuleTarget::Object(draft) => Some(draft),
            RuleTarget::Gap(_) => None,
        }
    }

    fn choose_local_target(&mut self, index: usize, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.object_rule()
        {
            if let Some((reference, _)) = draft.options.get(index)
            {
                draft.chosen = Some(reference.clone());
                cx.notify();
            }
        }
    }

    fn page_local_target(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.object_rule()
        {
            let next = if forward { draft.page.saturating_add(1) } else { draft.page.saturating_sub(1) };
            if next * PAGE < draft.options.len() && next != draft.page
            {
                draft.page = next;
                if next == 0
                {
                    draft.next.focus(window, cx);
                }
                else if (next + 1) * PAGE >= draft.options.len()
                {
                    draft.previous.focus(window, cx);
                }
                cx.notify();
            }
        }
    }
}
