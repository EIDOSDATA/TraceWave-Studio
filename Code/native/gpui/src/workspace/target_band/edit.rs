//! @brief 저장 목표의 주파수 초안에서 달라진 값과 단위만 Rust 편집에 보낸다.

use super::{FREQUENCIES, Workspace, field, samples::SampleDraft, text};
use crate::{note::Note, workspace::{control, label, section_title}};
use gpui::{Context, Div, Entity, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const UNITS: [(&str, f64); 4] = [("Hz", 1.0), ("kHz", 1e3), ("MHz", 1e6), ("GHz", 1e9)];

struct QuantityDraft
{
    initial: String,
    original_unit: String,
    unchanged_value: String,
    unit: String,
    input: Entity<Note>,
}

impl QuantityDraft
{
    /// @brief 수치 편집 전에는 새 표시 단위로 환산하고 변경 요청에는 단위만 기록한다.
    fn select_unit(&mut self, (unit, scale): (&str, f64), cx: &mut Context<Workspace>) -> Result<()>
    {
        let entered = self.input.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("입력 조합을 마친 뒤 표시 단위를 선택하십시오."))?;
        if entered == self.unchanged_value && !self.initial.is_empty()
        {
            let displayed = if unit == self.original_unit
            {
                self.initial.clone()
            }
            else
            {
                let original_scale = UNITS.iter().find_map(|(name, scale)| (*name == self.original_unit).then_some(*scale))
                    .ok_or(Error::Unit("저장 주파수의 표시 단위를 읽을 수 없습니다."))?;
                let number = self.initial.parse::<f64>().map_err(|_| Error::Unit("저장 주파수의 수치를 읽을 수 없습니다."))?;
                let converted = number * (original_scale / scale);
                if !converted.is_finite() || (number != 0.0 && converted == 0.0)
                {
                    return Err(Error::Unit("선택한 단위로 저장 주파수를 표시할 수 없습니다."));
                }
                converted.to_string()
            };
            self.input.update(cx, |input, cx| input.replace_value(&displayed, cx));
            self.unchanged_value = displayed;
        }
        self.unit = unit.to_owned();
        Ok(())
    }
}

pub(super) enum BandEdit
{
    Frequencies,
    Samples,
}

enum BandFields
{
    Frequencies([QuantityDraft; 3]),
    Samples(SampleDraft),
}

pub(super) struct BandDraft
{
    target: Uuid,
    expected: Uuid,
    request: Uuid,
    fields: BandFields,
    return_focus: FocusHandle,
    reason: Entity<Note>,
}

impl BandDraft
{
    fn quantities(fields: &Value, cx: &mut Context<Workspace>) -> [QuantityDraft; 3]
    {
        std::array::from_fn(|index| {
            let (key, title) = FREQUENCIES[index];
            let initial = field(fields, &format!("{key}.value")).as_str().unwrap_or_default().to_owned();
            let unit = text(field(fields, &format!("{key}.unit"))).to_owned();
            let input = cx.new(|cx| Note::new(format!("target-draft-{key}"), title, cx)
                .with_tab_index(110 + (index as isize * 5)).with_value(initial.clone()));
            QuantityDraft { unchanged_value: initial.clone(), initial, original_unit: unit.clone(), unit, input }
        })
    }

