//! @brief 저장 목표의 성능 지표, 조건과 평가 상태를 Rust 원본에서 조회한다.

use super::{BandDraft, TargetBandView, Workspace, field, label, rows, text};
use crate::{note::Note, workspace::{scroll_focus, scroll_focus_if}};
use gpui::{Context, Div, Entity, FocusHandle, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

mod editor;
mod feedback;
mod navigation;
mod table;

pub(super) const METRICS: [(&str, &str); 4] = [
    ("s11_db", "S11"),
    ("radiation_efficiency", "방사 효율"),
    ("total_efficiency", "전체 효율"),
    ("fractional_bandwidth", "비대역폭"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        let metrics = table::metric_table(status, fields);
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
    _watch: Subscription,
}

pub(super) struct CriteriaDraft
{
    target_name: String,
    metrics: [CriterionDraft; METRICS.len()],
    rejected_metric: Option<usize>,
    checked: bool,
    pub(super) actions_anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl CriteriaDraft
{
    /// @brief 코어가 거부한 지표의 현재 한계 또는 지정 방식으로 돌아간다.
    pub(super) fn diagnostic_focus(&mut self, path: &str, cx: &Context<Workspace>) -> Option<FocusHandle>
    {
        self.rejected_metric = None;
        let (metric, key) = path.strip_prefix("criteria.")?.split_once('.')?;
        let index = METRICS.iter().position(|(name, _)| *name == metric)?;
        self.rejected_metric = Some(index);
        let draft = &self.metrics[index];
        match draft.mode
        {
            Mode::Value if key != "mode" => Some(draft.input.read(cx).focus.clone()),
            mode => Some(draft.choices[mode.index()].clone()),
        }
    }

    /// @brief 남아 있는 오류가 있으면 해당 수치로, 없으면 처음 바꾼 한계나 지정 방식으로 돌아간다.
    pub(super) fn review_focus(&self, cx: &Context<Workspace>) -> FocusHandle
    {
        if let Some(focus) = self.invalid_focus(cx)
        {
            return focus;
        }
        let draft = self.metrics.iter().find(|draft|
        {
            draft.mode != draft.initial_mode || (draft.mode == Mode::Value && draft.input.read(cx).value().trim() != draft.initial_value)
        }).unwrap_or(&self.metrics[0]);
        match draft.mode
        {
            Mode::Value => draft.input.read(cx).focus.clone(),
            mode => draft.choices[mode.index()].clone(),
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
            let choices = std::array::from_fn(|choice|
            {
                cx.focus_handle().tab_index(base + choice as isize).tab_stop(choice == mode.index())
            });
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
            let watch = cx.observe(&input, |_, _, cx| cx.notify());
            CriterionDraft
            {
                mode, initial_mode: mode, initial_value, operator, unit, input, choices, anchor,
                _scroll_focus: scroll_focus, _watch: watch,
            }
        });
        let actions_anchor = ScrollAnchor::for_handle(scroll);
        let scroll_focus = scroll_focus(reason, &actions_anchor, window, cx);
        metrics[0].choices[metrics[0].mode.index()].focus(window, cx);
        Self
        {
            target_name: text(field(fields, "name")).to_owned(),
            metrics,
            rejected_metric: None,
            checked: false,
            actions_anchor,
            _scroll_focus: scroll_focus,
        }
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
