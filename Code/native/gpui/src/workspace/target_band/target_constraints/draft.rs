//! @brief 기판 한계와 제조 규칙 연결의 변경값을 같은 목표 제약 명령으로 모은다.

use super::{BOARD_LIMITS, Workspace, control, field, label, project_choices, project_field, section_title, text};
use crate::{note::Note, workspace::{named_control, scroll_focus, scroll_focus_if}};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod feedback;

const MANUFACTURING: &str = "manufacturing_profile_id";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace::target_band) enum LimitMode
{
    Value,
    Missing,
    NotApplicable,
}

impl LimitMode
{
    fn key(self) -> &'static str
    {
        match self
        {
            Self::Value => "value",
            Self::Missing => "missing",
            Self::NotApplicable => "not_applicable",
        }
    }

    fn label(self) -> &'static str
    {
        match self
        {
            Self::Value => "직접 입력",
            Self::Missing => "한계 미정",
            Self::NotApplicable => "적용 안 함",
        }
    }

    fn load(key: &str) -> Self
    {
        match key
        {
            "value" => Self::Value,
            "missing" => Self::Missing,
            _ => Self::NotApplicable,
        }
    }
}

pub(in crate::workspace::target_band) struct LimitDraft
{
    pub(super) title: String,
    pub(in crate::workspace::target_band) unit: String,
    initial_mode: LimitMode,
    mode: LimitMode,
    initial_value: String,
    pub(in crate::workspace::target_band) input: Entity<Note>,
    modes: [FocusHandle; 3],
    anchor: ScrollAnchor,
    _scroll_focus: [Subscription; 4],
}

/// @brief 무차원의 저장 단위 기호는 실제 한계값과 혼동하지 않도록 풀어 쓴다.
fn display_unit(unit: &str) -> &str
{
    match unit
    {
        "1" => "무차원",
        _ => unit,
    }
}

/// @brief 색상과 별도로 화면과 읽기 이름에 현재 선택을 알린다.
fn choice_caption(title: &str, selected: bool) -> String
{
    if selected { format!("{title} · 선택됨") } else { title.to_owned() }
}

impl LimitDraft
{
    /// @brief 편집과 교정 안내가 동일한 단위 이름을 사용한다.
    pub(in crate::workspace::target_band) fn input_title(&self) -> String
    {
        format!("{} ({})", self.title, display_unit(&self.unit))
    }