    pub(super) fn samples_mut(&mut self) -> Option<&mut SampleDraft>
    {
        match &mut self.fields
        {
            BandFields::Samples(samples) => Some(samples),
            BandFields::Frequencies(_) => None,
        }
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let fields = match &self.fields
        {
            BandFields::Frequencies(frequencies) => Self::render_quantities(frequencies, cx),
            BandFields::Samples(samples) => samples.render(cx),
        };
        div().w_full().flex().flex_col().gap_2().child(fields).child(self.reason.clone())
            .when_some(error, |panel, error| panel.child(div().id("target-band-draft-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().gap_2()
                .child(control("target-draft-apply", "대역 변경 적용", 151)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_target_band_edit(window, cx))))
                .child(control("target-draft-cancel", "취소", 152)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_target_band_edit(window, cx)))))
    }

    fn render_quantities(frequencies: &[QuantityDraft; 3], cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().flex().flex_col().gap_2().child(section_title("주파수 초안"))
            .child(div().flex().flex_wrap().gap_2().children(frequencies.iter().enumerate().map(|(index, draft)| {
                let (key, title) = FREQUENCIES[index];
                div().id(format!("target-draft-group-{key}")).role(Role::Group).aria_label(title)
                    .flex_1().min_w(px(220.)).flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(draft.input.clone())
                    .child(div().flex().flex_wrap().gap_1().children(UNITS.into_iter().enumerate().map(|(position, display)| {
                        let unit = display.0;
                        let active = draft.unit == unit;
                        super::named_control(format!("target-draft-{key}-{unit}"), unit, 111 + (index as isize * 5) + position as isize)
                            .aria_label(format!("{title} 단위 {unit}")).aria_selected(active)
                            .when(active, |button| button.bg(rgb(0xdceaf8)))
                            .on_click(cx.listener(move |view, _, _, cx| view.set_target_unit(index, display, cx)))
                    })))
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
                if entered.is_empty()
                {
                    values.insert(format!("{key}.mode"), json!("missing"));
                }
                else
                {
                    if draft.initial.is_empty()
                    {
                        values.insert(format!("{key}.mode"), json!("value"));
                    }
                    values.insert(format!("{key}.value"), json!(entered));
                }
            }
            if draft.unit != draft.original_unit
            {
                values.insert(format!("{key}.unit"), json!(draft.unit));
            }
        }
        Ok(values)
    }

    fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let values = match &self.fields
        {
            BandFields::Frequencies(frequencies) => Self::quantity_changes(frequencies, cx)?,
            BandFields::Samples(samples) => samples.changes(cx)?,
        };
        let reason = self.reason.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("변경 사유의 한글 조합을 마치십시오."))?.to_owned();
        Ok((Value::Object(values), reason))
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
        let (fields, return_focus) = match edit
        {
            BandEdit::Frequencies =>
            {
                let frequencies = BandDraft::quantities(fields, cx);
                frequencies[0].input.read(cx).focus.clone().focus(window, cx);
                (BandFields::Frequencies(frequencies), band.edit_focus.clone())
            }
            BandEdit::Samples =>
            {
                let maximum = report["limits"]["max_samples_per_target"].as_u64().unwrap_or_default() as usize;
                let samples = SampleDraft::new(fields, maximum, self.scroll.clone(), cx);
                samples.focus(window, cx);
                (BandFields::Samples(samples), band.samples_focus.clone())
            }
        };
        let reason = cx.new(|cx| Note::new("target-draft-reason", "변경 사유", cx).with_tab_index(150));
        self.scroll.set_offset(Default::default());
        band.draft = Some(BandDraft { target, expected: band.revision, request: Uuid::new_v4(), fields, return_focus, reason });
        band.edit_error = None;
        cx.notify();
    }

    fn set_target_unit(&mut self, index: usize, display: (&str, f64), cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(BandDraft { fields: BandFields::Frequencies(frequencies), .. }) = &mut band.draft
            {
                band.edit_error = frequencies[index].select_unit(display, cx).err().map(|error| error.to_string());
                cx.notify();
            }
        }
    }

    fn apply_target_band_edit(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(band) = &mut self.target_band else
        {
            return;
        };
        let Some(draft) = &band.draft else
        {
            return;
        };
        let result = draft.changes(cx).and_then(|(values, reason)| {
            self.project.apply_desktop_target_edit(draft.expected, draft.target, draft.request, &values, &reason)
        });
        match result
        {
            Ok(_) =>
            {
                band.pending = Some(self.project.head());
                band.draft = None;
                band.edit_error = None;
                self.scroll.set_offset(Default::default());
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) => band.edit_error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn cancel_target_band_edit(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
