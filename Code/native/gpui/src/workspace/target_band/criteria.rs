//! @brief 저장 목표의 성능 지표, 조건과 평가 상태를 Rust 원본에서 조회한다.

use super::{BandDraft, TargetBandView, Workspace, field, label, named_control, rows, source_status, text};
use crate::{note::Note, workspace::{scroll_focus, scroll_focus_if}};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

pub(super) const METRICS: [(&str, &str); 4] = [
    ("s11_db", "S11"),
    ("radiation_efficiency", "방사 효율"),
    ("total_efficiency", "전체 효율"),
    ("fractional_bandwidth", "비대역폭"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode
{
    Absent,
    Missing,
    Value,
}

impl Mode
{
    fn key(self) -> &'static str
    {
        match self
        {
            Self::Absent => "absent",
            Self::Missing => "missing",
            Self::Value => "value",
        }
    }

    fn label(self) -> &'static str
    {
        match self
        {
            Self::Absent => "지정 안 함",
            Self::Missing => "미정",
            Self::Value => "직접 입력",
        }
    }

    fn load(value: &str) -> Self
    {
        match value
        {
            "missing" => Self::Missing,
            "value" => Self::Value,
            _ => Self::Absent,
        }
    }
}

impl TargetBandView
{
    pub(super) fn render_criteria(&self, report: &Value, fields: &Value) -> Div
    {
        let status = &report["input_status"];
        let evaluation = match status["evaluation_status"].as_str()
        {
            Some("not_evaluated") => "성능 평가 · 미평가",
            _ => "성능 평가 상태 · 미정",
        };
        let metrics = div().id("target-criteria-metrics").accessibility_id("target-criteria-metrics")
            .role(Role::Group).aria_label("저장된 성능 기준").flex().flex_wrap().gap_2()
            .children(METRICS.into_iter().map(|(metric, title)| {
                let prefix = format!("criteria.{metric}");
                let mode = Mode::load(text(field(fields, &format!("{prefix}.mode"))));
                let unit = text(field(fields, &format!("{prefix}.unit")));
                let operator = text(field(fields, &format!("{prefix}.operator")));
                let limit = text(field(fields, &format!("{prefix}.value")));
                let input = mode.label();
                let metric_status = match status["metrics"][metric].as_str()
                {
                    Some("not_evaluated") => "미평가",
                    Some("missing_target") => "한계 미입력",
                    _ => "미정",
                };
                let unit_label = if unit == "1" { "비율".to_owned() } else { format!("단위 {unit}") };
                let limit_status = (mode == Mode::Value).then(|| {
                    let value = if unit == "1" { limit.to_owned() } else { format!("{limit} {unit}") };
                    format!("한계 {value} · {}", source_status(text(field(fields, &format!("{prefix}.status")))))
                });
                let sources = rows(field(fields, &format!("{prefix}.source_refs")));
                div().id(format!("target-criteria-{metric}")).accessibility_id(format!("target-criteria-{metric}"))
                    .role(Role::Group).aria_label(title).flex_1().min_w(px(240.)).flex().flex_col().gap_1()
                    .p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("target-criteria-{metric}-name"), title.to_owned()))
                    .child(label(format!("target-criteria-{metric}-mode"), format!("{input} · 조건 {operator} · {unit_label}")))
                    .when_some(limit_status, |card, limit| card.child(label(format!("target-criteria-{metric}-limit"), limit)))
                    .child(label(format!("target-criteria-{metric}-evaluation"), format!("평가 · {metric_status}")))
                    .children(sources.iter().enumerate().filter_map(|(index, source)| {
                        Some(label(format!("target-criteria-{metric}-source-{index}"), source.as_str()?.to_owned()))
                    }))
            }));
        let missing = rows(&status["missing_conditions"]).iter().filter_map(|condition| match condition.as_str()
        {
            Some("port_id") => Some("평가 포트"),
            Some("reference_impedance") => Some("기준 임피던스"),
            Some("reference_plane") => Some("기준면"),
            Some("band.reference") => Some("기준 주파수"),
            _ => None,
        }).collect::<Vec<_>>();
        div().w_full().flex().flex_col().gap_2()
            .child(label("target-criteria-evaluation", evaluation.to_owned()))
            .when(!missing.is_empty(), |panel| panel.child(label("target-criteria-missing", format!("미정 조건 · {}", missing.join(" · ")))))
            .child(metrics)
    }
}

struct CriterionDraft
{
    mode: Mode,
    initial_mode: Mode,
    initial_value: String,
    operator: String,
    unit: String,
    input: Entity<Note>,
    choices: [FocusHandle; 3],
    anchor: ScrollAnchor,
    _scroll_focus: [Subscription; 4],
}

