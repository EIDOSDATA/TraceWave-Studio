//! @brief 교정 대역의 범위와 단위 판정은 코어에 맡기고 입력 형식을 고칠 위치를 구분한다.

use super::{Draft, Input, value_and_unit};
use gpui::{App, Div, Role, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};

const START: &str = "calibration.frequency_range_hz.start";
const STOP: &str = "calibration.frequency_range_hz.stop";

/// @brief 시작과 끝을 분리해 먼저 고칠 입력에만 오류를 붙인다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Endpoint
{
    Start,
    Stop,
}

impl Endpoint
{
    fn message(self) -> &'static str
    {
        match self
        {
            Self::Start => "시작 주파수에 값과 단위를 함께 입력하세요. 예) 925 MHz",
            Self::Stop => "끝 주파수에 값과 단위를 함께 입력하세요. 예) 1.25 GHz",
        }
    }

    /// @brief 편집기에서 직접 판정한 입력 형식 오류만 해당 필드에 연결한다.
    pub(super) fn from_error(error: &Error) -> Option<Self>
    {
        match error
        {
            Error::FieldContext { path: START, .. } => Some(Self::Start),
            Error::FieldContext { path: STOP, .. } => Some(Self::Stop),
            _ => None,
        }
    }

    fn quantity(self, value: &str) -> Result<Value>
    {
        let (text, unit) = value_and_unit(value, self.message()).map_err(|cause| Error::FieldContext
        {
            cause: Box::new(cause),
            path: if self == Self::Start { START } else { STOP },
        })?;
        Ok(json!({"text":text,"unit":unit}))
    }
}

/// @brief 양쪽 공란은 기존의 삭제 의미를 유지하고 숫자 표기와 단위를 그대로 전달한다.
pub(super) fn input(start: &str, stop: &str, evidence: &str) -> Result<Value>
{
    if start.trim().is_empty() && stop.trim().is_empty()
    {
        return Ok(Value::Null);
    }
    let start = Endpoint::Start.quantity(start)?;
    let stop = Endpoint::Stop.quantity(stop)?;
    Ok(json!({"start":start,"stop":stop,"evidence":evidence,"source_refs":[]}))
}

impl Draft
{
    pub(super) fn range_input(&self, side: Endpoint) -> &Input
    {
        match side
        {
            Endpoint::Start => &self.start,
            Endpoint::Stop => &self.stop,
        }
    }

    /// @brief 조합 중이거나 단위가 빠진 상태에서는 수정 안내를 유지한다.
    pub(super) fn clear_corrected_range(&mut self, cx: &App) -> bool
    {
        let Some(side) = self.range_error else
        {
            return false;
        };
        let valid = self.range_input(side).value(cx).is_ok_and(|value| value_and_unit(value, side.message()).is_ok());
        let removed = [&self.start, &self.stop].iter().all(|field| field.value(cx).is_ok_and(|text| text.trim().is_empty()));
        if valid || removed
        {
            self.range_error = None;
            return true;
        }
        false
    }

    /// @brief 입력과 진단을 같은 스크롤 대상으로 묶어 아래쪽의 검토 단추에서 함께 돌아온다.
    pub(super) fn range_fields(&self) -> Div
    {
        div().flex().gap(px(12.)).items_start()
            .children([Endpoint::Start, Endpoint::Stop].map(|side|
            {
                self.range_input(side).render().when(self.range_error == Some(side), |field|
                {
                    field.child(div().id("measurement-range-error").accessibility_id("measurement-range-error")
                        .role(Role::Alert).aria_label(side.message()).text_sm().p_2()
                        .bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(side.message()))
                })
            }))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 시작부터 검사하며 한쪽 공란과 단위가 빠진 입력은 잘못된 쪽을 가리킨다.
    #[test]
    fn locates_incomplete_endpoint_before_submitting()
    {
        for (start, stop, expected) in [
            ("925.00", "1.250", Endpoint::Start),
            ("", "1.250 GHz", Endpoint::Start),
            ("925.00 MHz", "1.250", Endpoint::Stop),
            ("925.00 MHz", "1.250 GHz Hz", Endpoint::Stop),
        ]
        {
            let error = input(start, stop, "declared").unwrap_err();
            assert_eq!(Endpoint::from_error(&error), Some(expected));
        }
    }

    /// @brief 직접 입력한 정밀도, 혼합 단위, 근거와 전체 삭제의 표현을 보존한다.
    #[test]
    fn keeps_submitted_quantities_and_explicit_removal()
    {
        assert_eq!(input(" ", "", "reported").unwrap(), Value::Null);
        assert_eq!(input("925.00 MHz", "1.250 GHz", "reported").unwrap(), json!({
            "start":{"text":"925.00","unit":"MHz"}, "stop":{"text":"1.250","unit":"GHz"},
            "evidence":"reported", "source_refs":[]
        }));
    }
}
