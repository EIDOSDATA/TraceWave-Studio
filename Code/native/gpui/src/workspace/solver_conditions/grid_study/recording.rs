//! @brief 연구 초안에 방사 기록과 독립 손실 요청을 보존한다.

use super::{feedback::Issue, Field, Pane, PlanStatus, StudyPage, Workspace, as_ghz, label, numeric_text, rows, section_title, shown, text};
use crate::workspace::FocusTarget;
use gpui::{Context, Div, ScrollHandle, Window, div, prelude::*};
use serde_json::Value;
use tracewave_core::Result;
use uuid::Uuid;

mod guidance;
mod layout;
mod request;

pub(super) use guidance::correction;

#[cfg(test)]
mod tests;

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

#[derive(Clone, Copy)]
enum Output
{
    Radiation,
    Loss,
}

#[derive(Clone, Copy, PartialEq)]
struct Selection
{
    radiation: bool,
    loss: bool,
}

impl Selection
{
    /// @brief 저장 조건에서 사용자가 실제로 요청한 출력만 선택한다.
    fn from_settings(settings: &Value) -> Self
    {
        Self
        {
            radiation: settings["radiation"].is_object(),
            loss: settings["power_balance"].is_object(),
        }
    }

    /// @brief 한글 조합이 진행 중이면 두 선택 모두 유지하고 입력란을 숨기지 않는다.
    fn toggle(&mut self, output: Output, composing: bool) -> bool
    {
        if composing
        {
            return false;
        }
        let selected = match output
        {
            Output::Radiation => &mut self.radiation,
            Output::Loss => &mut self.loss,
        };
        *selected = !*selected;
        true
    }

    /// @brief 기록 요청과 독립 정확도 검증, 실측 결과를 구분한다.
    fn summary(&self) -> [&'static str; 4]
    {
        let request = |selected: bool|
        {
            if selected
            {
                "기록 요청"
            }
            else
            {
                "요청 안 함"
            }
        };
        [request(self.radiation), request(self.loss), "별도 검증 필요", "미정 · 미검증"]
    }
}

/// @brief 두 출력의 입력과 선택 요청을 독립적으로 구별한다.
struct Controls([Uuid; 2]);

impl Controls
{
    fn new() -> Self
    {
        Self([Uuid::new_v4(), Uuid::new_v4()])
    }

    /// @brief 같은 입력 열이라도 새로 표시한 뒤에는 직전 화면의 키를 재사용하지 않는다.
    fn renew(&mut self)
    {
        *self = Self::new();
    }

    fn request(&self, output: Output) -> Uuid
    {
        self.0[output as usize]
    }

    /// @brief 전환을 허용할 때만 그 열의 이전 요청을 만료시킨다.
    fn toggle(&mut self, output: Output, request: Uuid, selection: &mut Selection, composing: bool) -> bool
    {
        if self.request(output) != request || !selection.toggle(output, composing)
        {
            return false;
        }
        self.0[output as usize] = Uuid::new_v4();
        true
    }
}

pub(super) struct StudyRecording
{
    selection: Selection,
    controls: Controls,
    radiation_toggle: FocusTarget,
    loss_toggle: FocusTarget,
    fields: [Field; RECORD_FIELDS.len()],
}

impl StudyRecording
{
    /// @brief 기록을 꺼도 같은 입력란을 유지하여 값을 다시 입력할 필요가 없도록 한다.
    pub(super) fn new(settings: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let far = &settings["radiation"];
        let loss = &settings["power_balance"];
        let fields = std::array::from_fn(|index|
        {
            let (id, title, _) = RECORD_FIELDS[index];
            let initial = match index
            {
                0..=2 => as_ghz(&far["frequency_hz"][index]),
                3 => numeric_text(&far["theta_step_deg"]),
                4 => numeric_text(&far["phi_step_deg"]),
                5 => numeric_text(&far["box_clearance_mm"]),
                _ => numeric_text(&loss["max_relative_residual"]),
            };
            let tab = if index == 6
            {
                50
            }
            else
            {
                43 + index as isize
            };
            Field::new(id.to_owned(), title.into(), initial, tab, scroll, window, cx)
        });
        Self
        {
            selection: Selection::from_settings(settings),
            controls: Controls::new(),
            radiation_toggle: FocusTarget::new(42, window, cx),
            loss_toggle: FocusTarget::new(49, window, cx),
            fields,
        }
    }

