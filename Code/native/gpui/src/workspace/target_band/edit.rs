//! @brief 저장 목표의 주파수 초안에서 달라진 값과 단위만 Rust 편집에 보낸다.

use super::{FREQUENCIES, Workspace, conditions::ConditionsDraft, criteria::CriteriaDraft, field, observation::ObservationDraft, rows, samples::SampleDraft, text, uuid};
use crate::{note::Note, workspace::{control, label, scroll_focus, section_title}};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

pub(super) mod diagnostics;
mod frequency;
mod review;

const UNITS: [(&str, f64); 4] = [("Hz", 1.0), ("kHz", 1e3), ("MHz", 1e6), ("GHz", 1e9)];

struct QuantityDraft
{
    initial: String,
    original_unit: String,
    unchanged_value: String,
    unit: String,
    input: Entity<Note>,
    anchor: ScrollAnchor,
    _scroll_focus: Subscription,
}

impl QuantityDraft
{
    /// @brief 수치 편집 전에는 새 표시 단위로 환산하고 변경 요청에는 단위만 기록한다.
    fn select_unit(&mut self, display: (&str, f64), cx: &mut Context<Workspace>) -> Result<()>
    {
        let entered = self.input.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("입력 조합을 마친 뒤 표시 단위를 선택하십시오."))?;
        let (displayed, replace) = frequency::change_display(
            &self.initial, &self.original_unit, &self.unchanged_value, entered, display,
        )?;
        if replace
        {
            self.input.update(cx, |input, cx| input.replace_value(&displayed, cx));
        }
        self.unchanged_value = displayed;
        self.unit = display.0.to_owned();
        Ok(())
    }
}

pub(super) enum BandEdit
{
    Frequencies,
    Samples,
    Criteria,
    Conditions,
    Observation,
    Rename,
    Remove,
}

enum BandFields
{
    Frequencies([QuantityDraft; 3]),
    Samples(SampleDraft),
    Criteria(CriteriaDraft),
    Conditions(ConditionsDraft),
    Observation(ObservationDraft),
    Rename(Entity<Note>),
    Remove(String),
    NewTarget
    {
        name: Entity<Note>,
        frequencies: [QuantityDraft; 3],
        samples: SampleDraft,
        sources: Vec<String>,
        anchors: [ScrollAnchor; 2],
        _scroll_focus: [Subscription; 2],
    },
}

pub(super) struct BandDraft
{
    target: Option<Uuid>,
    preset: Option<String>,
    expected: Uuid,
    request: Uuid,
    fields: BandFields,
    return_focus: FocusHandle,
    reason: Entity<Note>,
    pub(super) rejected: Option<FocusHandle>,
    reason_scroll: Option<(ScrollAnchor, Subscription)>,
}

