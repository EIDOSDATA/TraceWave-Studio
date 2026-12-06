//! @brief CSV 원문에 명시한 열, 주파수 단위 및 RI·MA·DB 대응만 적용한다.

use super::{Candidate, Problem, problem_error};
use super::text::{self, ComplexFormat, TextSource, MAX_PORTS, MAX_SAMPLES};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MAX_COLUMNS: usize = 1 + 2 * MAX_PORTS * MAX_PORTS;
const REQUIRED: &[&str] = &["delimiter","header","frequency_column","frequency_unit","parameter_kind","complex_format",
    "value_unit","port_count","pairs","ignored_columns"];

fn selected_delimiter(value: &str) -> Option<char>
{
    match value
    {
        "," => Some(','),
        ";" => Some(';'),
        "\t" => Some('\t'),
        _ => None,
    }
}

/// @brief 구분자를 확정한 뒤에만 CSV 원문의 열 이름을 조회한다.
pub(super) fn column_names(raw: &[u8], separator: &str) -> Result<Vec<String>>
{
    let delimiter = selected_delimiter(separator).ok_or(Error::Schema("CSV 구분자를 지정하세요."))?;
    let source = TextSource::read(raw).map_err(problem_error)?;
    let (line,first) = source.lines.into_iter().find(|(_,text)| !text.trim().is_empty())
        .ok_or(Error::Schema("CSV에서 열 이름 행을 찾을 수 없습니다."))?;
    let mut row = Row::default();
    row.read(first,delimiter,line).map_err(problem_error)?;
    if row.state == FieldState::Quoted
    {
        return Err(problem_error(quote_error(line)));
    }
    checked_header(row.finish(),line).map_err(problem_error)
}

fn checked_header(header: Vec<String>, line: usize) -> Candidate<Vec<String>>
{
    if !(1..=MAX_COLUMNS).contains(&header.len()) || header.iter().any(|cell| {
        cell.chars().count() > 256 || cell.chars().any(|ch| ch < ' ')
    })
    {
        return Err(text::file_error("E_SCHEMA", "CSV 헤더의 길이 또는 제어 문자가 지원 범위를 벗어납니다.", line));
    }
    Ok(header)
}

struct Mapping<'a>
{
    delimiter: char,
    header: bool,
    frequency_column: usize,
    frequency_scale: f64,
    kind: &'a str,
    unit: &'a str,
    format: ComplexFormat,
    ports: usize,
    pairs: Vec<[usize; 2]>,
    used: BTreeSet<usize>,
    reference: Option<&'a [Value]>,
}

