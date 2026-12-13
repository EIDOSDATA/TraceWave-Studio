//! @brief 연구 초안에 방사 기록과 독립 손실 요청을 보존한다.

use super::{Field, Workspace, as_ghz, control, field_pair, ghz_to_hz, label, numeric_text, output_number, rows, section_title, shown, text};
use gpui::{Context, Div, Role, ScrollHandle, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};

const FREQUENCY: &str = "settings.radiation.frequency_hz";
const LOSS: &str = "settings.power_balance";
const RESIDUAL: &str = "settings.power_balance.max_relative_residual";
const RECORD_FIELDS: [(&str, &str, &str); 7] = [
    ("grid-study-radiation-hz-1", "기록 주파수 1 (GHz)", FREQUENCY),
    ("grid-study-radiation-hz-2", "기록 주파수 2 (GHz, 선택)", "settings.radiation.frequency_hz[1]"),
    ("grid-study-radiation-hz-3", "기록 주파수 3 (GHz, 선택)", "settings.radiation.frequency_hz[2]"),
    ("grid-study-radiation-theta", "극각 간격 (°)", "settings.radiation.theta_step_deg"),
    ("grid-study-radiation-phi", "방위각 간격 (°)", "settings.radiation.phi_step_deg"),
    ("grid-study-radiation-margin", "기판과 폐곡면 거리 (mm, 비우면 자동)", "settings.radiation.box_clearance_mm"),
    ("grid-study-loss-residual", "독립 손실 최대 상대 잔차", RESIDUAL),
];

pub(super) struct StudyRecording
{
    radiation: bool,
    loss: bool,
    fields: [Field; RECORD_FIELDS.len()],
}

impl StudyRecording
{
    pub(super) fn new(settings: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let far = &settings["radiation"];
        let loss = &settings["power_balance"];
        let fields = std::array::from_fn(|index| {
            let (id, title, _) = RECORD_FIELDS[index];
            let initial = match index
            {
                0..=2 => as_ghz(&far["frequency_hz"][index]),
                3 => numeric_text(&far["theta_step_deg"]),
                4 => numeric_text(&far["phi_step_deg"]),
                5 => numeric_text(&far["box_clearance_mm"]),
                _ => numeric_text(&loss["max_relative_residual"]),
            };
            let tab = if index == 6 { 50 } else { 43 + index as isize };
            Field::new(id.to_owned(), title.into(), initial, tab, scroll, window, cx)
        });
        Self { radiation:far.is_object(), loss:loss.is_object(), fields }
    }