impl BandDraft
{
    /// @brief 작은 창에서 줄이 바뀌어도 오류가 난 주파수의 값과 단위로 함께 돌아간다.
    fn quantities(fields: &Value, scroll: &gpui::ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> [QuantityDraft; 3]
    {
        std::array::from_fn(|index| {
            let (key, title) = FREQUENCIES[index];
            let initial = field(fields, &format!("{key}.value")).as_str().unwrap_or_default().to_owned();
            let unit = text(field(fields, &format!("{key}.unit"))).to_owned();
            let input = cx.new(|cx| Note::new(format!("target-draft-{key}"), title, cx)
                .with_tab_index(110 + (index as isize * 5)).with_value(initial.clone()));
            let anchor = ScrollAnchor::for_handle(scroll.clone());
            let subscription = scroll_focus(&input.read(cx).focus.clone(), &anchor, window, cx);
            QuantityDraft
            {
                unchanged_value: initial.clone(), initial, original_unit: unit.clone(), unit,
                input, anchor, _scroll_focus: subscription,
            }
        })
    }

    pub(super) fn new_target(
        report: &Value, preset: Option<&str>, expected: Uuid, return_focus: FocusHandle,
        scroll: gpui::ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Self
    {
        let fields = &report["selection"]["fields"];
        let maximum = report["limits"]["max_samples_per_target"].as_u64().unwrap_or_default() as usize;
        let original_name = field(fields, "name").as_str().unwrap_or_default().to_owned();
        let name = cx.new(|cx| Note::new("target-draft-name", "목표 이름", cx).with_tab_index(109).with_value(original_name));
        name.read(cx).focus.clone().focus(window, cx);
        let sources = rows(field(fields, "source_refs")).iter().filter_map(|value| value.as_str().map(str::to_owned)).collect();
        let frequencies = Self::quantities(fields, &scroll, window, cx);
        let samples = SampleDraft::new(fields, maximum, scroll.clone(), window, cx);
        let reason = cx.new(|cx| Note::new("target-draft-reason", "변경 사유", cx).with_tab_index(170));
        let anchors = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        let scroll_focus = [
            scroll_focus(samples.first_choice(), &anchors[0], window, cx),
            scroll_focus(&reason.read(cx).focus.clone(), &anchors[1], window, cx),
        ];
        let fields = BandFields::NewTarget { name, frequencies, samples, sources, anchors, _scroll_focus: scroll_focus };
        Self { target: None, preset: preset.map(str::to_owned), expected, request: Uuid::new_v4(), fields, return_focus, reason, reason_scroll: None, rejected: None }
    }

    pub(super) fn samples_mut(&mut self) -> Option<&mut SampleDraft>
    {
        match &mut self.fields
        {
            BandFields::Samples(samples) | BandFields::NewTarget { samples, .. } => Some(samples),
            BandFields::Frequencies(_) | BandFields::Criteria(_) | BandFields::Conditions(_) | BandFields::Observation(_) | BandFields::Rename(_) | BandFields::Remove(_) => None,
        }
    }

    /// @brief 제약만 바뀐 뒤에도 같은 저장 목표에 대한 입력 초안을 이어 간다.
    pub(super) fn rebase_after_constraints(&mut self, previous: Uuid, saved: Uuid, target: Uuid)
    {
        if self.expected == previous && self.target == Some(target)
        {
            self.expected = saved;
        }
    }

    pub(super) fn observation_mut(&mut self) -> Option<&mut ObservationDraft>
    {
        if let BandFields::Observation(observation) = &mut self.fields
        {
            return Some(observation);
        }
        None
    }

    pub(super) fn conditions_mut(&mut self) -> Option<&mut ConditionsDraft>
    {
        if let BandFields::Conditions(conditions) = &mut self.fields
        {
            return Some(conditions);
        }
        None
    }

    pub(super) fn criteria_mut(&mut self) -> Option<&mut CriteriaDraft>
    {
        if let BandFields::Criteria(criteria) = &mut self.fields
        {
            return Some(criteria);
        }
        None
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let mut alert = diagnostics::DraftAlert { rejected: self.rejected.as_ref(), banner: error.map(diagnostics::alert) };
        let fields = match &self.fields
        {
            BandFields::Frequencies(frequencies) => Self::render_quantities(frequencies, &mut alert, cx),
            BandFields::Samples(samples) => samples.render(&mut alert, cx),
            BandFields::Criteria(criteria) => criteria.render(error.is_some(), cx),
            BandFields::Conditions(conditions) => conditions.render(cx),
            BandFields::Observation(observation) => observation.render(cx),
            BandFields::Rename(name) => div().flex().flex_col().gap_2()
                .child(section_title("목표 이름 변경")).child(name.clone()),
            BandFields::Remove(name) => div().flex().flex_col().gap_2()
                .child(section_title("삭제할 저장 목표"))
                .child(label("target-removal-name", name.clone()))
                .when_some(self.target, |panel, id| panel.child(label("target-removal-id", id.to_string())))
                .child(label("target-removal-impact", "새 개정에서 이 목표를 삭제합니다. 이전 개정과 과거 결과는 유지됩니다.".to_owned())
                    .border_l_2().border_color(rgb(0x91251e)).bg(rgb(0xffefed)).text_color(rgb(0x91251e)).p_2()),
            BandFields::NewTarget { name, frequencies, samples, sources, anchors, .. } =>
            {
                div().w_full().flex().flex_col().gap_2().child(name.clone())
                    .when(!sources.is_empty(), |panel| panel.child(section_title("프리셋 출처"))
                        .children(sources.iter().enumerate().map(|(index, value)|
                            label(format!("target-new-source-{index}"), value.clone()))))
                    .child(Self::render_quantities(frequencies, &mut alert, cx).id("target-new-quantities"))
                    .child(samples.render(&mut alert, cx).id("target-new-samples").anchor_scroll(Some(anchors[0].clone())))
            }
        };
        let action = match &self.fields
        {
            BandFields::Criteria(_) => "성능 기준 적용",
            BandFields::Conditions(_) => "평가 조건 적용",
            BandFields::Observation(_) => "방사 관측 적용",
            BandFields::Rename(_) => "이름 변경 적용",
            BandFields::Remove(_) => "목표 삭제 적용",
            BandFields::NewTarget { .. } => "새 목표 적용",
            _ => "대역 변경 적용",
        };
        let anchor = match &self.fields
        {
            BandFields::NewTarget { anchors, .. } => Some(anchors[1].clone()),
            BandFields::Criteria(criteria) => Some(criteria.actions_anchor.clone()),
            BandFields::Conditions(conditions) => Some(conditions.actions_anchor.clone()),
            BandFields::Observation(observation) => Some(observation.actions_anchor.clone()),
            _ => self.reason_scroll.as_ref().map(|(anchor, _)| anchor.clone()),
        };
        let actions = div().id("target-band-draft-actions").anchor_scroll(anchor).flex().flex_col().gap_2()
            .child(self.reason.clone())
            .children(alert.banner)
            .child(div().flex().gap_2()
                .child(control("target-draft-apply", action, 171)
                    .on_click(cx.listener(|view, _, window, cx|
                    {
                        let _ = view.apply_target_band_edit(window, cx);
                    })))
                .child(control("target-draft-cancel", "취소", 172)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_target_band_edit(window, cx)))));
        div().w_full().flex().flex_col().gap_2().child(fields).child(actions)
    }

