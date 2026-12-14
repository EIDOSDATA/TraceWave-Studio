//! @brief 취득과 환경의 수량 입력에서 원래 값 문자열과 단위를 유지한다.

use super::{Input, Review, input_pair, status, submitted_quantity, value_and_unit};
use crate::workspace::{Workspace, section_title};
use gpui::{App, Context, Div, ScrollHandle, Window, div, prelude::*};
use serde_json::{Map, Value, json};
use tracewave_core::Result;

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

pub(super) struct Quantities([Input; FIELDS.len()]);

impl Quantities
{
    /// @brief 제출한 단위와 표기 변경을 검토 화면에서 바로 감지한다.
    pub(super) fn inputs(&self) -> impl Iterator<Item = &Input>
    {
        self.0.iter()
    }

    pub(super) fn new(source: &Value, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self(FIELDS.map(|field| {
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
        }))
    }

    pub(super) fn render(&self) -> Div
    {
        let [power,bandwidth,temperature,humidity] = &self.0;
        div().flex().flex_col().gap_2().child(section_title("측정 수량"))
            .child(status("measurement-quantity-format","0.25 mW처럼 값과 단위를 함께 입력합니다. 공란은 미정입니다.".to_owned()))
            .child(input_pair(power,bandwidth)).child(input_pair(temperature,humidity))
    }

    pub(super) fn collect(&self, evidence: &str, cx: &App, changes: &mut Map<String, Value>) -> Result<()>
    {
        for (field,input) in FIELDS.iter().zip(&self.0)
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
                let (value,unit) = value_and_unit(text,"측정 수량을 값과 단위로 입력하십시오.")?;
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