    pub(in crate::workspace::target_band) fn new(fields: &Value, key: &str, base: isize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let value_key = format!("{key}.value");
        let title = text(&project_field(fields, &value_key)["label"]).to_owned();
        let unit = text(field(fields, &format!("{key}.unit"))).to_owned();
        let mode = LimitMode::load(text(field(fields, &format!("{key}.mode"))));
        let initial_value = field(fields, &value_key).as_str().unwrap_or_default().to_owned();
        let input = cx.new(|cx| Note::new(format!("target-rule-draft-{key}"), format!("{title} ({})", display_unit(&unit)), cx)
            .with_tab_index(base + 3).with_value(initial_value.clone()));
        let modes = std::array::from_fn(|option| cx.focus_handle().tab_index(base + option as isize).tab_stop(true));
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let input_focus = input.read(cx).focus.clone();
        let scroll_focus = std::array::from_fn(|index| {
            if let Some(mode) = modes.get(index)
            {
                scroll_focus_if(mode, &anchor, Window::last_input_was_keyboard, window, cx)
            }
            else
            {
                scroll_focus(&input_focus, &anchor, window, cx)
            }
        });
        Self { title, unit, initial_mode: mode, mode, initial_value, input, modes, anchor, _scroll_focus: scroll_focus }
    }

    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.modes[0].focus(window, cx);
    }

    /// @brief 직접 입력한 확정 원문과 실제 명령에서 값이 바뀌는지 여부를 함께 읽는다.
    pub(in crate::workspace::target_band) fn direct_value<'a>(&self, cx: &'a gpui::App) -> Option<(&'a str, bool)>
    {
        if self.mode != LimitMode::Value
        {
            return None;
        }
        let entered = self.input.read(cx).committed_value()?.trim();
        Some((entered, self.mode != self.initial_mode || entered != self.initial_value))
    }

    /// @brief 교정할 숫자에 초점을 맞추고 확정된 값만 선택한다.
    pub(in crate::workspace::target_band) fn correct(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.focus_value(window, cx);
        self.input.update(cx, |note, cx| note.select_for_correction(window, cx));
    }

    /// @brief 이미 직접 입력하는 한계의 숫자 입력란을 연다.
    pub(super) fn focus_value(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.mode == LimitMode::Value
        {
            self.input.read(cx).focus.clone().focus(window, cx);
        }
        else
        {
            self.focus(window, cx);
        }
    }

    /// @brief 같은 방식을 다시 눌러도 수치 입력으로 이동하되 실제 방식 변경만 알린다.
    pub(in crate::workspace::target_band) fn set_mode(&mut self, mode: LimitMode, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        let changed = self.mode != mode;
        self.mode = mode;
        if mode == LimitMode::Value
        {
            self.input.read(cx).focus.clone().focus(window, cx);
        }
        changed
    }

    pub(in crate::workspace::target_band) fn render(
        &self, key: &str, base: isize, activate: impl Fn(&mut Workspace, LimitMode, &mut Window, &mut Context<Workspace>) + Copy + 'static,
        cx: &mut Context<Workspace>,
    ) -> gpui::Stateful<Div>
    {
        let modes = div().flex().flex_wrap().gap_1().children([LimitMode::Value, LimitMode::Missing, LimitMode::NotApplicable]
            .into_iter().enumerate().map(|(position, mode)| {
                let selected = self.mode == mode;
                let caption = choice_caption(mode.label(), selected);
                named_control(format!("target-rule-draft-{key}-{}", mode.key()), caption.clone(), base + position as isize)
                    .track_focus(&self.modes[position]).role(Role::RadioButton)
                    .aria_label(format!("{} {caption}", self.title)).aria_selected(selected)
                    .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                    .when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| activate(view, mode, window, cx)))
            }));
        div().id(format!("target-rule-draft-group-{key}")).anchor_scroll(Some(self.anchor.clone()))
            .accessibility_id(format!("target-rule-draft-group-{key}")).role(Role::Group).aria_label(self.title.clone())
            .flex_1().min_w(px(360.)).flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(label(format!("target-rule-draft-title-{key}"), format!("{} · {}", self.title, display_unit(&self.unit))))
            .child(modes).when(self.mode == LimitMode::Value, |card| card.child(self.input.clone()))
    }

    pub(in crate::workspace::target_band) fn write_changes(&self, key: &str, values: &mut Map<String, Value>, cx: &Context<Workspace>) -> Result<()>
    {
        if self.mode != self.initial_mode
        {
            values.insert(format!("{key}.mode"), json!(self.mode.key()));
        }
        if self.mode == LimitMode::Value
        {
            let value = self.input.read(cx).committed_value().map(str::trim)
                .ok_or(Error::Schema("한계 입력 조합을 마치십시오."))?;
            if value != self.initial_value
            {
                values.insert(format!("{key}.value"), json!(value));
            }
        }
        Ok(())
    }
}

