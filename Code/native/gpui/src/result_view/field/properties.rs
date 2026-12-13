//! @brief 회로망 자료의 개정과 별도로 선택한 전기장·자기장 원본의 출처를 확인한다.

use super::{AXES, AXIS_NAMES, FieldView};
use crate::result_view::{power, source_conditions, status};
use gpui::{Div, Role, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 요청한 평면의 단일 좌표와 체적의 축 범위를 원래 단위로 구분한다.
pub(super) fn region(region: &Value) -> String
{
    let mut spans = Vec::new();
    for (key, axis) in AXES.into_iter().zip(AXIS_NAMES)
    {
        let value = &region[key];
        if let Some(position) = value.as_f64()
        {
            spans.push(format!("{axis} {position}"));
        }
        else if let (Some(start), Some(end)) = (value[0].as_f64(), value[1].as_f64())
        {
            spans.push(format!("{axis} {start}…{end}"));
        }
        else
        {
            spans.push(format!("{axis} 미기록"));
        }
    }
    format!("요청 영역 (mm) · {}", spans.join(" · "))
}

impl FieldView
{
    /// @brief 선택한 성분의 HDF5 원본과 실제 급전 기준을 결과의 공통 속성에 붙인다.
    pub(in crate::result_view) fn properties(&self, detail: &Value, identity: Div) -> Div
    {
        let reference = power::reference(&detail["descriptor"]);
        let mut panel = div().min_w_0().flex().flex_col().gap_2()
            .child(source_conditions("field", detail, identity, reference).w_full().border_0().bg(rgb(0xffffff)));
        if self.image.is_none()
        {
            return panel;
        }
        let Some((monitor, _)) = self.components().nth(self.component) else
        {
            return panel;
        };
        let drive = &self.description["drive_reference"];
        let plane = drive["reference_plane"].as_str().unwrap_or("미기록");
        let resistance = drive["reference_impedance_ohm"].as_f64()
            .map_or_else(|| "미기록".to_owned(), |ohms| format!("{ohms} Ω"));
        let port = drive["port_number"].as_u64().map_or_else(|| "미기록".to_owned(), |number| number.to_string());
        let source = &monitor["source_ref"];
        if let (Some(uri), Some(hash)) = (source["uri"].as_str(), source["sha256"].as_str())
        {
            let name = uri.rsplit('/').next().unwrap_or(uri).to_owned();
            let lines = hash.as_bytes().chunks(16).map(String::from_utf8_lossy).collect::<Vec<_>>().join("\n");
            let proof = div().id("field-source-hash").accessibility_id("field-source-hash").role(Role::Label)
                .aria_value(format!("필드 SHA-256 {hash}")).text_xs().text_color(rgb(0x425970))
                .child(format!("필드 SHA-256\n{lines}"));
            panel = panel.child(div().flex().flex_col().gap_1().p_2().bg(rgb(0xf4f7fb))
                .child(status("field-source-name", name).aria_value(uri.to_owned())).child(proof));
        }
        panel.child(status("field-drive", format!("여기 포트 {port} · {resistance} · 기준면 {plane}")).px_2())
            .child(status("field-region", region(&self.description["requested_region_mm"])).px_2())
            .child(status("field-basis", "Yee 격자의 성분별 위치 · 원래 시간 위상 · 보간 없음".to_owned()).px_2())
            .child(status("field-units", "펄스의 푸리에 스펙트럼 · 연속파 환산 전".to_owned())
                .mx_2().p_2().bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3)))
    }
}
