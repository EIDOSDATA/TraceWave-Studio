//! @brief 원문과 교정 초안의 최종 등록 후보를 파일 포트 순서와 같은 검토 표에 표시한다.

use super::{Draft, ImportFormat, Value, array, section_title, status};
use crate::result_view::table_with_spans;
use gpui::{Div, div, prelude::*, rgb};

pub(super) mod evidence;

#[cfg(test)]
mod tests;

/// @brief 저장할 근거를 검토 항목, 원문 또는 입력값, 출처 순으로 읽는다.
fn row(id: &str, label: &str, value: String, origin: &str) -> (String, Vec<String>)
{
    (format!("measurement-import-review-{id}"), vec![label.to_owned(), value, origin.to_owned()])
}

impl Draft
{
    /// @brief 선택 채널 양끝의 파일 조건과 실제 연결을 같은 위치에서 확인한다.
    pub(in crate::result_view) fn channel_ports<'a>(&self, name: impl Fn(&str) -> Option<&'a str>) -> String
    {
        evidence::port_summary(&self.review["descriptor"], self.channel, |index|
        {
            self.links.feed(index).map(|id|
            {
                let key = id.to_string();
                name(&key).unwrap_or(&key).to_owned()
            })
        })
    }

    /// @brief 최초 가져오기에서 명시한 채널·표본 구간과 함께 원문 및 정규 자료를 구별한다.
    pub(in crate::result_view) fn combined_review(&self, candidate: &Value) -> Div
    {
        let descriptor = &candidate["descriptor"];
        let record = &candidate["record"];
        let anchor = &record["data_anchor"];
        let (description, _) = self.description();
        let [output, input] = self.channel;
        let channel = self.channel_name();
        let ports = array(&descriptor["port_ids"]).len();
        let axes = format!("{ports}포트 · {channel} · 입력 P{} → 출력 P{}", input + 1, output + 1);
        let mut rows = vec![
            row("source", "원본 파일과 형식", description, "선택 원문"),
            row("range", "주파수와 표본", evidence::range(descriptor), "전체 자료"),
            row("channel", "표시 채널", axes, "전체 행렬 보존"),
        ];
        if let ImportFormat::Csv(columns) = &self.format
        {
            let (name, mapping) = columns.description();
            let unit = evidence::text(&mapping["frequency_unit"]);
            let format = evidence::text(&mapping["complex_format"]);
            let count = array(&mapping["pairs"]).len();
            let frequency = mapping["frequency_column"].as_u64().map_or_else(|| "미정".to_owned(), |n| n.to_string());
            rows.push(row("mapping", "입력한 CSV 열과 포트",
                format!("주파수 열 {frequency} · {unit} · {format} · 복소 열 쌍 {count}개"), "열 번호 0부터"));
            rows.push(row("columns", "적용할 열 대응",
                format!("{name} · {channel} · {}", evidence::pair(mapping, self.channel)), "현재 편집값"));
        }
        let specimen = evidence::text(&record["specimen"]["identifier"]["value"]);
        let calibration = evidence::text(&record["calibration"]["method"]["value"]);
        let plane_count = array(&record["calibration"]["reference_planes"]["value"]).len();
        let pose = evidence::text(&record["environment"]["pose"]["value"]);
        let uncertainty_count = array(&record["uncertainty"]).len();
        rows.push(row("classification", "시료와 분류", specimen.to_owned(), evidence::classification(record)));
        rows.push(row("calibration", "교정 방식과 기준면",
            format!("{calibration} · 명시 기준면 {plane_count}건"), "교정 기록"));
        rows.push(row("environment", "환경과 불확도",
            format!("{pose} · 불확도 기록 {uncertainty_count}건"), "입력 조건"));
        for (id, label, key, origin) in [
            ("raw", "보존 원문 SHA-256", "raw", "바이트 대조"),
            ("normalized", "정규 HDF5 SHA-256", "normalized_hdf5", "생성 후보"),
        ]
        {
            rows.push(row(id, label, evidence::text(&anchor[key]["sha256"]).to_owned(), origin));
        }
        let mut panel = div().min_w_0().flex().flex_col().gap_2()
            .child(table_with_spans("measurement-import-review-source", "동시 등록할 원문과 변환 자료",
                &["검토 항목", "읽은 값과 사용자 대응", "출처와 상태"], &[2, 5, 2], rows))
            .child(status("measurement-import-review-policy",
                "원본과 대응 기록을 보존합니다. 자동 보정은 수행하지 않으며 실측 검증은 보류합니다.".to_owned())
                .bg(rgb(0xfff6e8)).p_2())
            .child(section_title("자료 포트와 급전 대응"))
            .child(self.conditions(None))
            .child(self.port_summary());
        if matches!(self.format, ImportFormat::Touchstone)
        {
            panel = panel.child(self.touchstone_format());
        }
        panel
    }
}