pub(super) struct CriteriaDraft
{
    metrics: [CriterionDraft; METRICS.len()],
    pub(super) actions_anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl CriteriaDraft
{
    /// @brief 첫 번째 바뀐 기준의 직접 값 또는 현재 상태 선택으로 돌아간다.
    pub(super) fn review_focus(&self, cx: &Context<Workspace>) -> FocusHandle
    {
        let draft = self.metrics.iter().find(|draft| draft.mode != draft.initial_mode || draft.input.read(cx).value() != draft.initial_value)
            .unwrap_or(&self.metrics[0]);
        match draft.mode
        {
            Mode::Absent => draft.choices[0].clone(),
            Mode::Missing => draft.choices[1].clone(),
            Mode::Value => draft.input.read(cx).focus.clone(),
        }
    }

    pub(super) fn new(fields: &Value, reason: &FocusHandle, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let metrics = std::array::from_fn(|index| {
            let (metric, title) = METRICS[index];
            let prefix = format!("criteria.{metric}");
            let initial_value = field(fields, &format!("{prefix}.value")).as_str().unwrap_or_default().to_owned();
            let mode = Mode::load(text(field(fields, &format!("{prefix}.mode"))));
            let operator = text(field(fields, &format!("{prefix}.operator"))).to_owned();
            let unit = text(field(fields, &format!("{prefix}.unit"))).to_owned();
            let base = 120 + index as isize * 5;
            let input = cx.new(|cx| Note::new(format!("target-criteria-input-{metric}"), format!("{title} 한계"), cx)
                .with_tab_index(base + 3).with_value(initial_value.clone()));
            let choices = std::array::from_fn(|choice| cx.focus_handle().tab_index(base + choice as isize).tab_stop(true));
            let anchor = ScrollAnchor::for_handle(scroll.clone());
            let input_focus = input.read(cx).focus.clone();
            let scroll_focus = std::array::from_fn(|choice| {
                if let Some(choice) = choices.get(choice)
                {
                    // @brief 포인터 누름과 뗌 사이에는 라디오 버튼의 위치를 유지한다.
                    scroll_focus_if(choice, &anchor, Window::last_input_was_keyboard, window, cx)
                }
                else
                {
                    scroll_focus(&input_focus, &anchor, window, cx)
                }
            });
            CriterionDraft { mode, initial_mode: mode, initial_value, operator, unit, input, choices, anchor, _scroll_focus: scroll_focus }
        });
        let actions_anchor = ScrollAnchor::for_handle(scroll);
        let scroll_focus = scroll_focus(reason, &actions_anchor, window, cx);
        metrics[0].choices[0].focus(window, cx);
        Self { metrics, actions_anchor, _scroll_focus: scroll_focus }
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().flex().flex_wrap().gap_2().children(self.metrics.iter().enumerate().map(|(index, draft)| {
            let (metric, title) = METRICS[index];
            let condition = if draft.unit == "1" { "비율".to_owned() } else { draft.unit.clone() };
            let modes = div().flex().flex_wrap().gap_1().children([Mode::Absent, Mode::Missing, Mode::Value]
                .into_iter().enumerate().map(|(position, mode)| {
                    let selected = draft.mode == mode;
                    named_control(format!("target-criteria-mode-{metric}-{}", mode.key()), mode.label(),
                        120 + index as isize * 5 + position as isize)
                        .track_focus(&draft.choices[position]).role(Role::RadioButton)
                        .aria_label(format!("{title} {}", mode.label())).aria_selected(selected)
                        .aria_toggled(if selected { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                        .when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, window, cx| view.set_criterion_mode(index, mode, window, cx)))
                }));
            div().id(format!("target-criteria-draft-{metric}")).anchor_scroll(Some(draft.anchor.clone()))
                .accessibility_id(format!("target-criteria-draft-{metric}")).role(Role::Group)
                .aria_label(title).flex_1().min_w(px(360.)).flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(label(format!("target-criteria-draft-{metric}-condition"), format!("{title} · {} · {condition}", draft.operator)))
                .child(modes).when(draft.mode == Mode::Value, |card| card.child(draft.input.clone()))
        }))
    }

    /// @brief 바뀐 기준과 직접 입력 방식의 한계만 검증 요청에 포함한다.
    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<Map<String, Value>>
    {
        let mut changed = Map::new();
        for (index, draft) in self.metrics.iter().enumerate()
        {
            let prefix = format!("criteria.{}", METRICS[index].0);
            if draft.mode != draft.initial_mode
            {
                changed.insert(format!("{prefix}.mode"), json!(draft.mode.key()));
            }
            if draft.mode == Mode::Value
            {
                let value = draft.input.read(cx).committed_value().map(str::trim)
                    .ok_or(Error::Schema("입력 조합을 마친 뒤 성능 기준을 적용하십시오."))?;
                if value != draft.initial_value
                {
                    changed.insert(format!("{prefix}.value"), json!(value));
                }
            }
        }
        Ok(changed)
    }
}

impl Workspace
{
    fn set_criterion_mode(&mut self, index: usize, mode: Mode, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(criteria) = band.draft.as_mut().and_then(BandDraft::criteria_mut)
            {
                let draft = &mut criteria.metrics[index];
                draft.mode = mode;
                band.edit_error = None;
                if mode == Mode::Value
                {
                    draft.input.read(cx).focus.clone().focus(window, cx);
                }
                cx.notify();
            }
        }
    }
}
