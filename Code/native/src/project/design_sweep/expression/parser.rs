//! @brief 공개 표현식의 제한된 문법과 Unicode 원문 위치를 확인한다.

use super::{ExpressionResult, Span, literal_unit};
use std::collections::BTreeSet;

const MAX_BYTES: usize = 4096;
const MAX_TOKENS: usize = 512;
const MAX_DEPTH: usize = 64;
const MAX_ARGUMENTS: usize = 32;

pub(super) const FUNCTIONS: &[&str] = &["sqrt","sin","cos","tan","atan2","abs","min","max","clamp"];
const KEYWORDS: &[&str] = &["False","None","True","and","as","assert","async","await","break","class",
    "continue","def","del","elif","else","except","finally","for","from","global","if","import","in",
    "is","lambda","nonlocal","not","or","pass","raise","return","try","while","with","yield"];

#[derive(Clone,Copy,PartialEq,Eq)]
enum TokenType
{
    Number,
    Name,
    Operator,
    End,
}

#[derive(Clone)]
struct Token
{
    kind: TokenType,
    text: String,
    span: Span,
}

#[derive(Clone,Copy,Eq,PartialEq)]
pub(super) enum NodeType
{
    Number,
    Unit,
    Constant,
    Variable,
    Unary,
    Binary,
    Call,
}

pub(super) struct Node
{
    pub kind: NodeType,
    pub text: String,
    pub span: Span,
    pub children: Vec<Node>,
}

impl Node
{
    pub(super) fn parse(text: &str) -> ExpressionResult<Self>
    {
        let mut parser = Parser {tokens:tokenize(text)?,index:0,nodes:0};
        let root = parser.sum(0)?;
        let current = &parser.tokens[parser.index];
        if current.kind != TokenType::End
        {
            return Err(current.span.schema("연산자 또는 표현식 끝이 필요합니다."));
        }
        let mut pending = vec![(&root,0)];
        while let Some((node,depth)) = pending.pop()
        {
            if depth > MAX_DEPTH
            {
                return Err(node.span.error("E_RESOURCE","표현식 평가 트리의 깊이가 64를 초과합니다."));
            }
            pending.extend(node.children.iter().map(|child| (child,depth+1)));
        }
        Ok(root)
    }

    pub(super) fn dependencies(&self) -> BTreeSet<&str>
    {
        let mut found = BTreeSet::new();
        let mut pending = vec![self];
        while let Some(node) = pending.pop()
        {
            if node.kind == NodeType::Variable
            {
                found.insert(node.text.as_str());
            }
            pending.extend(&node.children);
        }
        found
    }
}

pub(super) fn variable_name(text: &str) -> bool
{
    let mut chars = text.chars();
    chars.next().is_some_and(|first| first == '_' || unicode_ident::is_xid_start(first))
        && chars.all(unicode_ident::is_xid_continue)
        && !FUNCTIONS.contains(&text) && !KEYWORDS.contains(&text)
        && !matches!(text,"pi" | "c0") && literal_unit(text).is_none()
}

fn tokenize(text: &str) -> ExpressionResult<Vec<Token>>
{
    let zero = Span::default();
    if text.len() > MAX_BYTES
    {
        return Err(zero.error("E_RESOURCE","표현식은 UTF-8 4096 bytes 이내여야 합니다."));
    }
    if text.trim().is_empty()
    {
        return Err(zero.schema("표현식이 비어 있습니다."));
    }
    let chars: Vec<_> = text.chars().collect();
    let mut position = 0;
    let mut tokens = Vec::new();
    while let Some(&first) = chars.get(position)
    {
        if first.is_whitespace()
        {
            position += 1;
            continue;
        }
        let start = position;
        let kind = if chars[position..].starts_with(&['S','/','m'])
            && chars.get(position+3).is_none_or(|next| !next.is_alphanumeric() && *next != '_')
        {
            position += 3;
            TokenType::Name
        }
        else if first.is_ascii_digit() || first == '.' && chars.get(position+1).is_some_and(char::is_ascii_digit)
        {
            position = number_end(&chars,position);
            TokenType::Number
        }
        else if first == '_' || first.is_alphabetic()
        {
            position += 1;
            while chars.get(position).is_some_and(|next| next.is_alphanumeric() || *next == '_')
            {
                position += 1;
            }
            TokenType::Name
        }
        else if "+-*/(),".contains(first)
        {
            position += 1;
            if first == '*' && chars.get(position) == Some(&'*')
            {
                position += 1;
            }
            TokenType::Operator
        }
        else
        {
            return Err(Span(start,start+1).schema("표현식 문법에서 허용하지 않는 문자입니다."));
        };
        let span = Span(start,position);
        if tokens.len() >= MAX_TOKENS
        {
            return Err(span.error("E_RESOURCE","표현식 토큰 수가 512개를 초과합니다."));
        }
        tokens.push(Token {kind,text:chars[start..position].iter().collect(),span});
    }
    tokens.push(Token {kind:TokenType::End,text:String::new(),span:Span(position,position)});
    Ok(tokens)
}

fn number_end(chars: &[char], mut position: usize) -> usize
{
    let digits = |mut index| {
        while chars.get(index).is_some_and(char::is_ascii_digit)
        {
            index += 1;
        }
        index
    };
    position = digits(position);
    if chars.get(position) == Some(&'.')
    {
        position = digits(position+1);
    }
    if matches!(chars.get(position),Some('e' | 'E'))
    {
        let mut first = position+1;
        if matches!(chars.get(first),Some('+' | '-'))
        {
            first += 1;
        }
        let end = digits(first);
        if end > first
        {
            position = end;
        }
    }
    position
}

