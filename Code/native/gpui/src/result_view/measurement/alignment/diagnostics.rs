//! @brief 재정규화 후보와 봉인 결과의 조건수·잔차·표본 상태를 표시한다.

use super::{array, frequency_text, table, HISTORY_PAGE};
use crate::result_view::network::sample_state;
use gpui::{Div, Stateful};
use serde_json::{Value, json};
use tracewave_core::{Project, Result};

pub(super) struct Diagnostics
{
    source: Value,
    pin: Value,
    dataset: Value,
    pub(super) page: Value,
}

impl Diagnostics
{
    pub(super) fn open(project: &Project, summary: &Value) -> Result<Option<Self>>
    {
        let operations = array(&summary["normalized_specification"]["operations"]);
        if !operations.iter().any(|operation| operation["kind"] == "renormalize")
        {
            return Ok(None);
        }
        let source = summary["source"].clone();
        let detail = project.describe_result(&source)?;
        let pin = detail["pin"].clone();
        let dataset = summary["dataset"].clone();
        let page = project.read_pinned_network_diagnostics(&source,&pin,&dataset,&json!({"offset":0,"limit":HISTORY_PAGE}))?;
        Ok(Some(Self {source,pin,dataset,page}))
    }

    pub(super) fn read(&self, project: &Project, offset: usize) -> Result<Value>
    {
        project.read_pinned_network_diagnostics(&self.source,&self.pin,&self.dataset,&json!({"offset":offset,"limit":HISTORY_PAGE}))
    }
}

pub(super) fn diagnostics_table(id: &'static str, rows: &[Value], offset: usize) -> Stateful<Div>
{
    let cells = rows.iter().enumerate().map(|(index,item)| {
        let operation = item["operation_index"].as_u64().map_or_else(|| "—".to_owned(),|value| (value + 1).to_string());
        let status = match item["status"].as_str()
        {
            Some("valid") => "유효",
            Some("missing") => "원본 표본 부재",
            _ => sample_state(&item["status"]),
        };
        (format!("{id}-{}",offset + index),vec![operation,frequency_text(&item["frequency_hz"]),status.to_owned(),
            numeric(&item["condition_number"]),numeric(&item["relative_residual"]),
            numeric(&item["first_conversion"]["condition_number"]),numeric(&item["first_conversion"]["relative_residual"])])
    }).collect();
    table(id,"재정규화 수치 진단",&["연산","주파수","상태","조건수","상대 잔차","S→Z 조건수","S→Z 잔차"],cells)
}

fn numeric(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "—".to_owned(),|number| format!("{number:.6e}"))
}
