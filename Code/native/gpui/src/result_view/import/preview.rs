//! @brief 파서가 읽은 주파수·포트와 사용자가 지정한 열 대응 및 검토 표본을 표시한다.

use super::grid::Area;
use super::navigation::{Page, Pager};
use super::{Draft, ImportView, ROWS_PER_PAGE, SelectedCsvColumns, Workspace, array, impedance, sample_state, scalar, status, table};
use gpui::{Context, Div, Role, Stateful, div, prelude::*};
use serde_json::Value;

/// @brief 교체 실패와 첫 검토의 오류에는 같은 원문 행 번호와 오류 코드를 표시한다.
pub(super) fn review_issues(review: &Value) -> Vec<Stateful<Div>>
{
    array(&review["issues"]).iter().enumerate().map(|(index, issue)|
    {
        let line = issue["details"]["line"].as_u64().map_or(String::new(), |line| format!(" · {line}행"));
        let message = format!("{} {}{line}", issue["code"].as_str().unwrap_or_default(),
            issue["message"].as_str().unwrap_or_default());
        let id = format!("touchstone-issue-{index}");
        div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
    }).collect()
}

impl Draft
{
    /// @brief 자료가 없는 표본과 실제 0, 음의 무한대를 구분하고 코어가 반환한 범위만 표시한다.
    pub(super) fn samples(&self, import: &ImportView, cx: &mut Context<Workspace>) -> Div
    {
        let detail = &self.review["descriptor"];
        let total = self.sample_count();
        let start = self.samples.page();
        let page = match self.matrix.page(self.channel, start, ROWS_PER_PAGE)
        {
            Ok(page) => page,
            Err(error) =>
            {
                let message = error.to_string();
                return div().child(div().id("import-channel-error").accessibility_id("import-channel-error")
                    .role(Role::Alert).aria_label(message.clone()).child(message));
            }
        };
        let rows = array(&page["samples"]);
        let channel = self.channel_name();
        let kind = detail["parameter_kind"].as_str().unwrap_or_default();
        let (magnitude_key, magnitude_label) = match (kind, detail["unit"].as_str())
        {
            ("S", _) => ("magnitude_db","크기 dB"),
            (_, Some("ohm")) => ("magnitude","크기 Ω"),
            (_, Some("S")) => ("magnitude","크기 S"),
            _ => ("magnitude","크기"),
        };
        let references = self.reference_columns();
        let (scale, frequency) = frequency_unit(detail["frequency_max_hz"].as_f64().unwrap_or_default());
        let end = start + rows.len();
        let mut headers = vec![frequency,"실수","허수",magnitude_label,"상태","출처"];
        if references > 0
        {
            headers.push("출력 Z0");
            if references == 2
            {
                headers.push("입력 Z0");
            }
        }
        let table_rows = rows.iter().enumerate().map(|(index, row)|
        {
            let value = |key| row[key].as_f64().map_or("—".to_owned(), scalar);
            let hz = row["frequency_hz"].as_f64().filter(|value| value.is_finite())
                .map_or_else(|| "미정".to_owned(), |hz| format!("{:.9}", hz / scale));
            let magnitude = if row["magnitude_db_state"] == "negative_infinity" && kind == "S"
            {
                "−∞".to_owned()
            }
            else
            {
                value(magnitude_key)
            };
            let mut cells = vec![hz,value("real"),value("imag"),magnitude,
                sample_state(&row["status"]).to_owned(),sample_origin(&row["origin"]).to_owned()];
            if references > 0
            {
                cells.push(impedance(&row["z0_ohm"][self.channel[0]]));
                if references == 2
                {
                    cells.push(impedance(&row["z0_ohm"][self.channel[1]]));
                }
            }
            (format!("touchstone-sample-{}",start + index),cells)
        }).collect();
        let frequency_range = if start == end
        {
            format!("{channel} 검토 표본 없음 · 전체 {total}개")
        }
        else if rows.len() == 1
        {
            format!("{channel} 검토 표본 {end}번 · 총 {total}개")
        }
        else
        {
            format!("{channel} 검토 표본 {}~{end}번 · 총 {total}개", start + 1)
        };
        let invalid = detail["invalid_value_count"].as_u64().unwrap_or(0);
        let target = Page::Sample(self.command, self.channel);
        let pager = import.samples.buttons(target, start, total, ROWS_PER_PAGE, cx);
        let controls = match &import.jump
        {
            Some(jump) => jump.controls(import, pager, cx),
            None => pager,
        };
        div().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().items_center().gap_x_3()
                .child(status("touchstone-sample-count", frequency_range))
                .when(import.jump.is_some(), |row|
                {
                    row.child(status("import-sample-keys", "숫자와 Enter로 이동 · Esc 취소".to_owned()).text_xs())
                }))
            .when(invalid > 0, |panel| panel.child(status("import-invalid-count", format!("전체 행렬의 유효하지 않은 값 {invalid}개"))))
            .child(Area::Samples.render(self, &headers, table_rows, Some(import.viewport.bounds().size.height), Some(cx)))
            .child(controls)
    }

    /// @brief 원문 옵션과 파서가 적용한 기본값을 사용자가 검토한다.
    pub(super) fn touchstone_format(&self) -> Div
    {
        let options = &self.interpretation["options"];
        let fields = [
            ("frequency_unit", "주파수 단위"),
            ("complex_format", "복소수 표현"),
            ("reference_ohm", "옵션 행의 참조 임피던스"),
        ];
        let defaults = array(&options["defaulted_options"]);
        let rows = fields.into_iter().map(|(key, label)|
        {
            let value = &options[key];
            let text = value.as_str().map_or_else(||
            {
                value.as_f64().map_or("미정".to_owned(), |ohm| format!("{ohm} Ω"))
            }, str::to_owned);
            let origin = if value.is_null()
            {
                "미정"
            }
            else if defaults.iter().any(|value| value == key)
            {
                "기본값 적용"
            }
            else
            {
                "파일에서 읽음"
            };
            (format!("import-format-{key}"), vec![label.to_owned(), text, origin.to_owned()])
        }).collect();
        let version = self.interpretation["format_version"].as_str().unwrap_or("미정");
        div().flex().flex_col().gap_1()
            .child(status("import-format-version", format!("Touchstone {version} · {}포트",
                array(&self.review["descriptor"]["port_ids"]).len())))
            .child(table("import-format-options", "Touchstone 원문 옵션", &["파일 항목", "읽은 값", "값의 출처"], rows))
    }

    /// @brief 원문에 없는 포트·기준면·전류 방향은 미정으로 둔다.
    pub(super) fn conditions(&self, cx: Option<&mut Context<Workspace>>) -> Div
    {
        let detail = &self.review["descriptor"];
        let ports = array(&detail["port_ids"]);
        let rows = ports.iter().enumerate().map(|(index, _)|
        {
            let mode = match detail["port_modes"][index].as_str()
            {
                Some("single_ended") => "단일종단",
                Some("rectangular_te10") => "직사각 도파관 TE10",
                Some(mode) if mode.starts_with("mode:") => &mode[5..],
                _ => "미정",
            };
            let orientation = if detail["current_orientation"][index] == "into_dut"
            {
                "DUT 안쪽"
            }
            else
            {
                "미정"
            };
            (format!("touchstone-port-{index}"), vec![
                format!("P{}",index + 1),detail["port_names"][index].as_str().unwrap_or("미정").to_owned(),
                impedance(&detail["z0_ohm"][index]),detail["reference_planes"][index].as_str().unwrap_or("미정").to_owned(),
                mode.to_owned(),orientation.to_owned(),
            ])
        }).collect();
        let wave = detail["wave_definition"].as_str().filter(|value| *value != "unknown").unwrap_or("미정");
        let phasor = detail["phasor_convention"].as_str().filter(|value| *value != "unknown").unwrap_or("미정");
        let reference = if detail["z0_frequency_dependent"] == true
        {
            "첫 주파수 Z0"
        }
        else
        {
            "Z0"
        };
        div().flex().flex_col().gap_1()
            .child(status("touchstone-conventions", format!("파 정의 {wave} · 시간 규약 {phasor}")))
            .child(Area::Ports.render(self, &["순서","기록 이름",reference,"기준면","모드","전류 방향"], rows, None, cx))
    }

    /// @brief 사용자가 선택한 열의 순서와 원문 포트 대응을 나란히 읽는다.
    pub(super) fn mapping(&self, columns: &SelectedCsvColumns, pager: &Pager, cx: &mut Context<Workspace>) -> Div
    {
        let (name, values) = columns.description();
        let pairs = array(&values["pairs"]);
        let end = (self.mapping_offset + ROWS_PER_PAGE).min(pairs.len());
        let ignored = array(&values["ignored_columns"]).iter().filter_map(Value::as_u64)
            .map(|column| column.to_string()).collect::<Vec<_>>();
        let ignored = if ignored.is_empty()
        {
            "없음".to_owned()
        }
        else
        {
            ignored.join(", ")
        };
        let delimiter = match values["delimiter"].as_str()
        {
            Some(";") => "세미콜론",
            Some("\t") => "탭",
            _ => "콤마",
        };
        let header = if values["header"] == true
        {
            "있음"
        }
        else
        {
            "없음"
        };
        let rows = pairs[self.mapping_offset..end].iter().enumerate().map(|(index, pair)|
        {
            let port = |key| format!("P{}",pair[key].as_u64().unwrap_or(0) + 1);
            (format!("csv-mapping-pair-{}",self.mapping_offset + index),
                vec![port("row"),port("column"),pair["first_column"].to_string(),pair["second_column"].to_string()])
        }).collect();
        div().flex().flex_col().gap_1()
            .child(status("csv-columns-file", format!("열 대응 {name} · 구분자 {delimiter} · 헤더 {header}")))
            .child(status("csv-columns-detail", format!("주파수 열 {} · 원문 단위 {} · 복소 표현 {} · 무시 열 {ignored}",
                values["frequency_column"],values["frequency_unit"].as_str().unwrap_or_default(),
                values["complex_format"].as_str().unwrap_or_default())))
            .child(status("csv-columns-count", format!("행렬 원소 {}~{end}번 · 총 {}개 · 열 번호는 0부터", self.mapping_offset + 1,pairs.len())))
            .child(table("csv-columns-table","명시한 CSV 열과 포트 대응",&["출력 포트","입력 포트","첫 수치 열","둘째 수치 열"],rows))
            .child(pager.buttons(Page::Mapping, self.mapping_offset, pairs.len(), ROWS_PER_PAGE, cx))
    }
}

/// @brief 원본 주파수를 바꾸지 않고 표시 배율만 선택한다.
fn frequency_unit(max_hz: f64) -> (f64, &'static str)
{
    [(1e9,"주파수 GHz"),(1e6,"주파수 MHz"),(1e3,"주파수 kHz")].into_iter()
        .find(|(scale,_)| max_hz >= *scale).unwrap_or((1.0,"주파수 Hz"))
}

/// @brief 측정, 계산, 파생과 보간값의 출처를 구분한다.
fn sample_origin(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("computed") => "계산",
        Some("measured") => "측정",
        Some("imported") => "가져온 값",
        Some("derived") => "파생",
        Some("interpolated") => "보간",
        _ => "미정",
    }
}
