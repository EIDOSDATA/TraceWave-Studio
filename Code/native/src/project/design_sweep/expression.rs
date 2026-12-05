//! @brief 읽기 전용 설계 후보에서 물리 수량 표현식과 종속 매개변수를 계산한다.

mod baseline;
mod graph;
mod parser;

pub use baseline::check_expression_baseline;

use super::*;
use crate::project::network_import::quantity::unit_scale;
use num_rational::Ratio;
use parser::{Node, NodeType};

pub(in crate::project) use graph::{ParameterGraph, expression_record};

const VERSION: &str = "rfad.expression/0.1";
type ExpressionResult<T> = std::result::Result<T,ExpressionProblem>;
type Dimension = [Ratio<i64>;5];

#[derive(Clone,Copy,Default)]
struct Span(usize,usize);

impl Span
{
    fn schema(self, message: &'static str) -> ExpressionProblem
    {
        self.error("E_SCHEMA",message)
    }

    fn error(self, code: &'static str, message: &'static str) -> ExpressionProblem
    {
        ExpressionProblem {code,message,details:json!({"field_path":"expression","span":{"start":self.0,"end":self.1}})}
    }
}

pub(in crate::project) struct ExpressionProblem
{
    code: &'static str,
    message: &'static str,
    details: Value,
}

impl ExpressionProblem
{
    /// @brief 편집 오류에 공개 수식 코드와 정확한 원문 범위를 전달한다.
    pub(in crate::project) fn into_edit_error(self) -> Error
    {
        Error::Diagnostic { code: self.code, message: self.message, details: self.details }
    }

    pub(super) fn diagnostic(&self) -> Value
    {
        json!({"code":self.code,"severity":"blocking","message_ko":self.message,"entity_ids":[],"field_paths":[],
            "details":self.details,"suggested_actions":["현재 상태와 오류 원인을 확인한 후 다시 요청하십시오."],
            "recoverable":self.code != "E_VERSION"})
    }

