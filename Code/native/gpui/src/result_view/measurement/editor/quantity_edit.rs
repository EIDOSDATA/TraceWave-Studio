//! @brief 취득과 환경의 수량 입력에서 원래 값 문자열과 단위를 유지한다.

use super::{Input, Review, status, submitted_quantity, value_and_unit};
use crate::workspace::{Workspace, section_title};
use gpui::{App, Context, Div, Role, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

struct Field
{
    id: &'static str,
    label: &'static str,
    group: &'static str,
    key: &'static str,
    units: &'static str,
}

const FIELDS: [Field; 4] = [
    Field {id:"measurement-stimulus-power",label:"측정 소스 전력",group:"acquisition",key:"stimulus_power",units:"dBm, W, mW"},
    Field {id:"measurement-if-bandwidth",label:"IF 대역폭",group:"acquisition",key:"if_bandwidth_hz",units:"Hz, kHz, MHz, GHz"},
    Field {id:"measurement-temperature",label:"온도",group:"environment",key:"temperature",units:"degC, K"},
    Field {id:"measurement-humidity",label:"습도",group:"environment",key:"humidity",units:"%, 1"},
];

const FORMAT: &str = "측정 수량을 값과 단위로 입력하십시오.";

pub(super) struct Quantities
{
    fields: [Input; FIELDS.len()],
    pub(super) invalid: Option<usize>,
}

/// @brief 빈 입력은 미정이며 값의 범위와 단위의 적합성은 코어가 검사한다.
fn missing_unit(value: &str) -> bool
{
    !value.trim().is_empty() && value_and_unit(value, FORMAT).is_err()
}

/// @brief 미정으로 남긴 값과 단위만 빠진 입력, 정상 수량을 구분한다.
#[test]
fn measurement_quantities_distinguish_unset_and_incomplete_input()
{
    for value in ["0.250", "3.50", "3.5 k Hz"]
    {
        assert!(missing_unit(value));
    }
    for value in ["", " ", "0.250 mW", "3.50 kHz", "25 degC", "42 %"]
    {
        assert!(!missing_unit(value));
    }
}

impl Quantities
{
    /// @brief 제출한 단위와 표기 변경을 검토 화면에서 바로 감지한다.
    pub(super) fn inputs(&self) -> impl Iterator<Item = &Input>
    {
        self.fields.iter()
    }

    pub(super) fn new(source: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let fields = FIELDS.map(|field| {
            let value = &source["record"][field.group][field.key]["value"];
            let initial = if value.is_null()
            {
                String::new()
            }
            else
            {
                submitted_text(submitted_quantity(source,&field.path())).unwrap_or_else(|| normalized_text(value))
            };
            Input::new(field.id,format!("{} ({})",field.label,field.units),initial,84,scroll,window,cx)
        });
        Self { fields, invalid: None }
    }

    /// @brief 입력 순서상 처음으로 값과 단위가 분리되지 않은 수량에만 안내를 붙인다.
    pub(super) fn focus_problem(&mut self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        if !matches!(error, Error::Unit(FORMAT))
        {
            return false;
        }
        let Some(index) = self.fields.iter().position(|input| input.value(cx).is_ok_and(missing_unit)) else
        {
            return false;
        };
        let Some(handle) = self.fields[index].select_for_correction(window, cx) else
        {
            return false;
        };
        self.invalid = Some(index);
        handle.focus(window, cx);
        true
    }

    /// @brief 다른 입력의 수정과 조합 중에는 해당 칸의 안내를 유지한다.
    pub(super) fn clear_corrected(&mut self, cx: &App) -> bool
    {
        if let Some(index) = self.invalid
            && self.fields[index].value(cx).is_ok_and(|text| !missing_unit(text))
        {
            self.invalid = None;
            return true;
        }
        false
    }

    pub(super) fn render(&self) -> Div
    {
        let field = |index: usize|
        {
            self.fields[index].render().when(self.invalid == Some(index), |input|
            {
                let item = &FIELDS[index];
                let message = format!("{} 입력을 확인하세요.\n사용 단위 {}", item.label, item.units);
                input.child(div().mt_1().id("measurement-quantity-error").accessibility_id("measurement-quantity-error")
                    .role(Role::Alert).aria_label(message.clone()).text_sm().p_2()
                    .bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message))
            })
        };
        let pair = |index: usize| div().flex().gap(px(12.)).items_start().child(field(index)).child(field(index + 1));
        div().flex().flex_col().gap_2().child(section_title("측정 수량"))
            .child(status("measurement-quantity-format","0.25 mW처럼 값과 단위를 함께 입력합니다. 공란은 미정입니다.".to_owned()))
            .child(pair(0)).child(pair(2))
    }

    pub(super) fn collect(&self, evidence: &str, cx: &App, changes: &mut Map<String, Value>) -> Result<()>
    {
        for (field,input) in FIELDS.iter().zip(&self.fields)
        {
            let text = input.value(cx)?;
            if text == input.initial
            {
                continue;
            }
            let change = if text.trim().is_empty()
            {
                Value::Null
            }
            else
            {
                let (value,unit) = value_and_unit(text, FORMAT)?;
                json!({"text":value,"unit":unit,"evidence":evidence,"source_refs":[]})
            };
            changes.insert(field.path(),change);
        }
        Ok(())
    }

    pub(super) fn review(&self, source: &Value, review: &Review) -> Div
    {
        let inputs = &review.input["parameters"]["changes"]["quantities"];
        let record = &review.candidate["record"];
        div().flex().flex_col().children(FIELDS.iter().map(|field| {
            let value = &record[field.group][field.key]["value"];
            let text = if value.is_null()
            {
                "미정".to_owned()
            }
            else
            {
                let path = field.path();
                let original = inputs.get(&path).unwrap_or_else(|| submitted_quantity(source,&path));
                let normalized = normalized_text(value);
                if let Some(submitted) = submitted_text(original)
                {
                    format!("{submitted} · 기록 값 {normalized}")
                }
                else
                {
                    normalized
                }
            };
            status(format!("{}-review",field.id),format!("{} {text}",field.label))
        }))
    }
}

impl Field
{
    fn path(&self) -> String
    {
        format!("{}.{}",self.group,self.key)
    }
}

fn submitted_text(input: &Value) -> Option<String>
{
    Some(format!("{} {}",input["text"].as_str()?,input["unit"].as_str()?))
}

fn normalized_text(value: &Value) -> String
{
    if let Some(unit) = value["unit"].as_str()
    {
        return format!("{} {unit}",value["number"]);
    }
    format!("{value} Hz")
}

/// @brief 기록 값이 같은 경우에도 재열기에는 시료 검토에서 사용한 자릿수와 단위를 보존한다.
#[test]
fn submitted_acquisition_units_survive_normalization_and_unset_values()
{
    let power = json!({"text":"0.250", "unit":"mW"});
    let bandwidth = json!({"text":"3.50", "unit":"kHz"});
    assert_eq!(submitted_text(&power).as_deref(), Some("0.250 mW"));
    assert_eq!(submitted_text(&bandwidth).as_deref(), Some("3.50 kHz"));
    assert_eq!(normalized_text(&json!({"number":0.00025, "unit":"W"})), "0.00025 W");
    assert_eq!(normalized_text(&json!(3500)), "3500 Hz");
    assert!(submitted_text(&Value::Null).is_none());
    assert!(submitted_text(&json!({"text":"3.50"})).is_none());
}