    /// @brief 열 선택과 편집 원문은 보존하고 새로 표시할 두 열의 요청만 갱신한다.
    pub(super) fn reopen(&mut self)
    {
        self.controls.renew();
    }

    /// @brief 기록을 끈 뒤에도 사용자가 수정해 둔 세부 입력을 보호한다.
    pub(super) fn changed(&self, settings: &Value, cx: &Context<Workspace>) -> bool
    {
        self.selection != Selection::from_settings(settings) || self.fields.iter().any(|field| field.changed(cx))
    }

    /// @brief 확정되지 않은 입력이 있으면 화면 이탈과 출력 전환을 보류한다.
    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.fields.iter().any(|field| field.entered(cx).is_err())
    }

    /// @brief 동일한 선택 상태를 두 입력 열과 하단 요약에 전달한다.
    pub(super) fn render(&self, issue: Option<&Issue>, stacked: bool, cx: &mut Context<Workspace>) -> Div
    {
        layout::render(self, issue, stacked, cx)
    }

    /// @brief 경고와 초점 모두 빈 선택 칸을 포함한 현재 화면 순서를 사용한다.
    pub(super) fn frequencies<'a>(&self, cx: &'a Context<Workspace>) -> [&'a str; 3]
    {
        std::array::from_fn(|index| self.fields[index].input.read(cx).value())
    }

    /// @brief 선택한 출력의 확정값만 계획 확인에 전달한다.
    pub(super) fn apply_to(&self, settings: &mut Value, cx: &Context<Workspace>) -> Result<()>
    {
        let radiation = if self.selection.radiation
        {
            Some([
                self.fields[0].entered(cx)?, self.fields[1].entered(cx)?, self.fields[2].entered(cx)?,
                self.fields[3].entered(cx)?, self.fields[4].entered(cx)?, self.fields[5].entered(cx)?,
            ])
        }
        else
        {
            None
        };
        let loss = if self.selection.loss
        {
            Some(self.fields[6].entered(cx)?)
        }
        else
        {
            None
        };
        request::apply(settings, radiation, loss)
    }

    /// @brief 비어 있는 선택 주파수를 생략한 요청에서도 실제 입력한 칸으로 돌아간다.
    pub(super) fn focus_error(&self, path: &str, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if let Some(index) = request::error_field(path, self.frequencies(cx))
        {
            self.fields[index].focus(window, cx);
            return true;
        }
        false
    }
}

/// @brief 요청한 값과 구분해 검토된 계획에서 읽은 실제 폐곡면과 각도 표본을 표시한다.
pub(super) fn confirmed_surface(report: &Value) -> Div
{
    let bounds = |key: &str| rows(&report[key]).iter().map(text_or_number).collect::<Vec<_>>().join(" · ");
    let angles = |key: &str| rows(&report[key]).len();
    let frequencies = rows(&report["frequency_hz"]).iter().map(as_ghz).collect::<Vec<_>>().join(" · ");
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
    /// @brief 화면에서 사라진 선택 명령은 무시하고 활성 체크 상자에서 초점을 이어간다.
    fn toggle_study_recording(&mut self, output: Output, request: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(study) = self.grid_study.as_mut() else
        {
            return;
        };
        if self.pane != Pane::GridStudy || study.page != StudyPage::Recording
            || study.decision.is_some() || matches!(study.status, PlanStatus::Saved(_))
        {
            return;
        }
        let composing = study.composing(cx);
        let recording = &mut study.recording;
        if !recording.controls.toggle(output, request, &mut recording.selection, composing)
        {
            if request == recording.controls.request(output)
                && let Some(field) = recording.fields.iter().find(|field| field.entered(cx).is_err())
            {
                field.focus(window, cx);
            }
            return;
        }
        let focus = match output
        {
            Output::Radiation => &recording.radiation_toggle,
            Output::Loss => &recording.loss_toggle,
        };
        focus.focus(window, cx);
        cx.notify();
    }
}
