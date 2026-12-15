//! @brief 자체 생성한 인계 보고서만 텍스트와 표로 표시한다. 링크와 HTML은 실행하지 않는다.

use super::*;
use crate::result_view::table_with_cells;
use gpui::FontWeight;

/// @brief 코어가 인용한 특수 문자와 HTML 문자 참조만 한 번 해제한다.
fn unquote(source: &str) -> String
{
    let mut text = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next()
    {
        if ch == '\\' && matches!(chars.peek(), Some('\\' | '|' | '`' | '[' | ']'))
        {
            if let Some(literal) = chars.next()
            {
                text.push(literal);
            }
        }
        else
        {
            text.push(ch);
        }
    }
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// @brief 이름에 포함된 세로줄은 열 경계로 처리하지 않는다.
fn cells(line: &str) -> Option<Vec<String>>
{
    let body = line.strip_prefix('|')?.strip_suffix('|')?;
    let mut quoted = false;
    let mut fields = Vec::new();
    let mut start = 0;
    for (pos, ch) in body.char_indices()
    {
        if ch == '|' && !quoted
        {
            fields.push(unquote(body[start..pos].trim()));
            start = pos + 1;
        }
        quoted = ch == '\\' && !quoted;
    }
    fields.push(unquote(body[start..].trim()));
    Some(fields)
}

/// @brief 사용자 이름은 그대로 두고 근거 표의 종류와 상태 코드만 풀어 쓴다.
fn translate_evidence(row: &mut [String])
{
    let [kind, _, status, copy] = row else
    {
        return;
    };
    *kind = evidence::kind_label(&Value::String(kind.clone())).to_owned();
    *status = evidence::evidence_status(&Value::String(status.clone())).to_owned();
    let meaning = match copy.as_str()
    {
        "included" => "포함",
        "no_file_record" => "파일 기록 없음",
        "registered_reference_only" => "참조만 등록",
        "external_storage_reference_only" => "외부 참조",
        _ => return,
    };
    *copy = meaning.to_owned();
}

/// @brief 제목과 코드로 인용한 식별자를 원문 줄 번호에 연결한다.
fn paragraph(number: usize, line: &str) -> Stateful<Div>
{
    let id = format!("handoff-report-line-{number}");
    for prefix in ["# ", "## ", "### "]
    {
        if let Some(heading) = line.strip_prefix(prefix)
        {
            return label(id, unquote(heading)).font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0x183554)).py_1()
                .when(prefix == "# ", |title| title.text_lg());
        }
    }
    if line == "제작 및 실측 검증 미확립"
    {
        return label(id, line.to_owned()).bg(rgb(0xfff6e8)).text_color(rgb(0x87430b)).p_2();
    }
    if let Some(note) = line.strip_prefix("- ")
    {
        return label(id, format!("•  {}", unquote(note)));
    }
    for prefix in ["개정 ", "스냅샷 ", "내용 SHA256 "]
    {
        if let Some(code) = line.strip_prefix(prefix)
            .and_then(|s| s.strip_prefix('`')).and_then(|s| s.strip_suffix('`'))
        {
            return label(id, format!("{prefix}{code}"));
        }
    }
    label(id, unquote(line))
}

const EVIDENCE: &str = "| 종류 | 이름 | 기록 상태 | 파일 사본 |";

/// @brief 쪽이 바뀌어도 같은 근거 표의 데이터 행만 원문 줄 번호로 연결한다.
pub(super) fn evidence_lines(markdown: &str, start: usize) -> Vec<usize>
{
    let mut header = None;
    let mut numbers = Vec::new();
    for (index, line) in markdown.lines().take(start + REPORT_PAGE).enumerate()
    {
        if !line.starts_with('|')
        {
            header = None;
            continue;
        }
        let (first, evidence) = *header.get_or_insert((index, line == EVIDENCE));
        if evidence && index >= first + 2 && index >= start
            && cells(line).is_some_and(|row| row.len() == 4)
        {
            numbers.push(index + 1);
        }
    }
    numbers
}