impl<'a> Mapping<'a>
{
    fn parse(value: &'a Value) -> Candidate<Self>
    {
        let valid = value.as_object().is_some_and(|map| REQUIRED.iter().all(|key| map.contains_key(*key))
            && map.keys().all(|key| key == "z0_ohm" || REQUIRED.contains(&key.as_str())));
        if !valid
        {
            return Err(Problem::new("E_SCHEMA", "CSV 열 대응 필드가 누락되거나 알 수 없는 필드가 있습니다.", "mapping"));
        }
        let delimiter = value["delimiter"].as_str().and_then(selected_delimiter);
        let (Some(delimiter),Some(header)) = (delimiter,value["header"].as_bool()) else
        {
            return Err(Problem::new("E_SCHEMA", "CSV 구분자와 header 여부를 명시해야 합니다.", "mapping"));
        };
        let ports = value["port_count"].as_u64().filter(|ports| (1..=MAX_PORTS as u64).contains(ports))
            .ok_or_else(|| Problem::new("E_RESOURCE", "CSV는 1~12포트를 지원합니다.", "mapping.port_count"))? as usize;
        let kind = value["parameter_kind"].as_str().unwrap_or_default();
        let unit = value["value_unit"].as_str().unwrap_or_default();
        if !matches!((kind,unit), ("S","1") | ("Z","ohm") | ("Y","S"))
        {
            return Err(Problem::new("E_UNIT", "CSV S/Z/Y와 단위 1/ohm/S가 일치해야 합니다.", "mapping.value_unit"));
        }
        let format = match value["complex_format"].as_str()
        {
            Some("RI") => Some(ComplexFormat::Ri),
            Some("MA") => Some(ComplexFormat::Ma),
            Some("DB") => Some(ComplexFormat::Db),
            _ => None,
        };
        let (Some(format), Some(frequency_scale)) = (format,value["frequency_unit"].as_str().and_then(text::frequency_scale)) else
        {
            return Err(Problem::new("E_SCHEMA", "CSV 복소 표현과 주파수 단위를 명시해야 합니다.", "mapping"));
        };
        let frequency_column = index(&value["frequency_column"], MAX_COLUMNS, "mapping.frequency_column")?;
        let mut used = BTreeSet::from([frequency_column]);
        let pairs = column_pairs(&value["pairs"], ports, &mut used)?;
        let ignored = value["ignored_columns"].as_array().filter(|rows| rows.len() <= MAX_COLUMNS)
            .ok_or_else(|| Problem::new("E_SCHEMA", "사용하지 않는 CSV 열을 명시해야 합니다.", "mapping.ignored_columns"))?;
        for column in ignored
        {
            let column = index(column, MAX_COLUMNS, "mapping.ignored_columns")?;
            if !used.insert(column)
            {
                return Err(Problem::new("E_SCHEMA", "무시 열이 중복되거나 사용하는 열과 겹칩니다.", "mapping.ignored_columns"));
            }
        }
        let reference = if value["z0_ohm"].is_null()
        {
            None
        }
        else
        {
            let entries = value["z0_ohm"].as_array().filter(|entries| entries.len() == ports)
                .ok_or_else(|| Problem::new("E_SCHEMA", "CSV Z0 입력은 포트별 실수 목록 또는 미정이어야 합니다.", "mapping.z0_ohm"))?;
            if entries.iter().any(|entry| !entry.as_f64().is_some_and(|number| number.is_finite() && number > 0.0))
            {
                return Err(Problem::new("E_SCHEMA", "CSV에 명시한 Z0는 양수 실수여야 합니다.", "mapping.z0_ohm"));
            }
            Some(entries.as_slice())
        };
        Ok(Self {delimiter,header,frequency_column,frequency_scale,kind,unit,format,ports,pairs,used,reference})
    }
}

fn index(value: &Value, max: usize, field: &'static str) -> Candidate<usize>
{
    value.as_u64().filter(|value| *value < max as u64).map(|index| index as usize)
        .ok_or_else(|| Problem::new("E_SCHEMA", "인덱스가 현재 열/포트 범위를 벗어납니다.", field))
}

fn column_pairs(value: &Value, ports: usize, used: &mut BTreeSet<usize>) -> Candidate<Vec<[usize; 2]>>
{
    let pairs = value.as_array().filter(|values| values.len() == ports * ports)
        .ok_or_else(|| Problem::new("E_SCHEMA", "포트 행렬의 모든 복소 열 쌍을 명시해야 합니다.", "mapping.pairs"))?;
    let mut resolved = vec![None; ports * ports];
    for pair in pairs
    {
        let keys = ["row","column","first_column","second_column"];
        if !pair.as_object().is_some_and(|fields| fields.len() == keys.len() && keys.iter().all(|key| fields.contains_key(*key)))
        {
            return Err(Problem::new("E_SCHEMA", "복소 열 쌍의 필드가 잘못되었습니다.", "mapping.pairs"));
        }
        let row = index(&pair["row"],ports,"mapping.pairs.row")?;
        let column = index(&pair["column"],ports,"mapping.pairs.column")?;
        let cell = &mut resolved[row * ports + column];
        if cell.is_some()
        {
            return Err(Problem::new("E_SCHEMA", "행렬 원소가 중복 대응되었습니다.", "mapping.pairs"));
        }
        let first = index(&pair["first_column"],MAX_COLUMNS,"mapping.pairs.first_column")?;
        let second = index(&pair["second_column"],MAX_COLUMNS,"mapping.pairs.second_column")?;
        if !used.insert(first) || !used.insert(second)
        {
            return Err(Problem::new("E_SCHEMA", "같은 CSV 열을 두 값에 대응할 수 없습니다.", "mapping.pairs"));
        }
        *cell = Some([first,second]);
    }
    Ok(resolved.into_iter().flatten().collect())
}

/// @brief 일치하는 명시 대응으로 열을 복소 행렬로 옮기고 UTF-8 원문 출처를 기록한다.
pub(super) fn parse(raw: &[u8], declarations: &Value) -> Candidate<Value>
{
    let mapping = Mapping::parse(declarations)?;
    let TextSource {lines,mut metadata} = TextSource::read(raw)?;
    let mut lines = lines.into_iter().filter(|(_,line)| !line.trim().is_empty()).enumerate();
    let mut frequencies = Vec::new();
    let mut matrices = Vec::new();
    let mut headers = Vec::new();
    let mut width = None;
    while let Some((record,(line,text))) = lines.next()
    {
        let mut row = Row::default();
        row.read(text, mapping.delimiter, record + 1)?;
        if row.state == FieldState::Quoted
        {
            let mut end = record + 1;
            for (reader_line,(_,continued)) in lines.by_ref()
            {
                end = reader_line + 1;
                row.read(continued, mapping.delimiter, end)?;
                if row.state != FieldState::Quoted
                {
                    return Err(text::file_error("E_UNSUPPORTED", "현재 CSV profile은 따옴표 안의 여러 줄 필드를 지원하지 않습니다.", line));
                }
            }
            return Err(quote_error(end));
        }
        let row = row.finish();
        if let Some(expected) = width
        {
            if row.len() != expected
            {
                return Err(text::file_error("E_SCHEMA", "CSV 행의 열 개수가 달라졌습니다.", line));
            }
        }
        else
        {
            if !(1..=MAX_COLUMNS).contains(&row.len()) || !mapping.used.iter().copied().eq(0..row.len())
            {
                return Err(Problem::new("E_SCHEMA", "모든 CSV 열은 값 또는 무시 열로 정확히 한 번 대응해야 합니다.", "mapping").at(line));
            }
            width = Some(row.len());
        }
        if mapping.header && record == 0
        {
            headers = checked_header(row,line)?;
            continue;
        }
        if frequencies.len() == MAX_SAMPLES
        {
            return Err(text::file_error("E_RESOURCE", "1001개 CSV 표본 상한을 초과했습니다.", line));
        }
        frequencies.push(text::frequency(row[mapping.frequency_column].trim(),mapping.frequency_scale,frequencies.last().copied(),line)?);
        let mut matrix = vec![vec![[0.0; 2]; mapping.ports]; mapping.ports];
        for (cell, [first,second]) in mapping.pairs.iter().copied().enumerate()
        {
            matrix[cell / mapping.ports][cell % mapping.ports] =
                text::complex_pair([row[first].trim(),row[second].trim()],mapping.format,line)?;
        }
        matrices.push(matrix);
    }
    let mut stored = declarations.clone();
    if mapping.delimiter == '\t'
    {
        stored["delimiter"] = json!("\\t");
    }
    let profile = json!({"profile":"rfad.network-csv/0.1","format":"csv","mapping":stored,
        "mapping_encoding":"tab_delimiter_as_backslash_t","column_names":headers,"column_count":width,
        "phase_unit":(!matches!(mapping.format, ComplexFormat::Ri)).then_some("deg"),
        "reference_origin":if mapping.reference.is_some() {"user_mapping"} else {"missing"}});
    metadata.as_object_mut().expect("CSV 원문 출처가 객체여야 합니다.")
        .extend(profile.as_object().expect("CSV 해석 정보가 객체여야 합니다.").clone());
    text::dataset(mapping.kind,mapping.unit,frequencies,matrices,mapping.reference,metadata,false)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum FieldState
{
    #[default]
    Start,
    Plain,
    Quoted,
    Closed,
}

#[derive(Default)]
struct Row
{
    fields: Vec<String>,
    field: String,
    state: FieldState,
}

impl Row
{
    fn read(&mut self, text: &str, delimiter: char, line: usize) -> Candidate<()>
    {
        for ch in text.chars()
        {
            match (self.state,ch)
            {
                (FieldState::Start,'"') => self.state = FieldState::Quoted,
                (FieldState::Quoted,'"') => self.state = FieldState::Closed,
                (FieldState::Closed,'"') =>
                {
                    self.field.push('"');
                    self.state = FieldState::Quoted;
                }
                (FieldState::Quoted,_) => self.field.push(ch),
                (_,ch) if ch == delimiter =>
                {
                    self.fields.push(std::mem::take(&mut self.field));
                    self.state = FieldState::Start;
                }
                (FieldState::Closed,_) => return Err(quote_error(line)),
                _ =>
                {
                    self.field.push(ch);
                    self.state = FieldState::Plain;
                }
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Vec<String>
    {
        self.fields.push(self.field);
        self.fields
    }
}

fn quote_error(line: usize) -> Problem
{
    text::file_error("E_SCHEMA", "CSV 따옴표 또는 구분자 구문이 잘못되었습니다.", line)
}

/// @brief 공정 CSV에 동일한 따옴표 해석을 적용하고 원래 행 경계를 유지한다.
pub(in crate::project) fn process_csv_rows(text: &str, max_rows: usize) -> Result<Vec<Vec<String>>>
{
    let mut remaining = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut record = Row::default();
    let mut rows = Vec::new();
    let mut physical_line = 1;
    while !remaining.is_empty()
    {
        let end = remaining.find(['\r','\n']).unwrap_or(remaining.len());
        let line = &remaining[..end];
        let tail = &remaining[end..];
        let newline = if tail.starts_with("\r\n") { "\r\n" } else if tail.starts_with('\r') { "\r" }
            else if tail.starts_with('\n') { "\n" } else { "" };
        remaining = &tail[newline.len()..];
        if line.is_empty() && record.state == FieldState::Start
        {
            rows.push(Vec::new());
        }
        else
        {
            record.read(line,',',physical_line).map_err(problem_error)?;
            if record.state == FieldState::Quoted
            {
                record.field.push_str(newline);
            }
            else
            {
                rows.push(std::mem::take(&mut record).finish());
            }
        }
        if rows.len() > max_rows
        {
            return Err(Error::Schema("표본이 10000개를 초과합니다."));
        }
        physical_line += 1;
    }
    if record.state == FieldState::Quoted
    {
        return Err(problem_error(quote_error(physical_line)));
    }
    Ok(rows)
}