    fn render_quantities(
        frequencies: &[QuantityDraft; 3], alert: &mut diagnostics::DraftAlert<'_>, cx: &mut Context<Workspace>,
    ) -> Div
    {
        div().w_full().flex().flex_col().gap_2().child(section_title("주파수 초안"))
            .child(div().flex().flex_wrap().gap_2().children(frequencies.iter().enumerate().map(|(index, draft)| {
                let (key, title) = FREQUENCIES[index];
                div().id(format!("target-draft-group-{key}")).role(Role::Group).aria_label(title)
                    .anchor_scroll(Some(draft.anchor.clone()))
                    .flex_1().min_w(px(220.)).flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(draft.input.clone())
                    .children(alert.take_for(&draft.input.read(cx).focus))
                    .child(div().flex().flex_wrap().gap_1().children(UNITS.into_iter().enumerate().map(|(position, display)| {
                        let unit = display.0;
                        let active = draft.unit == unit;
                        let caption = if active
                        {
                            format!("✓ {unit}")
                        }
                        else
                        {
                            unit.to_owned()
                        };
                        super::named_control(format!("target-draft-{key}-{unit}"), caption,
                            111 + (index as isize * 5) + position as isize)
                            .px_1().aria_label(format!("{title} 단위 {unit}")).aria_selected(active)
                            .when(active, |button| button.aria_label(format!("{title} 단위 {unit} · 선택됨"))
                                .border_color(rgb(0x1464ce)).bg(rgb(0xdceaf8)))
                            .on_click(cx.listener(move |view, _, _, cx| view.set_target_unit(index, display, cx)))
                    })))
                    .when(!draft.initial.is_empty() && draft.unit != draft.original_unit, |row|
                    {
                        row.child(label(format!("target-draft-{key}-converted"), format!("기존 {} {} = {} {}",
                            draft.initial, draft.original_unit, draft.unchanged_value, draft.unit)))
                    })
            })))
            .child(label("target-band-draft-hint", "숫자를 바꾸면 선택한 단위로 적용합니다. 단위만 바꾸면 현재 물리량을 유지합니다.".to_owned()))
    }