/// @brief 출력용 원문과 같은 페이지를 표시하고 표가 나뉘면 다음 페이지에도 열 이름을 넣는다.
pub(super) fn render(
    markdown: &str, start: usize, end: usize, links: &navigation::Links,
    form: &HandoffView, cx: &mut Context<Workspace>,
) -> Div
{
    let mut body = div().min_w_0().flex().flex_col().gap_1();
    let lines = markdown.lines().take(end).collect::<Vec<_>>();
    let mut index = start;
    while index < lines.len()
    {
        let current = lines[index];
        if current.starts_with('|')
        {
            let mut first = index;
            while first > 0 && lines[first - 1].starts_with('|')
            {
                first -= 1;
            }
            let schema = match lines[first]
            {
                EVIDENCE => Some(("인계 근거", &["종류", "이름", "기록 상태", "파일 사본"][..], &[2, 9, 3, 4][..])),
                "| 해석 조건 | 당시 값 |" => Some(("해석 조건", &["해석 조건", "당시 값"][..], &[2, 5][..])),
                _ => None,
            };
            if let Some((title, columns, spans)) = schema
            {
                let mut entries = Vec::new();
                let mut next = index;
                while next < lines.len() && lines[next].starts_with('|')
                {
                    if next >= first + 2
                    {
                        let Some(mut row) = cells(lines[next]).filter(|row| row.len() == columns.len()) else
                        {
                            break;
                        };
                        translate_evidence(&mut row);
                        entries.push((format!("handoff-row-{}", next + 1), row));
                    }
                    next += 1;
                }
                if next > index
                {
                    let block = format!("handoff-table-{}", first + 1);
                    let base = index.max(first + 2) + 1;
                    let names = entries.iter().map(|(_, row)| row[1].clone()).collect::<Vec<_>>();
                    let table = table_with_cells("handoff-report-table", title, columns, spans, entries,
                        |row, line| links.row(base + row, line, form),
                        |row, column, cell| links.cell(base + row, column, &names[row], cell, form, cx));
                    body = body.child(div().id(block.clone()).min_w_0().child(table.accessibility_id(block)));
                    index = next;
                    continue;
                }
            }
        }
        index += 1;
        if !current.trim().is_empty()
        {
            body = body.child(paragraph(index, current));
        }
    }
    body
}

#[cfg(test)]
mod tests
{
    use super::{EVIDENCE, cells, evidence_lines, translate_evidence, unquote};

    /// @brief 줄 번호는 공백과 구분선을 포함하며 다음 쪽의 첫 데이터도 앞쪽 표 머리를 사용한다.
    #[test]
    fn evidence_rows_keep_physical_numbers_across_pages()
    {
        let row = r"| output | 같은 이름 \| 한글 | completed | included |";
        let body = format!("{}{EVIDENCE}\n| --- | --- | --- | --- |\n{row}\n{row}\n| 열 부족 |\n\n\
            | 해석 조건 | 당시 값 |\n| --- | --- |\n| 조건 | 값 |\n", "\n".repeat(27));
        assert_eq!(evidence_lines(&body, 0), [30]);
        assert_eq!(evidence_lines(&body, 30), [31]);
        assert!(evidence_lines(&body, 60).is_empty());
    }

    /// @brief 이름이 상태 코드와 같아도 보존하고 알 수 없는 새 코드도 임의로 번역하지 않는다.
    #[test]
    fn evidence_terms_are_scoped_to_their_columns()
    {
        let mut row = cells("| snapshot | recorded | sealed | included |").unwrap();
        translate_evidence(&mut row);
        assert_eq!(row, ["설계 원본", "recorded", "봉인", "포함"]);
        let mut row = cells("| extra | target | pending | later |").unwrap();
        translate_evidence(&mut row);
        assert_eq!(row, ["extra", "target", "pending", "later"]);
        let mut setting = cells("| network | completed |").unwrap();
        translate_evidence(&mut setting);
        assert_eq!(setting, ["network", "completed"]);
    }

    /// @brief 묶음 안의 원문 이름에 포함된 역슬래시와 인용한 열 문자를 구분한다.
    #[test]
    fn escaped_delimiters_stay_in_one_column()
    {
        let row = cells(r"| snapshot | 원래 설계 \| 검증 &lt;기록&gt; | sealed | included |").unwrap();
        assert_eq!(row, ["snapshot", "원래 설계 | 검증 <기록>", "sealed", "included"]);
        assert_eq!(cells(r"| A\\| B |").unwrap(), ["A\\", "B"]);
        assert_eq!(cells(r"| A\\\| B |").unwrap(), [r"A\| B"]);
        assert_eq!(cells("표 밖 | 문장"), None);
    }

    /// @brief 문자열로 쓴 문자 참조와 비표준 이스케이프를 임의로 바꾸지 않는다.
    #[test]
    fn literal_entities_and_paths_are_preserved()
    {
        assert_eq!(unquote(r"\[문헌\] &amp;lt; &lt;검토&gt;"), "[문헌] &lt; <검토>");
        assert_eq!(unquote(r"C:\설계\원문"), r"C:\설계\원문");
    }
}
