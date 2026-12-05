//! @brief KiCad 교환에 쓰는 유한 S-expression의 값과 서로 독립적인 인코딩·읽기다.

use crate::{Error, Result};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_NODES: usize = 200_000;
const MAX_DEPTH: usize = 64;
const MAX_TEXT: usize = 8192;

#[derive(Debug, PartialEq)]
pub(super) enum Node
{
    Symbol(String),
    Quoted(String),
    List(Vec<Node>),
}

impl From<&str> for Node
{
    fn from(value: &str) -> Self
    {
        Self::Symbol(value.to_owned())
    }
}

impl Node
{
    /// @brief 제어 문자와 길이 상한을 검사한 이름을 인용 문자열로 보존한다.
    pub(super) fn quoted(value: &str) -> Result<Self>
    {
        if value.chars().count() > MAX_TEXT || value.chars().any(|c| c < ' ' && !matches!(c,'\t' | '\r' | '\n'))
        {
            return Err(Error::Schema("KiCad 문자열에 허용되지 않는 제어 문자 또는 길이가 있습니다."));
        }
        Ok(Self::Quoted(value.to_owned()))
    }

    /// @brief 숫자를 1 nm 좌표 격자로 양자화하며 영을 한 표현으로 고정한다.
    pub(super) fn decimal(value: f64) -> Result<Self>
    {
        if !value.is_finite() || value.abs() > 1e6
        {
            return Err(Error::Resource("KiCad 출력 수치가 유한 범위를 벗어났습니다."));
        }
        let fixed = format!("{value:.6}");
        let compact = fixed.trim_end_matches('0').trim_end_matches('.');
        Ok(Self::from(if compact == "-0" {"0"} else {compact}))
    }

    /// @brief 정수 코드를 형식의 문법 토큰으로 기록한다.
    pub(super) fn integer(value: usize) -> Self
    {
        Self::Symbol(value.to_string())
    }

    /// @brief 파일을 발행하기 전에 독립 읽기와 같은 깊이·노드 상한을 적용한다.
    pub(super) fn validate_size(&self) -> Result<()>
    {
        let mut count = 0;
        self.count_nodes(0,&mut count)
    }

    fn count_nodes(&self, depth: usize, count: &mut usize) -> Result<()>
    {
        *count += 1;
        if depth >= MAX_DEPTH || *count > MAX_NODES
        {
            return Err(Error::Resource("KiCad 모델의 노드 수 또는 깊이가 읽기 상한을 초과했습니다."));
        }
        if let Self::List(nodes) = self
        {
            for node in nodes
            {
                node.count_nodes(depth+1,count)?;
            }
        }
        Ok(())
    }

    /// @brief 모든 이름의 escape 및 숫자 문법을 유지하면서 보드 최상위 목록을 저장한다.
    pub(super) fn encode(&self) -> Result<Vec<u8>>
    {
        let Self::List(root) = self else
        {
            return Err(Error::Integrity("KiCad 최상위 보드 식은 목록이어야 합니다."));
        };
        let mut output = String::from("(");
        for (index,node) in root.iter().enumerate()
        {
            if index > 0
            {
                output.push_str("\n  ");
            }
            node.write(&mut output);
            if output.len() > MAX_BYTES
            {
                return Err(Error::Resource("KiCad 출력 바이트가 파일 상한을 초과했습니다."));
            }
        }
        output.push_str("\n)\n");
        if output.len() > MAX_BYTES
        {
            return Err(Error::Resource("KiCad 출력 바이트가 파일 상한을 초과했습니다."));
        }
        Ok(output.into_bytes())
    }

    fn write(&self, output: &mut String)
    {
        match self
        {
            Self::Symbol(value) => output.push_str(value),
            Self::Quoted(value) =>
            {
                output.push('"');
                for ch in value.chars()
                {
                    match ch
                    {
                        '"' => output.push_str("\\\""),
                        '\\' => output.push_str("\\\\"),
                        '\n' => output.push_str("\\n"),
                        '\r' => output.push_str("\\r"),
                        '\t' => output.push_str("\\t"),
                        ch => output.push(ch),
                    }
                }
                output.push('"');
            }
            Self::List(nodes) =>
            {
                output.push('(');
                for (index,node) in nodes.iter().enumerate()
                {
                    if index > 0
                    {
                        output.push(' ');
                    }
                    node.write(output);
                }
                output.push(')');
            }
        }
    }
}