    fn quantity_changes(frequencies: &[QuantityDraft; 3], cx: &Context<Workspace>) -> Result<Map<String, Value>>
    {
        let mut values = Map::new();
        for (index, draft) in frequencies.iter().enumerate()
        {
            let key = FREQUENCIES[index].0;
            let entered = draft.input.read(cx).committed_value().map(str::trim)
                .ok_or(Error::Schema("한글 조합을 마친 뒤 대역을 적용하십시오."))?;
            if entered != draft.unchanged_value
            {
                write_quantity_value(&mut values, key, &draft.initial, entered);
            }
            if draft.unit != draft.original_unit
            {
                values.insert(format!("{key}.unit"), json!(draft.unit));
            }
        }
        Ok(values)
    }

    fn entered_name(name: &Entity<Note>, cx: &Context<Workspace>) -> Result<Value>
    {
        let name = name.read(cx).committed_value().map(str::trim)
            .filter(|name| !name.is_empty()).ok_or(Error::Schema("목표 이름을 입력하십시오."))?;
        Ok(json!(name))
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let values = match &self.fields
        {
            BandFields::Frequencies(frequencies) => Self::quantity_changes(frequencies, cx)?,
            BandFields::Samples(samples) => samples.changes(cx)?,
            BandFields::Criteria(criteria) => criteria.changes(cx)?,
            BandFields::Conditions(conditions) => conditions.changes(cx)?,
            BandFields::Observation(observation) => observation.changes(cx)?,
            BandFields::Rename(name) => Map::from_iter([("name".to_owned(), Self::entered_name(name, cx)?)]),
            BandFields::Remove(_) => Map::new(),
            BandFields::NewTarget { name, frequencies, samples, .. } =>
            {
                let mut combined = Self::quantity_changes(frequencies, cx)?;
                combined.extend(samples.changes(cx)?);
                combined.insert("name".to_owned(), Self::entered_name(name, cx)?);
                combined
            }
        };
        let reason = self.reason.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("변경 사유의 한글 조합을 마치십시오."))?.to_owned();
        Ok((Value::Object(values), reason))
    }

    /// @brief 삭제 편집을 열었을 때 보관한 이름과 목표 식별자를 확인창에 전달한다.
    pub(super) fn removal_target(&self) -> Option<String>
    {
        review::removal_label(&self.fields, self.target)
    }

    /// @brief 계속 편집할 때 변경한 주파수나 삭제 사유 등 해당 초안의 입력란으로 돌아간다.
    pub(super) fn review_focus(&self, reason_only: bool, cx: &Context<Workspace>) -> FocusHandle
    {
        if reason_only || self.reason.read(cx).committed_value().is_none()
        {
            return self.reason.read(cx).focus.clone();
        }
        match &self.fields
        {
            BandFields::Rename(name) => name.read(cx).focus.clone(),
            BandFields::NewTarget { name, frequencies, .. } =>
            {
                let name = name.read(cx);
                if name.committed_value().is_none_or(|value| value.trim().is_empty())
                {
                    return name.focus.clone();
                }
                review::frequency_focus(frequencies, cx).unwrap_or_else(|| name.focus.clone())
            }
            BandFields::Frequencies(rows) =>
            {
                let reason = self.reason.read(cx);
                review::frequency_focus(rows, cx).unwrap_or_else(||
                {
                    if reason.value().trim().is_empty()
                    {
                        rows[0].input.read(cx).focus.clone()
                    }
                    else
                    {
                        reason.focus.clone()
                    }
                })
            }
            BandFields::Samples(samples) => samples.review_focus(cx),
            BandFields::Criteria(criteria) => criteria.review_focus(cx),
            BandFields::Conditions(_) | BandFields::Observation(_) | BandFields::Remove(_) => self.reason.read(cx).focus.clone(),
        }
    }

    /// @brief 기존 목표의 값만 비교 기준으로 사용한다.
    pub(super) fn compares_saved_target(&self) -> bool
    {
        self.target.is_some()
    }
}

