//! @brief 봉인된 복소 표를 공개 CSV, Touchstone 2.1, HDF5 교환 형식으로 직렬화한다.

use super::NetworkPage;
use crate::{Error, Result};
use crate::canonical::canonical_bytes;
use hdf5_pure::FileBuilder;
use serde_json::{Value, json};
use std::fmt::Write;
use Hdf5Array::{Bytes, Floats, PortIds};

pub(in crate::project) const NETWORK_EXPORT_LIMIT: usize = 512 * 1024;
const STATUS_CODES: &[&str] = &["valid", "missing", "singular", "ill_conditioned", "unsupported", "outside_validity", "nonfinite"];
const ORIGIN_CODES: &[&str] = &["computed", "measured", "imported", "derived", "interpolated", "unknown"];

pub(in crate::project) enum Hdf5Array
{
    Bytes(Vec<u8>),
    Floats(Vec<f64>),
    PortIds(Vec<String>),
}

/// @brief 교환 파일의 읽기와 쓰기가 동일한 profile과 상태 번호를 사용한다.
pub(in crate::project) fn hdf5_profile() -> Result<Vec<u8>>
{
    canonical_bytes(&json!({"profile":"rfad.network-hdf5/0.1","complex_axis":"real_imag_last",
        "float_dtype":"<f8","mask_dtype":"|u1","port_id_dtype":"|S36","layout":"contiguous","compression":null,
        "track_times":false,"status_codes":STATUS_CODES,"origin_codes":ORIGIN_CODES}))
}

impl NetworkPage
{
    /// @brief 행 우선 복소 열과 원래 단위의 명시적 가져오기 대응표를 만든다.
    pub(in crate::project) fn export_csv(&self) -> Result<(Vec<u8>, Value)>
    {
        self.check_text_export()?;
        let ports = self.port_ids.len();
        let mut csv = String::from("frequency_Hz");
        let mut pairs = Vec::with_capacity(ports * ports);
        for row in 0..ports
        {
            for column in 0..ports
            {
                let label = format!("{}{}{}", self.parameter_kind, row + 1, column + 1);
                write!(csv, ",{label}_re,{label}_im").expect("문자열에 CSV 열을 추가할 수 있어야 합니다.");
                let first = 1 + 2 * (row * ports + column);
                pairs.push(json!({"row":row,"column":column,"first_column":first,"second_column":first + 1}));
            }
        }
        csv.push('\n');
        self.append_text_rows(&mut csv, ',')?;
        let mapping = json!({"delimiter":",","header":true,"frequency_column":0,"frequency_unit":"Hz",
            "parameter_kind":self.parameter_kind,"complex_format":"RI","value_unit":self.unit,"port_count":ports,
            "pairs":pairs,"ignored_columns":[],"z0_ohm":null});
        Ok((csv.into_bytes(), mapping))
    }

    /// @brief 한 채널에서 고정한 정확 표본만 주파수 순서대로 CSV에 기록한다.
    pub(in crate::project) fn export_marker_csv(&self, channel: [usize; 2], mut frequencies_hz: Vec<f64>) -> Result<(Vec<u8>, usize)>
    {
        if frequencies_hz.is_empty()
        {
            return Err(Error::Schema("내보낼 고정 마커가 없습니다."));
        }
        frequencies_hz.sort_by(f64::total_cmp);
        frequencies_hz.dedup();
        if frequencies_hz.len() > self.frequency_hz.len()
        {
            return Err(Error::Schema("고정 마커가 원본 표본 수를 초과했습니다."));
        }
        let fields = ["frequency_hz", "real", "imag", "magnitude", "magnitude_db", "magnitude_db_state",
            "phase_deg", "phase_state", "group_delay_ns", "group_delay_ns_state", "status"];
        let mut csv = fields.join(",");
        csv.push_str(",receiving_z0_ohm_real,receiving_z0_ohm_imag,driven_z0_ohm_real,driven_z0_ohm_imag\n");
        for frequency in &frequencies_hz
        {
            let marker = self.marker(channel, *frequency)?;
            let point = marker["point"].as_object()
                .ok_or(Error::Conflict("고정 마커의 원본 주파수 표본이 없습니다."))?;
            for (index, field) in fields.iter().enumerate()
            {
                if index > 0
                {
                    csv.push(',');
                }
                match &point[*field]
                {
                    Value::Number(value) => write!(csv, "{value}").expect("문자열에 수치를 추가할 수 있어야 합니다."),
                    Value::String(state) => csv.push_str(state),
                    _ => {}
                }
            }
            for port in channel
            {
                for part in 0..2
                {
                    csv.push(',');
                    if let Some(value) = point["z0_ohm"][port][part].as_number()
                    {
                        write!(csv, "{value}").expect("문자열에 기준값을 추가할 수 있어야 합니다.");
                    }
                }
            }
            csv.push('\n');
        }
        check_export_size(csv.len())?;
        Ok((csv.into_bytes(), frequencies_hz.len()))
    }