    pub(super) fn into_error(self) -> Error
    {
        match self.code
        {
            "E_RESOURCE" => Error::Resource(self.message),
            "E_UNIT" => Error::Unit(self.message),
            "E_CONFLICT" | "E_EXPR_CYCLE" => Error::Conflict(self.message),
            "E_VERSION" => Error::Version(self.message),
            _ => Error::Schema(self.message),
        }
    }
}

fn vector([length,time,mass,current,angle]: [i64;5]) -> Dimension
{
    [length,time,mass,current,angle].map(Ratio::from_integer)
}

fn dimension(name: &str) -> Option<Dimension>
{
    let dimensions = match name
    {
        "length" => [1,0,0,0,0],
        "frequency" => [0,-1,0,0,0],
        "time" => [0,1,0,0,0],
        "angle" => [0,0,0,0,1],
        "impedance" => [2,-3,1,-2,0],
        "inductance" => [2,-2,1,-2,0],
        "capacitance" => [-2,4,-1,2,0],
        "conductivity" => [-3,3,-1,2,0],
        "power" => [2,-3,1,0,0],
        "dimensionless" => [0,0,0,0,0],
        _ => return None,
    };
    Some(vector(dimensions))
}

fn literal_unit(name: &str) -> Option<(&'static str,f64)>
{
    let kind = match name
    {
        "m" | "mm" | "um" => "length",
        "Hz" | "kHz" | "MHz" | "GHz" => "frequency",
        "s" | "ms" | "us" | "ns" => "time",
        "rad" | "deg" => "angle",
        "ohm" => "impedance",
        "S/m" => "conductivity",
        "W" | "mW" => "power",
        _ => return None,
    };
    unit_scale(name,kind).map(|scale| (kind,scale))
}

#[derive(Clone,Copy)]
struct Physical
{
    number: f64,
    dimension: Dimension,
}

fn checked(number: f64, dimension: Dimension, span: Span, nonzero: bool) -> ExpressionResult<Physical>
{
    if !number.is_finite() || nonzero && number == 0.
    {
        return Err(span.error("E_EXPR_DOMAIN","계산 결과가 유한 float64 범위를 벗어났습니다."));
    }
    if dimension.iter().any(|power| power.numer().abs() > 1024 * power.denom() || *power.denom() > 1024)
    {
        return Err(span.error("E_RESOURCE","중간 차원의 지수 크기를 초과했습니다."));
    }
    Ok(Physical {number:number+0.,dimension})
}

struct Evaluator<'a>
{
    variables: BTreeMap<&'a str,&'a Value>,
    used: Vec<&'a Value>,
    seen: BTreeSet<&'a str>,
    operations: usize,
}

impl<'a> Evaluator<'a>
{
    fn evaluate(&mut self, node: &'a Node) -> ExpressionResult<Physical>
    {
        self.operations += 1;
        let span = node.span;
        if self.operations > 2048
        {
            return Err(span.error("E_RESOURCE","표현식 평가 연산 상한을 초과했습니다."));
        }
        let scalar = vector([0;5]);
        match node.kind
        {
            NodeType::Number =>
            {
                let number = node.text.parse::<f64>().map_err(|_| span.schema("표현식의 수치를 해석할 수 없습니다."))?;
                let mantissa = node.text.split(['e','E']).next().unwrap_or_default();
                checked(number,scalar,span,mantissa.bytes().any(|byte| (b'1'..=b'9').contains(&byte)))
            }
            NodeType::Unit =>
            {
                let (kind,number) = literal_unit(&node.text).expect("구문 분석이 허용한 수량 단위");
                Ok(Physical {number,dimension:dimension(kind).expect("등록 단위의 물리 차원")})
            }
            NodeType::Constant =>
            {
                match node.text.as_str()
                {
                    "pi" => Ok(Physical {number:std::f64::consts::PI,dimension:scalar}),
                    _ => Ok(Physical {number:299_792_458.,dimension:vector([1,-1,0,0,0])}),
                }
            }
            NodeType::Variable =>
            {
                let name = node.text.as_str();
                let quantity = *self.variables.get(name).ok_or(span.schema("참조한 변수가 없거나 값이 미정입니다."))?;
                let number = quantity["value_si"].as_f64().ok_or(span.schema("참조한 변수가 없거나 값이 미정입니다."))?;
                let dimensions = quantity["dimension"].as_str().and_then(dimension)
                    .ok_or(span.error("E_UNIT","참조 수량의 물리 차원이 유효하지 않습니다."))?;
                if self.seen.insert(name)
                {
                    self.used.push(quantity);
                }
                Ok(Physical {number,dimension:dimensions})
            }
            NodeType::Unary =>
            {
                let value = self.evaluate(&node.children[0])?;
                let number = match node.text.as_str()
                {
                    "-" => -value.number,
                    _ => value.number,
                };
                checked(number,value.dimension,span,false)
            }
            NodeType::Binary =>
            {
                let left = self.evaluate(&node.children[0])?;
                let right = self.evaluate(&node.children[1])?;
                binary(&node.text,left,right,span)
            }
            NodeType::Call =>
            {
                let values = node.children.iter().map(|child| self.evaluate(child)).collect::<ExpressionResult<Vec<_>>>()?;
                apply_function(&node.text,&values,span)
            }
        }
    }
}

fn same(left: Physical, right: Physical, span: Span) -> ExpressionResult<()>
{
    if left.dimension != right.dimension
    {
        return Err(span.error("E_UNIT","서로 다른 물리 차원을 결합할 수 없습니다."));
    }
    Ok(())
}

fn real_domain(span: Span, zero_division: bool) -> ExpressionProblem
{
    if zero_division
    {
        span.error("E_EXPR_DOMAIN","실수 계산의 정의역을 벗어났습니다: ZeroDivisionError")
    }
    else
    {
        span.error("E_EXPR_DOMAIN","실수 계산의 정의역을 벗어났습니다: ValueError")
    }
}

fn binary(operator: &str, left: Physical, right: Physical, span: Span) -> ExpressionResult<Physical>
{
    let (a,b) = (left.number,right.number);
    match operator
    {
        "+" | "-" =>
        {
            same(left,right,span)?;
            let number = if operator == "+"
            {
                a + b
            }
            else
            {
                a - b
            };
            checked(number,left.dimension,span,false)
        }
        "*" =>
        {
            let dimension = std::array::from_fn(|axis| left.dimension[axis] + right.dimension[axis]);
            checked(a*b,dimension,span,a!=0. && b!=0.)
        }
        "/" =>
        {
            if b == 0.
            {
                return Err(real_domain(span,true));
            }
            let dimension = std::array::from_fn(|axis| left.dimension[axis] - right.dimension[axis]);
            checked(a/b,dimension,span,a!=0.)
        }
        _ => power(left,right,span),
    }
}

fn power(left: Physical, right: Physical, span: Span) -> ExpressionResult<Physical>
{
    let scalar = vector([0;5]);
    if right.dimension != scalar
    {
        return Err(span.error("E_UNIT","거듭제곱 지수는 무차원이어야 합니다."));
    }
    let exponent = right.number;
    if exponent.abs() > 1024.
    {
        return Err(span.error("E_RESOURCE","거듭제곱 지수의 절댓값은 1024 이하여야 합니다."));
    }
    let raised = if left.dimension == scalar
    {
        scalar
    }
    else
    {
        let ratio = (1..=1024).find_map(|denominator| {
            let numerator = (exponent * denominator as f64).round() as i64;
            (numerator as f64 / denominator as f64 == exponent).then(|| Ratio::new(numerator,denominator))
        }).ok_or(span.error("E_UNIT","차원이 있는 값의 지수는 작은 유리수여야 합니다."))?;
        left.dimension.map(|power| power * ratio)
    };
    if left.number == 0. && exponent == 0.
    {
        return Err(span.error("E_EXPR_DOMAIN","0의 0제곱은 지원하지 않습니다."));
    }
    if left.number == 0. && exponent < 0. || left.number < 0. && exponent.fract() != 0.
    {
        return Err(real_domain(span,false));
    }
    let number = left.number.powf(exponent);
    if number.is_infinite()
    {
        return Err(span.error("E_EXPR_DOMAIN","실수 계산의 정의역을 벗어났습니다: OverflowError"));
    }
    checked(number,raised,span,left.number!=0.)
}

fn apply_function(name: &str, values: &[Physical], span: Span) -> ExpressionResult<Physical>
{
    use std::f64::consts::{FRAC_PI_2, PI};
    let first = values[0];
    let angle = vector([0,0,0,0,1]);
    let scalar = vector([0;5]);
    match name
    {
        "sqrt" =>
        {
            if first.number < 0.
            {
                return Err(real_domain(span,false));
            }
            let dimension = first.dimension.map(|power| power * Ratio::new(1,2));
            checked(first.number.sqrt(),dimension,span,first.number!=0.)
        }
        "sin" | "cos" | "tan" =>
        {
            if first.dimension != scalar && first.dimension != angle
            {
                return Err(span.error("E_UNIT","삼각함수 입력은 각도 또는 무차원 radian이어야 합니다."));
            }
            let number = match name
            {
                "sin" => first.number.sin(),
                "cos" => first.number.cos(),
                _ if (first.number % PI).abs() == FRAC_PI_2 =>
                    return Err(span.error("E_EXPR_DOMAIN","tan의 극점에서는 계산할 수 없습니다.")),
                _ => first.number.tan(),
            };
            checked(number,scalar,span,false)
        }
        "atan2" =>
        {
            same(first,values[1],span)?;
            if first.number == 0. && values[1].number == 0.
            {
                return Err(span.error("E_EXPR_DOMAIN","atan2의 두 입력이 모두 0입니다."));
            }
            checked(first.number.atan2(values[1].number),angle,span,false)
        }
        "abs" => checked(first.number.abs(),first.dimension,span,false),
        _ =>
        {
            for value in &values[1..]
            {
                same(first,*value,span)?;
            }
            let number = match name
            {
                "clamp" if values[1].number > values[2].number =>
                    return Err(span.error("E_EXPR_DOMAIN","clamp의 최소값이 최대값보다 큽니다.")),
                "clamp" => first.number.clamp(values[1].number,values[2].number),
                "min" => values.iter().map(|value| value.number).fold(first.number,f64::min),
                _ => values.iter().map(|value| value.number).fold(first.number,f64::max),
            };
            checked(number,first.dimension,span,false)
        }
    }
}

/// @brief 결과의 SI와 표시 단위를 확인하고 실제로 참조한 원본 출처만 순서대로 보존한다.
fn evaluate(root: &Node, variables: BTreeMap<&str,&Value>, stored: &Value) -> ExpressionResult<Value>
{
    let mut evaluator = Evaluator {variables,used:Vec::new(),seen:BTreeSet::new(),operations:0};
    let result = evaluator.evaluate(root)?;
    let kind = stored["dimension"].as_str().unwrap_or("");
    let unit = stored["display_unit"].as_str().unwrap_or("");
    let expected = dimension(kind).filter(|_| unit_scale(unit,kind).is_some())
        .ok_or(Span::default().error("E_UNIT","표현식 결과에 지원하는 차원과 표시 단위가 필요합니다."))?;
    if result.dimension != expected
    {
        return Err(root.span.error("E_UNIT","표현식 결과의 차원이 지정한 결과 차원과 다릅니다."));
    }
    let mut refs = Vec::new();
    let mut seen = BTreeSet::new();
    for source in evaluator.used.iter().flat_map(|quantity| quantity["source_refs"].as_array().into_iter().flatten())
    {
        let text = source.as_str().ok_or(root.span.schema("표현식 입력의 출처는 문자열이어야 합니다."))?;
        if seen.insert(text)
        {
            refs.push(text);
        }
    }
    if refs.len() > 128
    {
        return Err(root.span.error("E_RESOURCE","표현식 결과의 출처 목록 상한을 초과했습니다."));
    }
    let status = if evaluator.used.iter().any(|quantity| quantity["status"] == "estimated")
    {
        "estimated"
    }
    else
    {
        "user_entered"
    };
    Ok(json!({"value_si":result.number,"dimension":kind,"display_unit":unit,"status":status,"source_refs":refs}))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 단항 부호, 오른쪽 거듭제곱과 숫자 뒤 단위의 결합 순서를 고정한다.
    #[test]
    fn exponent_and_suffix_precedence()
    {
        let length = json!({"dimension":"length","display_unit":"mm"});
        let tree = Node::parse("max(-2**2, 2**3**2 / 256) * 10 mm").map_err(|error| error.message).unwrap();
        let result = evaluate(&tree,BTreeMap::new(),&length).map_err(|error| error.message).unwrap();
        assert_eq!(result["value_si"],0.02);
        let root = Node::parse("sqrt((9 mm)**2) / 3").map_err(|error| error.message).unwrap();
        let quantity = evaluate(&root,BTreeMap::new(),&length).map_err(|error| error.message).unwrap();
        assert!((quantity["value_si"].as_f64().unwrap() - 0.003).abs() <= f64::EPSILON);
    }

    /// @brief Unicode 입력의 실패 위치를 문자 단위로 전송하고 속성 및 임의 함수는 거절한다.
    #[test]
    fn unicode_positions_and_closed_grammar()
    {
        let problem = Node::parse("길이.value").err().expect("속성 접근은 허용하지 않는다.");
        assert_eq!(problem.details["span"],json!({"start":2,"end":3}));
        let call = Node::parse("임의(1)").err().expect("승인되지 않은 함수는 허용하지 않는다.");
        assert_eq!(call.code,"E_SCHEMA");
        assert_eq!(call.details["span"],json!({"start":0,"end":2}));
        let root = Node::parse("1e-400").map_err(|error| error.message).unwrap();
        let result = evaluate(&root,BTreeMap::new(),&json!({"dimension":"dimensionless","display_unit":"1"}));
        assert_eq!(result.err().unwrap().code,"E_EXPR_DOMAIN");
    }

    /// @brief 표현식 수량의 추정 상태 및 처음 소비한 원본 출처 순서를 보존한다.
    #[test]
    fn consumed_source_order()
    {
        let tree = Node::parse("폭 + 거리 - 폭").map_err(|error| error.message).unwrap();
        let first = json!({"value_si":0.02,"dimension":"length","status":"estimated","source_refs":["가","공통"]});
        let second = json!({"value_si":0.005,"dimension":"length","status":"user_entered","source_refs":["공통","나"]});
        let result = evaluate(&tree,BTreeMap::from([("폭",&first),("거리",&second)]),
            &json!({"dimension":"length","display_unit":"mm"})).map_err(|error| error.message).unwrap();
        assert_eq!(result["source_refs"],json!(["가","공통","나"]));
        assert_eq!(result["status"],"estimated");
    }
}