/// @brief 바뀐 수량의 값 또는 미정 상태를 Rust 편집 필드로 만든다.
pub(super) fn write_quantity_value(values: &mut Map<String, Value>, key: &str, original: &str, entered: &str)
{
    if entered.is_empty()
    {
        values.insert(format!("{key}.mode"), json!("missing"));
    }
    else
    {
        if original.is_empty()
        {
            values.insert(format!("{key}.mode"), json!("value"));
        }
        values.insert(format!("{key}.value"), json!(entered));
    }
}

impl Workspace
{
    pub(super) fn begin_target_band_edit(&mut self, edit: BandEdit, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(band) = &mut self.target_band else
        {
            return;
        };
        if self.project.head() != band.revision
        {
            band.edit_error = Some("현재 편집 개정이 저장본과 다릅니다. 변경을 저장하거나 복구에서 검토하십시오.".to_owned());
            cx.notify();
            return;
        }
        let (Some(target), Ok(report)) = (band.selected(), &band.report) else
        {
            return;
        };
        let fields = &report["selection"]["fields"];
        let reason = cx.new(|cx| Note::new("target-draft-reason", "변경 사유", cx).with_tab_index(170));
        let (fields, return_focus) = match edit
        {
            BandEdit::Frequencies =>
            {
                let frequencies = BandDraft::quantities(fields, &self.scroll, window, cx);
                frequencies[0].input.read(cx).focus.clone().focus(window, cx);
                (BandFields::Frequencies(frequencies), band.edit_focus.clone())
            }
            BandEdit::Samples =>
            {
                let maximum = report["limits"]["max_samples_per_target"].as_u64().unwrap_or_default() as usize;
                let samples = SampleDraft::new(fields, maximum, self.scroll.clone(), window, cx);
                samples.focus(window, cx);
                let button = band.samples_focus.clone();
                band.samples_reveal.get_or_insert_with(|| crate::workspace::FocusTarget::for_input(button.clone(), window, cx));
                (BandFields::Samples(samples), button)
            }
            BandEdit::Criteria =>
            {
                let focus = reason.read(cx).focus.clone();
                let criteria = CriteriaDraft::new(fields, &focus, self.scroll.clone(), window, cx);
                // 좁은 창에서는 저장 목표 목록 아래로 내려간 복귀 단추를 새 배치에서 드러낸다.
                let button = band.criteria_focus.clone();
                band.criteria_reveal.get_or_insert_with(|| crate::workspace::FocusTarget::for_input(button.clone(), window, cx));
                (BandFields::Criteria(criteria), button)
            }
            BandEdit::Conditions =>
            {
                let focus = reason.read(cx).focus.clone();
                let conditions = ConditionsDraft::new(fields, &focus, self.scroll.clone(), window, cx);
                (BandFields::Conditions(conditions), band.conditions_focus.clone())
            }
            BandEdit::Observation =>
            {
                let focus = reason.read(cx).focus.clone();
                let observation = ObservationDraft::new(fields, &focus, self.scroll.clone(), window, cx);
                (BandFields::Observation(observation), band.observation_focus.clone())
            }
            BandEdit::Rename =>
            {
                let original = text(field(fields, "name")).to_owned();
                let name = cx.new(|cx| Note::new("target-draft-name", "목표 이름", cx).with_tab_index(109).with_value(original));
                name.read(cx).focus.clone().focus(window, cx);
                (BandFields::Rename(name), band.rename_focus.clone())
            }
            BandEdit::Remove =>
            {
                reason.read(cx).focus.clone().focus(window, cx);
                (BandFields::Remove(text(field(fields, "name")).to_owned()), band.remove_focus.clone())
            }
        };
        self.scroll.set_offset(Default::default());
        let reason_scroll = match &fields
        {
            BandFields::NewTarget { .. } | BandFields::Criteria(_) | BandFields::Conditions(_) | BandFields::Observation(_) => None,
            _ =>
            {
                let anchor = ScrollAnchor::for_handle(self.scroll.clone());
                let subscription = scroll_focus(&reason.read(cx).focus.clone(), &anchor, window, cx);
                Some((anchor, subscription))
            }
        };
        band.draft = Some(BandDraft
        {
            target: Some(target), preset: None, expected: band.revision, request: Uuid::new_v4(), fields, return_focus, reason, reason_scroll, rejected: None,
        });
        band.edit_error = None;
        cx.notify();
    }

