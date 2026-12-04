//! @brief Touchstone 1.0, 2.0, 2.1의 S Full 자료와 옵션 출처를 해석한다.

use super::{Candidate, Problem};
use super::text::{self, ComplexFormat, Matrix, TextSource, MAX_PORTS, MAX_SAMPLES};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const SPECIFICATION: &str = "https://www.ibis.org/touchstone_ver2.1/touchstone_ver2_1.pdf";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum OptionKey
{
    Complex,
    Frequency,
    Kind,
    Reference,
}

struct Options
{
    unit: &'static str,
    scale: f64,
    format: ComplexFormat,
    resistance: f64,
    explicit: BTreeSet<OptionKey>,
}

impl Options
{
    fn parse(line: TextLine<'_>) -> Candidate<Self>
    {
        let mut options = Self {unit:"GHz",scale:1e9,format:ComplexFormat::Ma,resistance:50.0,explicit:BTreeSet::new()};
        let mut tokens = line.text[1..].split_ascii_whitespace();
        while let Some(token) = tokens.next()
        {
            let key = match token.to_ascii_uppercase().as_str()
            {
                "HZ" => options.set_frequency("HZ", 1.0),
                "KHZ" => options.set_frequency("KHZ", 1e3),
                "MHZ" => options.set_frequency("MHZ", 1e6),
                "GHZ" => options.set_frequency("GHZ", 1e9),
                "RI" => options.set_format(ComplexFormat::Ri),
                "MA" => options.set_format(ComplexFormat::Ma),
                "DB" => options.set_format(ComplexFormat::Db),
                "S" => OptionKey::Kind,
                "Z" | "Y" | "H" | "G" => return Err(line.error("E_UNSUPPORTED",
                    "이 Touchstone profile은 S만 지원합니다. Z/Y의 버전별 정규화는 추정하지 않습니다.")),
                "R" =>
                {
                    let token = tokens.next().ok_or_else(|| line.error("E_SCHEMA", "R 뒤에 양수 기준 저항이 필요합니다."))?;
                    options.resistance = positive(token, line)?;
                    OptionKey::Reference
                }
                _ => return Err(line.error("E_UNSUPPORTED", "미지원 옵션입니다. 1.1의 포트별 R 구문은 현재 지원하지 않습니다.")),
            };
            if !options.explicit.insert(key)
            {
                return Err(line.error("E_SCHEMA", "Touchstone 옵션이 중복되었습니다."));
            }
        }
        Ok(options)
    }

    fn set_frequency(&mut self, unit: &'static str, scale: f64) -> OptionKey
    {
        self.unit = unit;
        self.scale = scale;
        OptionKey::Frequency
    }

    fn set_format(&mut self, format: ComplexFormat) -> OptionKey
    {
        self.format = format;
        OptionKey::Complex
    }

    fn metadata(&self) -> Value
    {
        let defaulted = [(OptionKey::Complex,"complex_format"), (OptionKey::Frequency,"frequency_unit"),
            (OptionKey::Kind,"parameter_kind"), (OptionKey::Reference,"reference_ohm")];
        let defaulted: Vec<_> = defaulted.into_iter().filter_map(|(key, name)| (!self.explicit.contains(&key)).then_some(name)).collect();
        json!({"frequency_unit":self.unit,"parameter_kind":"S","complex_format":self.format.symbol(),
            "reference_ohm":self.resistance,"defaulted_options":defaulted})
    }
}

#[derive(Clone, Copy)]
struct TextLine<'a>
{
    number: usize,
    text: &'a str,
    starts_at_first_column: bool,
}

impl<'a> TextLine<'a>
{
    fn error(&self, code: &'static str, message: &'static str) -> Problem
    {
        Problem::new(code, message, "file").at(self.number)
    }

    fn keyword(self) -> Candidate<(String, &'a str)>
    {
        let broken = || self.error("E_SCHEMA", "Touchstone 키워드의 열 또는 괄호 구문이 잘못되었습니다.");
        let (key, tail) = self.text.strip_prefix('[').and_then(|text| text.split_once(']')).ok_or_else(broken)?;
        if !self.starts_at_first_column || key.is_empty() || key.trim() != key || key.contains('[')
            || (!tail.is_empty() && !tail.starts_with([' ', '\t']))
        {
            return Err(broken());
        }
        Ok((key.to_ascii_lowercase(), tail.trim()))
    }
}

struct Header
{
    ports: usize,
    total: Option<usize>,
    column_major_two_port: bool,
    resistance: Vec<f64>,
    reference_origin: &'static str,
}

impl Header
{
    fn parse(lines: &mut std::iter::Peekable<std::vec::IntoIter<TextLine<'_>>>, name: &str, version: &str,
        options_line: TextLine<'_>, options: &Options) -> Candidate<Self>
    {
        let suffix = name.rsplit_once('.').and_then(|(_, suffix)| {
            let suffix = suffix.as_bytes();
            if suffix.len() > 2 && suffix[0].eq_ignore_ascii_case(&b's') && suffix[suffix.len()-1].eq_ignore_ascii_case(&b'p')
                && suffix[1..suffix.len()-1].iter().all(u8::is_ascii_digit)
            {
                return std::str::from_utf8(&suffix[1..suffix.len()-1]).ok();
            }
            None
        });
        let reference_origin = if options.explicit.contains(&OptionKey::Reference) {"option_line"} else {"spec_default"};
        if version == "1.0"
        {
            let suffix = suffix.ok_or_else(|| Problem::new("E_UNSUPPORTED",
                "1.0 profile은 포트 수가 명시된 .sNp 파일 이름이 필요합니다.", "file_name"))?;
            let ports = count(suffix, MAX_PORTS, options_line)?;
            return Ok(Self {ports,total:None,column_major_two_port:true,resistance:vec![options.resistance; ports],reference_origin});
        }

        let Some(first) = lines.next() else
        {
            return Err(Problem::new("E_SCHEMA", "[Network Data]가 없습니다.", "file"));
        };
        let (key, value) = first.keyword()?;
        if key != "number of ports"
        {
            return Err(first.error("E_SCHEMA", "옵션 다음에는 [Number of Ports]가 필요합니다."));
        }
        let ports = count(value, MAX_PORTS, first)?;
        if suffix.is_some_and(|digits| digits.parse::<usize>().ok() != Some(ports))
        {
            return Err(Problem::new("E_SCHEMA", "파일 이름의 포트 수와 [Number of Ports]가 다릅니다.", "file_name"));
        }
        let mut header = Self {ports,total:None,column_major_two_port:true,resistance:vec![options.resistance; ports],reference_origin};
        let mut seen = BTreeSet::from([key]);
        while let Some(line) = lines.next()
        {
            let (key, value) = line.keyword()?;
            if !seen.insert(key.clone())
            {
                return Err(line.error("E_SCHEMA", "Touchstone 키워드가 중복되었습니다."));
            }
            match key.as_str()
            {
                "number of frequencies" => header.total = Some(count(value, MAX_SAMPLES, line)?),
                "two-port data order" =>
                {
                    if ports != 2 || !(value.eq_ignore_ascii_case("21_12") || value.eq_ignore_ascii_case("12_21"))
                    {
                        return Err(line.error("E_SCHEMA", "2포트의 21_12 또는 12_21 순서가 필요합니다."));
                    }
                    header.column_major_two_port = value.eq_ignore_ascii_case("21_12");
                }
                "matrix format" if value.eq_ignore_ascii_case("full") => {},
                "matrix format" => return Err(line.error("E_UNSUPPORTED", "현재 Touchstone profile은 Full 행렬만 지원합니다.")),
                "reference" =>
                {
                    let mut tokens = value.split_ascii_whitespace().collect::<Vec<_>>();
                    while tokens.len() < ports && lines.peek().is_some_and(|next| !next.text.starts_with(['[', '#']))
                    {
                        tokens.extend(lines.next().expect("검사한 Reference 줄이 필요합니다.").text.split_ascii_whitespace());
                    }
                    if tokens.len() != ports
                    {
                        return Err(line.error("E_SCHEMA", "[Reference]는 포트마다 하나의 양수 실수여야 합니다."));
                    }
                    header.resistance = tokens.into_iter().map(|token| positive(token, line)).collect::<Candidate<_>>()?;
                    header.reference_origin = "reference_keyword";
                }
                "network data" =>
                {
                    if !value.is_empty() || header.total.is_none() || (ports == 2 && !seen.contains("two-port data order"))
                    {
                        return Err(line.error("E_SCHEMA", "Network Data 전에 표본 수와 2포트 순서 선언이 필요합니다."));
                    }
                    return Ok(header);
                }
                _ => return Err(line.error("E_UNSUPPORTED", "미지원 Touchstone 키워드입니다. noise/mixed-mode/information은 읽지 않습니다.")),
            }
        }
        Err(Problem::new("E_SCHEMA", "[Network Data]가 없습니다.", "file"))
    }
}

/// @brief 유효한 원문 bytes를 행렬과 당시 파일 해석 정보로 투영한다.
pub(super) fn parse(raw: &[u8], name: &str) -> Candidate<Value>
{
    let source = TextSource::read(raw)?;
    let (lines, utf8_comments) = touchstone_lines(source.lines)?;
    let mut lines = lines.into_iter().peekable();
    let version = if lines.peek().is_some_and(|line| line.text.starts_with('['))
    {
        let line = lines.next().expect("버전 선언 줄이 필요합니다.");
        let (key, value) = line.keyword()?;
        if key != "version" || !matches!(value, "2.0" | "2.1")
        {
            return Err(line.error("E_UNSUPPORTED", "지원하는 첫 선언은 [Version] 2.0 또는 2.1입니다."));
        }
        value
    }
    else
    {
        "1.0"
    };
    let line = lines.next().filter(|line| line.text.starts_with('#'))
        .ok_or_else(|| Problem::new("E_SCHEMA", "Touchstone 옵션 행이 필요합니다.", "file"))?;
    let options = Options::parse(line)?;
    let header = Header::parse(&mut lines, name, version, line, &options)?;
    let (frequencies, matrices) = rows(lines, &options, &header)?;
    let ports = header.ports;
    let mut metadata = source.metadata;
    let interpretation = json!({"profile":"rfad.touchstone-s/0.1","format":"touchstone","file_name":name,"format_version":version,
        "options":options.metadata(),"two_port_order":(ports == 2).then_some(if header.column_major_two_port {"21_12"} else {"12_21"}),
        "reference_origin":header.reference_origin,"reference_ohm":header.resistance,"specification":SPECIFICATION,
        "utf8_comment_extension":utf8_comments});
    metadata.as_object_mut().expect("Touchstone 원문 출처가 객체여야 합니다.")
        .extend(interpretation.as_object().expect("Touchstone 해석 정보가 객체여야 합니다.").clone());
    let reference = header.resistance.into_iter().map(|value| json!(value)).collect::<Vec<_>>();
    text::dataset("S", "1", frequencies, matrices, Some(&reference), metadata, true)
}

fn rows<'a>(lines: impl Iterator<Item = TextLine<'a>>, options: &Options, header: &Header) -> Candidate<(Vec<f64>, Vec<Matrix>)>
{
    let mut frequencies = Vec::new();
    let mut matrices = Vec::new();
    let ports = header.ports;
    let width = 1 + 2 * ports * ports;
    let mut pending = Vec::with_capacity(width);
    let mut ended = false;
    for line in lines
    {
        if ended
        {
            return Err(line.error("E_SCHEMA", "[End] 뒤에 데이터가 있습니다."));
        }
        if line.text.starts_with('[')
        {
            let (key, value) = line.keyword()?;
            if header.total.is_some() && key == "end" && value.is_empty() && pending.is_empty()
            {
                ended = true;
                continue;
            }
            return Err(line.error("E_UNSUPPORTED", "미지원 구간 또는 불완전한 데이터입니다."));
        }
        if line.text.starts_with('#')
        {
            return Err(line.error("E_UNSUPPORTED", "현재 profile은 중복 옵션 행을 조용히 무시하지 않습니다."));
        }
        let tokens = line.text.split_ascii_whitespace();
        if header.total.is_none()
        {
            let allowed = if ports <= 2 {width} else {2 * ports + usize::from(pending.is_empty())};
            if tokens.clone().count() != allowed
            {
                return Err(line.error("E_UNSUPPORTED", "Touchstone 1.0의 주파수 및 포트별 행 길이가 다릅니다."));
            }
        }
        pending.extend(tokens.take(width + 1));
        if pending.len() > width
        {
            return Err(line.error("E_SCHEMA", "한 행에 다음 주파수 또는 초과 값이 있습니다."));
        }
        if pending.len() < width
        {
            continue;
        }
        if frequencies.len() == MAX_SAMPLES
        {
            return Err(line.error("E_RESOURCE", "1001개 표본 상한을 초과했습니다."));
        }
        let hz = text::frequency(pending[0], options.scale, frequencies.last().copied(), line.number)?;
        let mut matrix = vec![vec![[0.0; 2]; ports]; ports];
        for (index, columns) in pending[1..].chunks_exact(2).enumerate()
        {
            let (row, column) = if ports == 2 && header.column_major_two_port {(index % ports,index / ports)}
                else {(index / ports,index % ports)};
            matrix[row][column] = text::complex_pair([columns[0],columns[1]], options.format, line.number)?;
        }
        frequencies.push(hz);
        matrices.push(matrix);
        pending.clear();
    }
    if !pending.is_empty() || header.total.is_some_and(|total| !ended || total != frequencies.len())
    {
        return Err(Problem::new("E_SCHEMA", "표본 수, 불완전한 행 또는 [End]가 실제 데이터와 일치하지 않습니다.", "file"));
    }
    Ok((frequencies, matrices))
}

fn touchstone_lines(source: Vec<(usize, &str)>) -> Candidate<(Vec<TextLine<'_>>, bool)>
{
    let mut lines = Vec::new();
    let mut utf8_comments = false;
    for (number, original) in source
    {
        let (body, comment) = original.split_once('!').unwrap_or((original, ""));
        if !body.is_ascii()
        {
            return Err(Problem::new("E_SCHEMA", "Touchstone 데이터/키워드는 ASCII여야 합니다. UTF-8 확장은 주석에만 허용합니다.", "file").at(number));
        }
        utf8_comments |= !comment.is_ascii();
        let text = body.trim();
        if !text.is_empty()
        {
            lines.push(TextLine {number,text,starts_at_first_column:body.starts_with('[')});
        }
    }
    if lines.is_empty()
    {
        return Err(Problem::new("E_SCHEMA", "Touchstone 옵션과 자료가 없습니다.", "file"));
    }
    Ok((lines, utf8_comments))
}

fn count(token: &str, limit: usize, line: TextLine<'_>) -> Candidate<usize>
{
    if token.is_empty() || token.len() > 9 || !token.bytes().all(|value| value.is_ascii_digit())
    {
        return Err(line.error("E_SCHEMA", "양의 정수 개수가 필요합니다."));
    }
    token.parse::<usize>().ok().filter(|count| (1..=limit).contains(count))
        .ok_or_else(|| line.error("E_RESOURCE", "선언 개수가 현재 profile의 상한을 벗어납니다."))
}

fn positive(token: &str, line: TextLine<'_>) -> Candidate<f64>
{
    let value = text::number(token, line.number)?;
    if value <= 0.0
    {
        return Err(line.error("E_SCHEMA", "기준 저항은 양수여야 합니다."));
    }
    Ok(value)
}