pub(super) fn parse(raw: &[u8]) -> Result<(Node,usize)>
{
    if raw.is_empty() || raw.len() > MAX_BYTES
    {
        return Err(Error::Resource("KiCad 입력 바이트가 읽기 상한을 벗어났습니다."));
    }
    let text = std::str::from_utf8(raw).map_err(|_| Error::Schema("KiCad 파일은 UTF-8이어야 합니다."))?;
    let mut parser = Parser {text:text.trim_start_matches('\u{feff}').chars().peekable(),count:0};
    let root = parser.read(0)?;
    parser.skip();
    if !matches!(root,Node::List(_)) || parser.text.peek().is_some()
    {
        return Err(Error::Schema("KiCad 파일은 최상위 목록 하나여야 합니다."));
    }
    Ok((root,parser.count))
}

struct Parser<'a>
{
    text: std::iter::Peekable<std::str::Chars<'a>>,
    count: usize,
}

impl Parser<'_>
{
    /// @brief 쓰기 형식과 별개로 공백과 주석을 읽고 문법 경계를 검사한다.
    fn skip(&mut self)
    {
        while let Some(&ch) = self.text.peek()
        {
            if ch.is_whitespace()
            {
                self.text.next();
            }
            else if ch == ';'
            {
                self.text.by_ref().find(|&ch| ch == '\n');
            }
            else
            {
                break;
            }
        }
    }

    fn read(&mut self, depth: usize) -> Result<Node>
    {
        self.count += 1;
        if self.count > MAX_NODES || depth >= MAX_DEPTH
        {
            return Err(Error::Resource("KiCad 식의 노드 수 또는 깊이가 읽기 상한을 초과했습니다."));
        }
        self.skip();
        match self.text.peek().copied()
        {
            Some('(') =>
            {
                self.text.next();
                let mut values = vec![self.read(depth+1)?];
                loop
                {
                    self.skip();
                    if self.text.next_if_eq(&')').is_some()
                    {
                        break;
                    }
                    values.push(self.read(depth+1)?);
                }
                Ok(Node::List(values))
            }
            Some('"') => self.string(),
            Some(ch) if !delimiter(ch) =>
            {
                let mut value = String::new();
                while let Some(ch) = self.text.next_if(|&ch| !delimiter(ch))
                {
                    if value.len() >= MAX_TEXT || ch.is_control()
                    {
                        return Err(Error::Schema("KiCad 문법 토큰의 길이 또는 문자가 다릅니다."));
                    }
                    value.push(ch);
                }
                Ok(Node::Symbol(value))
            }
            _ => Err(Error::Schema("KiCad 괄호 또는 토큰을 읽을 수 없습니다.")),
        }
    }

    fn string(&mut self) -> Result<Node>
    {
        self.text.next();
        let mut value = String::new();
        for index in 0..=MAX_TEXT
        {
            let next = self.text.next().ok_or(Error::Schema("KiCad 문자열이 닫히지 않았습니다."))?;
            if next == '"'
            {
                return Node::quoted(&value);
            }
            if index == MAX_TEXT
            {
                return Err(Error::Resource("KiCad 문자열 길이가 읽기 상한을 초과했습니다."));
            }
            let ch = if next == '\\'
            {
                match self.text.next()
                {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some(ch @ ('\\' | '"')) => ch,
                    _ => return Err(Error::Schema("KiCad 문자열에 등록되지 않은 escape가 있습니다.")),
                }
            }
            else
            {
                next
            };
            value.push(ch);
        }
        Err(Error::Resource("KiCad 문자열 길이가 읽기 상한을 초과했습니다."))
    }
}

fn delimiter(ch: char) -> bool
{
    ch.is_whitespace() || matches!(ch,'(' | ')' | '"' | ';')
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 한글 원본명과 인용 문자를 유지하고 복수 식과 미등록 escape를 거절한다.
    #[test]
    fn reads_quoted_kicad_names_and_rejects_bad_framing()
    {
        let root = Node::List(vec![Node::from("kicad_pcb"),Node::quoted("한글 \"신호\"\\경로\n탭\t").unwrap()]);
        assert_eq!(parse(&root.encode().unwrap()).unwrap().0,root);
        assert!(parse(br#"(kicad_pcb "broken\z")"#).is_err());
        assert!(parse(b"(kicad_pcb) (other)").is_err());
        assert!(parse(b"(kicad_pcb (version 10)").is_err());
        assert!(parse(b"()").is_err());
    }
}