pub(super) struct ConstraintDraft
{
    pub(super) command: Uuid,
    pub(super) from_check: bool,
    limits: [LimitDraft; BOARD_LIMITS.len()],
    initial_profile: String,
    profile: String,
    profiles: Vec<(String, String)>,
    reason: Entity<Note>,
    checked: bool,
    _changes: Vec<Subscription>,
    actions_anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl ConstraintDraft
{
    /// @brief 검사 경로로 진입하면 해당 한계에 초점을 두고 기존 수치와 입력 방식을 유지한다.
    pub(super) fn new(fields: &Value, index: Option<usize>, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let limits = std::array::from_fn(|index| LimitDraft::new(fields, BOARD_LIMITS[index],
            120 + index as isize * 5, &scroll, window, cx));
        let profile = field(fields, MANUFACTURING).as_str().unwrap_or_default().to_owned();
        let profiles = project_choices(fields, MANUFACTURING).map(|(id, name)| (id.to_owned(), name.to_owned())).collect();
        let reason = cx.new(|cx| Note::new("target-rule-draft-reason", "변경 사유", cx).with_tab_index(170));
        let actions_anchor = ScrollAnchor::for_handle(scroll);
        let scroll_focus = scroll_focus(&reason.read(cx).focus.clone(), &actions_anchor, window, cx);
        if let Some(limit) = index.and_then(|index| limits.get(index))
        {
            limit.focus_value(window, cx);
        }
        else
        {
            limits[0].focus(window, cx);
        }
        let changes = Self::observe_inputs(&limits, &reason, cx);
        Self
        {
            command: Uuid::new_v4(),
            from_check: index.is_some(),
            limits,
            initial_profile: profile.clone(),
            profile,
            profiles,
            reason,
            checked: false,
            _changes: changes,
            actions_anchor,
            _scroll_focus: scroll_focus,
        }
    }

    pub(super) fn render(&self, context: Div, error: Option<&str>, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let command = self.command;
        let limits = div().flex().flex_wrap().gap_2().children(self.limits.iter().enumerate().map(|(index, limit)|
        {
            limit.render(BOARD_LIMITS[index], 120 + index as isize * 5,
                move |view, mode, window, cx| view.set_constraint_mode(command, index, mode, window, cx), cx)
                .when_some(self.limit_alert(index, cx), |card, alert| card.border_color(rgb(0x942b1b)).child(alert))
        }));
        let manufacturing = div().id("target-rule-draft-profiles").accessibility_id("target-rule-draft-profiles")
            .role(Role::Group).aria_label("연결 제조 규칙").flex().flex_wrap().gap_2()
            .children(self.profiles.iter().enumerate().map(|(index, (id, name))| {
                let selected = *id == self.profile;
                let caption = choice_caption(name, selected);
                named_control(format!("target-rule-draft-profile-{index}"), caption.clone(), 150)
                    .aria_label(format!("제조 규칙 {caption}")).aria_selected(selected)
                    .when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_constraint_manufacturing(command, index, cx)))
            }));
        // 취소 후 같은 목표를 다시 열어도 이전 편집의 접근성 요청은 만료한다.
        div().id(format!("board-constraint-{command}")).w_full().flex().flex_col().gap_2()
            .child(section_title("기판 한계와 제조 규칙 편집"))
            .child(context)
            .child(limits).child(section_title("연결 제조 규칙")).child(manufacturing)
            .child(div().id("target-rule-draft-actions").anchor_scroll(Some(self.actions_anchor.clone())).flex().flex_col().gap_2()
                .child(self.reason.clone())
                .when_some(self.reason_alert(cx), |panel, alert| panel.child(alert))
                .when_some(error, |panel, error| panel.child(div().id("target-rule-draft-error")
                    .accessibility_id("target-rule-draft-error").role(Role::Alert)
                    .aria_label(error.to_owned()).child(crate::workspace::input_review::input_detail(error).to_owned())))
                .child(div().flex().gap_2()
                    .child(control("target-rule-draft-apply", "목표 제약 적용", 171)
                        .on_click(cx.listener(move |view, _, window, cx| view.apply_target_constraints(command, window, cx))))
                    .child(control("target-rule-draft-cancel", "취소", 172)
                        .on_click(cx.listener(move |view, _, window, cx| view.cancel_target_constraint_edit(command, window, cx))))))
    }

    pub(super) fn set_mode(&mut self, index: usize, mode: LimitMode, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.limits[index].set_mode(mode, window, cx);
    }

    pub(super) fn set_manufacturing(&mut self, index: usize)
    {
        self.profile = self.profiles[index].0.clone();
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let mut values = Map::new();
        for (key, limit) in BOARD_LIMITS.into_iter().zip(&self.limits)
        {
            limit.write_changes(key, &mut values, cx)?;
        }
        if self.profile != self.initial_profile
        {
            values.insert(MANUFACTURING.to_owned(), json!(self.profile));
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("변경한 기판 제약 입력이 없습니다."));
        }
        let reason = self.reason.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("변경 사유의 입력 조합을 마치십시오."))?.to_owned();
        Ok((Value::Object(values), reason))
    }
}

#[cfg(test)]
mod tests
{
    use super::{LimitMode, choice_caption};

    /// @brief 한계의 세 가지 방식과 제조 규칙 모두 선택이 바뀔 때 원래 이름을 보존한다.
    #[test]
    fn selection_marker_is_exclusive_to_current_board_choice()
    {
        for name in [LimitMode::Value.label(), LimitMode::Missing.label(), LimitMode::NotApplicable.label(), "독립 제조 규칙"]
        {
            assert_eq!(choice_caption(name, true), format!("{name} · 선택됨"));
            assert_eq!(choice_caption(name, false), name);
        }
    }
}