    /// @brief 유효한 단일종단 S 행렬과 주파수 불변 실수 기준을 Touchstone Full로 내보낸다.
    pub(in crate::project) fn export_touchstone(&self) -> Result<Vec<u8>>
    {
        self.check_text_export()?;
        let references = self.z0_ohm.as_ref().filter(|_| self.is_s())
            .ok_or(Error::Unsupported("Touchstone 출력에는 S와 명시된 실수 기준 저항이 필요합니다."))?;
        let first = &references[0];
        if first.iter().any(|value| value.is_none_or(|[real, imag]| real <= 0.0 || imag != 0.0))
            || references.iter().any(|row| row != first)
        {
            return Err(Error::Unsupported("Touchstone 출력은 포트별 양수 실수의 주파수 불변 Z0만 지원합니다."));
        }
        if self.port_modes.iter().any(|mode| mode != "single_ended")
        {
            return Err(Error::Unsupported("Touchstone 출력에는 단일종단 포트 선언이 필요합니다."));
        }
        let references: Vec<_> = first.iter().flatten().map(|pair| significant_digits(pair[0])).collect();
        let ports = self.port_ids.len();
        let samples = self.frequency_hz.len();
        let mut text = format!("! TraceWave Studio S Full profile; context is preserved in the accompanying metadata.\n\
            [Version] 2.1\n# Hz S RI R {}\n[Number of Ports] {ports}\n", references[0]);
        if ports == 2
        {
            text.push_str("[Two-Port Data Order] 12_21\n");
        }
        write!(text, "[Number of Frequencies] {samples}\n[Reference] {}\n[Matrix Format] Full\n[Network Data]\n",
            references.join(" ")).expect("문자열에 Touchstone 헤더를 추가할 수 있어야 합니다.");
        self.append_text_rows(&mut text, ' ')?;
        text.push_str("[End]\n");
        check_export_size(text.len())?;
        Ok(text.into_bytes())
    }

    /// @brief 부재 값과 유효 마스크, 원본 조건을 무압축 고정 HDF5 배열로 보존한다.
    pub(in crate::project) fn export_hdf5(&self, dataset: &Value) -> Result<Vec<u8>>
    {
        self.encode_hdf5(dataset, NETWORK_EXPORT_LIMIT)
    }

    /// @brief 같은 레이아웃을 파일 보존 경계의 바이트 상한 안에서 생성한다.
    pub(in crate::project) fn encode_hdf5(&self, dataset: &Value, limit: usize) -> Result<Vec<u8>>
    {
        let profile = hdf5_profile()?;
        let metadata = canonical_bytes(dataset)?;
        let samples = self.frequency_hz.len();
        let ports = self.port_ids.len();
        let entries = samples * ports * ports;
        check_hdf5_size(profile.len() + metadata.len() + samples * 9 + entries * 19 + samples * ports * 17 + ports * 36, limit)?;

        let mut file = FileBuilder::new();
        for (name, shape, data) in self.hdf5_arrays(profile, metadata)?
        {
            let output = file.create_dataset(name);
            match data
            {
                Bytes(bytes) =>
                {
                    output.with_shape(&shape).with_u8_data(&bytes);
                }
                Floats(values) =>
                {
                    output.with_shape(&shape).with_f64_data(&values);
                }
                PortIds(ids) =>
                {
                    let ids = ids.iter().map(String::as_str).collect::<Vec<_>>();
                    output.with_ascii_strings_sized(&ids, 36).map_err(hdf5_error)?;
                }
            }
        }
        let raw = file.finish().map_err(hdf5_error)?;
        check_hdf5_size(raw.len(), limit)?;
        Ok(raw)
    }