struct Parser
{
    tokens: Vec<Token>,
    index: usize,
    nodes: usize,
}

impl Parser
{
    fn node(&mut self, kind: NodeType, text: String, children: Vec<Node>, span: Span) -> ExpressionResult<Node>
    {
        self.nodes += 1;
        if self.nodes > MAX_TOKENS
        {
            return Err(span.error("E_RESOURCE","표현식 구문 노드 수가 512개를 초과합니다."));
        }
        Ok(Node {kind,text,children,span})
    }

    fn depth(&self, depth: usize) -> ExpressionResult<()>
    {
        if depth > MAX_DEPTH
        {
            return Err(self.tokens[self.index].span.error("E_RESOURCE","표현식 중첩 깊이가 64를 초과합니다."));
        }
        Ok(())
    }

    fn take(&mut self, text: &str) -> bool
    {
        if self.tokens[self.index].text == text
        {
            self.index += 1;
            return true;
        }
        false
    }

    fn sum(&mut self, depth: usize) -> ExpressionResult<Node>
    {
        self.binary(depth, &["+", "-"], Self::product)
    }

    fn product(&mut self, depth: usize) -> ExpressionResult<Node>
    {
        self.binary(depth, &["*", "/"], Self::unary)
    }

    fn binary(&mut self, depth: usize, operators: &[&str], next: fn(&mut Self,usize) -> ExpressionResult<Node>)
        -> ExpressionResult<Node>
    {
        let mut left = next(self,depth)?;
        while operators.contains(&self.tokens[self.index].text.as_str())
        {
            let text = self.tokens[self.index].text.clone();
            self.index += 1;
            let right = next(self,depth)?;
            let span = Span(left.span.0,right.span.1);
            left = self.node(NodeType::Binary,text,vec![left,right],span)?;
        }
        Ok(left)
    }

    fn unary(&mut self, depth: usize) -> ExpressionResult<Node>
    {
        self.depth(depth)?;
        let token = self.tokens[self.index].clone();
        if matches!(token.text.as_str(),"+" | "-")
        {
            self.index += 1;
            let child = self.unary(depth+1)?;
            let span = Span(token.span.0,child.span.1);
            return self.node(NodeType::Unary,token.text,vec![child],span);
        }
        let left = self.primary(depth)?;
        if self.take("**")
        {
            let right = self.unary(depth+1)?;
            let span = Span(left.span.0,right.span.1);
            return self.node(NodeType::Binary,"**".to_owned(),vec![left,right],span);
        }
        Ok(left)
    }

    fn primary(&mut self, depth: usize) -> ExpressionResult<Node>
    {
        self.depth(depth)?;
        let token = self.tokens[self.index].clone();
        if self.take("(")
        {
            let result = self.sum(depth+1)?;
            if !self.take(")")
            {
                return Err(token.span.schema("닫는 괄호가 필요합니다."));
            }
            return Ok(result);
        }
        match token.kind
        {
            TokenType::Number =>
            {
                self.index += 1;
                let result = self.node(NodeType::Number,token.text,Vec::new(),token.span)?;
                let unit = self.tokens[self.index].clone();
                if unit.kind == TokenType::Name && literal_unit(&unit.text).is_some()
                {
                    self.index += 1;
                    let suffix = self.node(NodeType::Unit,unit.text,Vec::new(),unit.span)?;
                    let span = Span(token.span.0,unit.span.1);
                    return self.node(NodeType::Binary,"*".to_owned(),vec![result,suffix],span);
                }
                Ok(result)
            }
            TokenType::Name =>
            {
                self.index += 1;
                if self.take("(")
                {
                    return self.call(token,depth);
                }
                if FUNCTIONS.contains(&token.text.as_str()) || KEYWORDS.contains(&token.text.as_str())
                {
                    return Err(token.span.schema("예약 이름을 변수로 사용할 수 없습니다."));
                }
                let kind = if literal_unit(&token.text).is_some()
                {
                    NodeType::Unit
                }
                else if matches!(token.text.as_str(),"pi" | "c0")
                {
                    NodeType::Constant
                }
                else
                {
                    NodeType::Variable
                };
                self.node(kind,token.text,Vec::new(),token.span)
            }
            _ => Err(token.span.schema("숫자, 변수 또는 괄호 표현식이 필요합니다.")),
        }
    }

    fn call(&mut self, token: Token, depth: usize) -> ExpressionResult<Node>
    {
        if !FUNCTIONS.contains(&token.text.as_str())
        {
            return Err(token.span.schema("허용하지 않는 함수 호출입니다."));
        }
        let mut arguments = Vec::new();
        if !self.take(")")
        {
            loop
            {
                arguments.push(self.sum(depth+1)?);
                if arguments.len() > MAX_ARGUMENTS
                {
                    return Err(token.span.error("E_RESOURCE","함수 인수는 최대 32개입니다."));
                }
                if self.take(")")
                {
                    break;
                }
                if !self.take(",")
                {
                    return Err(token.span.schema("함수 인수 구분자 또는 닫는 괄호가 필요합니다."));
                }
            }
        }
        let valid = match token.text.as_str()
        {
            "min" | "max" => !arguments.is_empty(),
            "atan2" => arguments.len() == 2,
            "clamp" => arguments.len() == 3,
            _ => arguments.len() == 1,
        };
        if !valid
        {
            return Err(token.span.schema("함수 인수 개수가 맞지 않습니다."));
        }
        let end = self.tokens[self.index-1].span.1;
        self.node(NodeType::Call,token.text,arguments,Span(token.span.0,end))
    }
}
