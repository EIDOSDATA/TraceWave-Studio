//! @brief 지연과 선택 테이퍼의 원래 입력을 보존하고 봉인된 시간 진단을 보여준다.

use gpui::{App, Context, Div, ScrollHandle, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};

use super::{Input, Workspace, number, status};

pub(super) struct TimeGate
{
    start: Input,
    stop: Input,
    taper: Input,
    velocity: Input,
}

impl TimeGate
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut field = |id,label,index| Input::new(id,label,String::new(),index,scroll,window,cx);
        Self {start:field("network-transform-time-start","시작 지연 (ns)",71),
            stop:field("network-transform-time-stop","끝 지연 (ns)",72),
            taper:field("network-transform-time-taper","양끝 테이퍼 비율 (선택, 0~1)",73),
            velocity:field("network-transform-time-velocity","광속 대비 군속도 비율 (선택, 0 초과 1 이하)",74)}
    }

    pub(super) fn options(&self, cx: &App) -> Result<Value>
    {
        let start = self.start.value(cx)?;
        let stop = self.stop.value(cx)?;
        if start.trim().is_empty() || stop.trim().is_empty()
        {
            return Err(Error::Schema("시작 지연과 끝 지연을 ns 단위로 입력하십시오."));
        }
        let mut input = json!({"operation":"time_gate","start_ns":start,"stop_ns":stop});
        for (key,field) in [("taper_fraction",&self.taper),("velocity_factor",&self.velocity)]
        {
            let value = field.value(cx)?;
            if !value.trim().is_empty()
            {
                input[key] = json!(value);
            }
        }
        Ok(input)
    }

    pub(super) fn render(&self) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(div().flex().gap_2().child(self.start.render()).child(self.stop.render()))
            .child(div().flex().gap_2().child(self.taper.render()).child(self.velocity.render()))
    }
}

pub(super) fn method(row: &Value) -> Option<&'static str>
{
    match row["method"].as_str()
    {
        Some("complex_bandpass_rectangular_gate") => Some("직사각 시간 게이트"),
        Some("complex_bandpass_tukey_gate") => Some("Tukey 시간 게이트"),
        _ => None,
    }
}

pub(super) fn details(prefix: &str, row: Option<&Value>) -> Option<Div>
{
    let row = row?;
    let name = method(row)?;
    let range = |field: &str| format!("{}~{}",number(&row[field][0]),number(&row[field][1]));
    let result = div().flex().flex_col().gap_1()
        .child(status(format!("{prefix}-gate-method"),format!("{name} · 지연 표본 {1}개 중 {0}개 유지",row["retained_bins"],row["total_bins"])))
        .child(status(format!("{prefix}-gate-delay"),format!("선택 지연 {} ns · 표본 간격 {} ns · 주기 {} ns",
            range("selected_bin_range_ns"),number(&row["time_step_ns"]),number(&row["period_ns"]))))
        .when(row.get("nonzero_bins").is_some(), |panel| panel.child(status(format!("{prefix}-gate-taper"),
            format!("테이퍼 {} · 유효 가중치 {}개",number(&row["taper_fraction"]),row["nonzero_bins"]))))
        .when(row.get("reflection_distance_mm").is_some(), |panel| panel.child(status(format!("{prefix}-gate-reflection"),
            format!("반사 거리 {} mm",range("reflection_distance_mm")))))
        .when(row.get("transmission_path_mm").is_some(), |panel| panel.child(status(format!("{prefix}-gate-transmission"),
            format!("전송 경로 {} mm",range("transmission_path_mm")))));
    Some(result)
}