    /// @brief 기록을 끈 뒤에도 사용자가 수정해 둔 세부 입력을 보호한다.
    pub(super) fn changed(&self, settings: &Value, cx: &Context<Workspace>) -> bool
    {
        self.radiation != settings["radiation"].is_object()
            || self.loss != settings["power_balance"].is_object()
            || self.fields.iter().any(|field| field.changed(cx))
    }

    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.fields.iter().any(|field| field.entered(cx).is_err())
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let far = div().min_w_0().flex_1().flex().flex_col().gap_2().child(section_title("원거리장 기록"))
            .child(div().flex().child(control("grid-study-radiation-enabled", "NF2FF 원거리장 기록", 42).role(Role::CheckBox)
                .aria_toggled(self.radiation.into()).when(self.radiation, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(|view, _, _, cx| view.toggle_study_radiation(cx)))))
            .when(self.radiation, |column| column.child(self.fields[0].render())
                .child(field_pair(&self.fields[1], &self.fields[2]))
                .child(field_pair(&self.fields[3], &self.fields[4]))
                .child(self.fields[5].render())
                .child(label("grid-study-radiation-angle-options", "각도 간격 5°, 10°, 15°, 30°".to_owned())));
        let loss = div().min_w_0().flex_1().flex().flex_col().gap_2().child(section_title("독립 손실 기록"))
            .child(div().flex().child(control("grid-study-loss-enabled", "유전체와 도체 손실 기록", 49).role(Role::CheckBox)
                .aria_toggled(self.loss.into()).when(self.loss, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(|view, _, _, cx| view.toggle_study_loss(cx)))))
            .child(label("grid-study-loss-support", "네이티브 지원 범위 · 독립 손실 적분과 관통홀 도금 체적 손실 미지원".to_owned()))
            .when(self.loss, |column| {
                column.child(label("grid-study-loss-dependencies", "독립 손실 입력에는 방사 기록과 같은 직접 포트 주파수가 필요합니다.".to_owned()))
                    .child(self.fields[6].render())
            });
        div().flex().gap_3().child(far).child(loss)
    }

    pub(super) fn apply_to(&self, settings: &mut Value, cx: &Context<Workspace>) -> Result<()>
    {
        let destination = settings.as_object_mut().ok_or(Error::Integrity("연구의 해석 조건 원문이 없습니다."))?;
        if self.radiation
        {
            destination.insert("radiation".to_owned(), self.radiation_request(cx)?);
        }
        else
        {
            destination.remove("radiation");
        }
        if self.loss
        {
            let residual = output_number(self.fields[6].entered(cx)?, RESIDUAL)?;
            destination.insert("power_balance".to_owned(), json!({"max_relative_residual":residual}));
        }
        else
        {
            destination.remove("power_balance");
        }
        Ok(())
    }

    fn radiation_request(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut frequencies = Vec::with_capacity(3);
        for (index, (_, _, path)) in RECORD_FIELDS[..3].iter().enumerate()
        {
            let value = self.fields[index].entered(cx)?.trim();
            if index == 0 || !value.is_empty()
            {
                frequencies.push(ghz_to_hz(output_number(value, path)?, path)?);
            }
        }
        let step = |index: usize| self.fields[index].entered(cx)?.trim().parse::<u64>()
            .map_err(|_| Error::FieldContext { cause:Box::new(Error::Unit("각도 간격을 정수로 입력하십시오.")), path:RECORD_FIELDS[index].2 });
        let mut request = json!({"frequency_hz":frequencies,"theta_step_deg":step(3)?,"phi_step_deg":step(4)?});
        let distance = self.fields[5].entered(cx)?.trim();
        if !distance.is_empty()
        {
            request["box_clearance_mm"] = output_number(distance, RECORD_FIELDS[5].2)?;
        }
        Ok(request)
    }

    pub(super) fn focus_error(&self, path: &str, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        let index = if path == LOSS { Some(6) } else { RECORD_FIELDS.iter().position(|(_, _, key)| *key == path) };
        if let Some(index) = index
        {
            self.fields[index].focus(window, cx);
            return true;
        }
        false
    }
}

pub(super) fn confirmed_surface(report: &Value) -> Div
{
    let bounds = |key: &str| rows(&report[key]).iter().map(text_or_number).collect::<Vec<_>>().join(" / ");
    let angles = |key: &str| rows(&report[key]).len();
    let frequencies = rows(&report["frequency_hz"]).iter().map(as_ghz).collect::<Vec<_>>().join(" / ");
    div().flex().flex_col().gap_1().child(section_title("봉인할 공통 방사 폐곡면"))
        .child(label("grid-study-radiation-band-confirmed", format!("기록 주파수 {frequencies} GHz")))
        .child(label("grid-study-radiation-surface-confirmed", format!("시작 {} mm · 끝 {} mm", bounds("start_mm"), bounds("stop_mm"))))
        .child(label("grid-study-radiation-angles-confirmed", format!("극각 {}점 · 방위각 {}점", angles("theta_deg"), angles("phi_deg"))))
        .child(label("grid-study-radiation-clearance-confirmed", format!("요청한 이격 거리 {}", shown(&report["box_clearance_request_mm"], "mm"))))
}

fn text_or_number(value: &Value) -> String
{
    value.as_f64().map_or_else(|| text(value).to_owned(), |number| format!("{number:.6}"))
}

impl Workspace
{
    fn toggle_study_radiation(&mut self, cx: &mut Context<Self>)
    {
        if let Some(study) = &mut self.grid_study
        {
            study.recording.radiation = !study.recording.radiation;
            cx.notify();
        }
    }

    fn toggle_study_loss(&mut self, cx: &mut Context<Self>)
    {
        if let Some(study) = &mut self.grid_study
        {
            study.recording.loss = !study.recording.loss;
            cx.notify();
        }
    }
}