    /// @brief null, 유효 마스크, 상태 배열을 원문과 대조할 수 있는 열거 순서로 만든다.
    pub(in crate::project) fn hdf5_arrays(&self, profile: Vec<u8>, metadata: Vec<u8>) -> Result<Vec<(&'static str, Vec<u64>, Hdf5Array)>>
    {
        let [samples, ports] = [self.frequency_hz.len(), self.port_ids.len()];
        let values = self.values_ri.iter().flatten().flatten();
        let presence = values.clone().map(|value| u8::from(value.is_some())).collect::<Vec<_>>();
        let values = values.flat_map(|value| value.unwrap_or([f64::NAN; 2])).collect::<Vec<_>>();
        let references = (0..samples).flat_map(|sample| (0..ports).map(move |port| self.z0_ohm.as_ref().and_then(|rows| rows[sample][port])));
        let reference_presence = references.clone().map(|value| u8::from(value.is_some())).collect::<Vec<_>>();
        let references = references.flat_map(|value| value.unwrap_or([f64::NAN; 2])).collect::<Vec<_>>();
        let valid = self.valid_mask.iter().flatten().flatten().map(|flag| u8::from(*flag)).collect::<Vec<_>>();
        let status = codes(self.sample_status.iter().flatten().flatten(), STATUS_CODES)?;
        let origin = codes(self.sample_origin.iter(), ORIGIN_CODES)?;
        let port_ids = self.port_ids.iter().map(ToString::to_string).collect::<Vec<_>>();
        let [samples, ports] = [samples as u64, ports as u64];
        let matrix_shape = vec![samples, ports, ports];
        let kind = match self.parameter_kind.as_str()
        {
            "S" => "s",
            "Z" => "z",
            "Y" => "y",
            _ => return Err(Error::Integrity("HDF5 교환에 등록되지 않은 복소 행렬 종류입니다.")),
        };
        Ok(vec![
            ("profile", vec![profile.len() as u64], Bytes(profile)),
            ("metadata_json", vec![metadata.len() as u64], Bytes(metadata)),
            ("frequency_hz", vec![samples], Floats(self.frequency_hz.clone())),
            (kind, vec![samples, ports, ports, 2], Floats(values)),
            ("network_value_present", matrix_shape.clone(), Bytes(presence)),
            ("valid_mask", matrix_shape.clone(), Bytes(valid)),
            ("sample_status", matrix_shape, Bytes(status)),
            ("sample_origin", vec![samples], Bytes(origin)),
            ("z0_ohm", vec![samples, ports, 2], Floats(references)),
            ("z0_value_present", vec![samples, ports], Bytes(reference_presence)),
            ("port_ids", vec![ports], PortIds(port_ids)),
        ])
    }

    pub(in crate::project) fn export_touchstone_suffix(&self) -> String
    {
        format!("s{}p", self.port_ids.len())
    }

    fn check_text_export(&self) -> Result<()>
    {
        if self.valid_mask.iter().flatten().flatten().any(|valid| !valid)
        {
            return Err(Error::Unsupported("현재 파일 출력 profile은 모든 행렬 값이 유효한 자료만 지원합니다."));
        }
        Ok(())
    }

    fn append_text_rows(&self, text: &mut String, delimiter: char) -> Result<()>
    {
        for (frequency, matrix) in self.frequency_hz.iter().zip(&self.values_ri)
        {
            text.push_str(&significant_digits(*frequency));
            for value in matrix.iter().flatten().flatten().flatten()
            {
                text.push(delimiter);
                text.push_str(&significant_digits(*value));
            }
            text.push('\n');
            check_export_size(text.len())?;
        }
        Ok(())
    }
}

fn check_export_size(length: usize) -> Result<()>
{
    if length > NETWORK_EXPORT_LIMIT
    {
        return Err(Error::Resource("이 전송 profile의 내보내기 상한 512 KiB를 초과했습니다."));
    }
    Ok(())
}

fn check_hdf5_size(length: usize, limit: usize) -> Result<()>
{
    if limit == NETWORK_EXPORT_LIMIT
    {
        return check_export_size(length);
    }
    if length > limit
    {
        return Err(Error::Resource("보존 HDF5 자료의 파일 상한을 초과했습니다."));
    }
    Ok(())
}

fn codes<'a>(values: impl Iterator<Item = &'a String>, allowed: &[&str]) -> Result<Vec<u8>>
{
    values.map(|value| allowed.iter().position(|code| code == value).map(|index| index as u8)
        .ok_or(Error::Integrity("HDF5 교환에 등록되지 않은 복소 표본 상태가 있습니다."))).collect()
}

fn hdf5_error(error: impl std::fmt::Display) -> Error
{
    std::io::Error::other(format!("HDF5 교환 자료를 생성하지 못했습니다. {error}")).into()
}

/// @brief 공개 텍스트의 .17g와 같은 반올림, 소수점 이동 및 지수 자릿수를 사용한다.
fn significant_digits(value: f64) -> String
{
    let scientific = format!("{:.16e}", value.abs());
    let (significand, exponent) = scientific.split_once('e').expect("유한 십진 지수 표기가 필요합니다.");
    let exponent = exponent.parse::<i32>().expect("유한 십진 지수 범위여야 합니다.");
    let significand = significand.trim_end_matches('0').trim_end_matches('.');
    let sign = if value.is_sign_negative() {"-"} else {""};
    if !(-4..17).contains(&exponent)
    {
        return format!("{sign}{significand}e{exponent:+03}");
    }
    let digits = significand.replace('.', "");
    let point = exponent + 1;
    if point <= 0
    {
        return format!("{sign}0.{}{digits}", "0".repeat((-point) as usize));
    }
    let point = point as usize;
    if point >= digits.len()
    {
        return format!("{sign}{digits}{}", "0".repeat(point - digits.len()));
    }
    format!("{sign}{}.{}", &digits[..point], &digits[point..])
}

#[cfg(test)]
mod tests
{
    use super::significant_digits;

    #[test]
    fn text_export_keeps_rc10_significant_digits_at_notation_boundaries()
    {
        for (value, expected) in [
            (-0.0, "-0"),
            (0.1, "0.10000000000000001"),
            (1e-4, "0.0001"),
            (1e-5, "1.0000000000000001e-05"),
            (1e16, "10000000000000000"),
            (1e17, "1e+17"),
            (f64::from_bits(1), "4.9406564584124654e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
        ]
        {
            assert_eq!(significant_digits(value), expected);
        }
    }
}