    fn set_target_unit(&mut self, index: usize, display: (&str, f64), cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(draft) = &mut band.draft
            {
                match &mut draft.fields
                {
                    BandFields::Frequencies(frequencies) | BandFields::NewTarget { frequencies, .. } =>
                    {
                        let field = &mut frequencies[index];
                        let same_unit = field.unit == display.0;
                        if let Err(error) = field.select_unit(display, cx)
                        {
                            draft.rejected = Some(field.input.read(cx).focus.clone());
                            band.edit_error = Some(error.to_string());
                        }
                        else if !same_unit && draft.rejected.as_ref() == Some(&field.input.read(cx).focus)
                        {
                            draft.rejected = None;
                            band.edit_error = None;
                        }
                        cx.notify();
                    }
                    BandFields::Samples(_) | BandFields::Criteria(_) | BandFields::Conditions(_) | BandFields::Observation(_) | BandFields::Rename(_) | BandFields::Remove(_) => {}
                }
            }
        }
    }

    /// @brief 확인창에서 편집으로 돌아갈 때 사용할 오류 입력란의 초점을 반환한다.
    pub(super) fn apply_target_band_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<FocusHandle>
    {
        let change = self.band_review(cx).map(|review| review.details);
        let Some(band) = &mut self.target_band else
        {
            return None;
        };
        let Some(draft) = band.draft.as_mut() else
        {
            return None;
        };
        let changes = draft.changes(cx);
        if changes.is_ok() && let Some(focus) = draft.criteria_mut().and_then(|criteria| criteria.check_limits(cx))
        {
            draft.rejected = None;
            band.edit_error = None;
            focus.focus(window, cx);
            cx.notify();
            return Some(focus);
        }
        let result = changes.and_then(|(values, reason)|
        {
            match draft.target
            {
                Some(target) if matches!(&draft.fields, BandFields::Remove(_)) =>
                {
                    self.project.remove_desktop_target(draft.expected, target, draft.request, &reason)
                }
                Some(target) => self.project.apply_desktop_target_edit(draft.expected, target, draft.request, &values, &reason),
                None => self.project.create_desktop_target(draft.expected, draft.request, draft.preset.as_deref(), &values, &reason),
            }
        });
        let correction = match result
        {
            Ok(receipt) =>
            {
                band.pending = Some(self.project.head());
                band.pending_selection = uuid(&receipt["target_id"]);
                band.pending_change = change;
                band.pending_constraints = false;
                band.draft = None;
                band.edit_error = None;
                self.scroll.set_offset(Default::default());
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
                None
            }
            Err(error) =>
            {
                let (correction, message) = draft.correct_input(&self.project, &error, window, cx);
                if let Some(focus) = &correction
                {
                    focus.focus(window, cx);
                }
                draft.rejected = correction.clone();
                band.edit_error = Some(message);
                correction
            }
        };
        cx.notify();
        correction
    }

    fn cancel_target_band_edit(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(super::TargetDeparture::Dismiss,window,cx)
        {
            self.discard_target_band_edit(window,cx);
        }
    }

    pub(super) fn discard_target_band_edit(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(draft) = band.draft.take()
            {
                band.edit_error = None;
                self.scroll.set_offset(Default::default());
                draft.return_focus.focus(window, cx);
                cx.notify();
            }
        }
    }
}
