//! @brief 저장한 표현식의 UUID 결합과 의존 순서를 검증한다.

use super::{BTreeMap, BTreeSet, ExpressionProblem, ExpressionResult, Node, Span, Uuid, VERSION, Value, evaluate, json};
use super::parser::variable_name;
use super::super::preview_input::fields;

const MAX_PARAMETERS: usize = 1000;

struct Record
{
    node: Node,
    bindings: BTreeMap<String,String>,
    dependencies: Vec<String>,
}

/// @brief 검증한 원래 수식과 각 입력보다 뒤에 오는 파생 ID 순서를 보관한다.
pub(in crate::project) struct ParameterGraph
{
    records: BTreeMap<String,Record>,
    order: Vec<String>,
}

impl ParameterGraph
{
    pub(in crate::project) fn parse(parameters: &Value) -> ExpressionResult<Self>
    {
        let table = parameters.as_object().ok_or(graph_error("E_SCHEMA","매개변수 목록이 필요합니다.","input"))?;
        if table.len() > MAX_PARAMETERS
        {
            return Err(graph_error("E_RESOURCE","표현식 그래프는 최대 1000개 매개변수를 지원합니다.","input"));
        }
        let mut records = BTreeMap::new();
        for (id,parameter) in table
        {
            let Some(expression) = parameter.get("expression")
            else
            {
                continue;
            };
            if !fields(expression,&["text","bindings","dependencies","engine_version"],&[])
            {
                return Err(graph_error("E_SCHEMA","표현식 저장 필드가 올바르지 않습니다.",id));
            }
            if expression["engine_version"] != VERSION
            {
                return Err(graph_error("E_VERSION","지원하지 않는 표현식 엔진 버전입니다.",id));
            }
            let (node, parsed) = parse_expression(&expression["text"], &expression["bindings"])?;
            let dependencies: BTreeSet<_> = parsed.values().cloned().collect();
            if expression["dependencies"] != json!(dependencies)
            {
                return Err(graph_error("E_SCHEMA","표현식 의존성 기록이 원문과 일치하지 않습니다.",id));
            }
            if dependencies.iter().any(|target| !table.contains_key(target))
            {
                return Err(graph_error("E_CONFLICT","표현식이 참조하는 매개변수가 없습니다.",id));
            }
            records.insert(id.clone(),Record {node,dependencies:parsed.values().cloned().collect(),bindings:parsed});
        }
        let order = ordered(table.keys().map(String::as_str),&records)?;
        Ok(Self {records,order})
    }

    /// @brief 리터럴을 모두 적용한 후보 사본의 종속 값만 위상 순서로 갱신한다.
    pub(in crate::project) fn recalculate(&self, parameters: &mut Value) -> ExpressionResult<Vec<String>>
    {
        let mut changed = Vec::new();
        for id in &self.order
        {
            let record = &self.records[id];
            let variables = record.bindings.iter().map(|(name,target)| (name.as_str(),&parameters[target]["quantity"])).collect();
            let original = &parameters[id]["quantity"];
            let quantity = evaluate(&record.node,variables,original)?;
            if quantity != *original
            {
                changed.push(id.clone());
                parameters[id]["quantity"] = quantity;
            }
        }
        Ok(changed)
    }

    /// @brief 기존 원본과 비교해 보존 명령의 파생값 변경 순서를 복구한다.
    pub(in crate::project) fn changed_in_order<'a>(&'a self, before: &'a Value, after: &'a Value) -> impl Iterator<Item = &'a str>
    {
        self.order.iter().filter(|id| before[*id]["quantity"] != after[*id]["quantity"]).map(String::as_str)
    }
}

/// @brief 저장할 원래 수식과 UUID를 검증하고 의존성 기록을 만든다.
pub(in crate::project) fn expression_record(text: &Value, bindings: &Value) -> ExpressionResult<Value>
{
    let (_, parsed) = parse_expression(text, bindings)?;
    let dependencies: BTreeSet<_> = parsed.values().collect();
    Ok(json!({"text": text, "bindings": bindings, "dependencies": dependencies, "engine_version": VERSION}))
}

fn parse_expression(text: &Value, bindings: &Value) -> ExpressionResult<(Node, BTreeMap<String, String>)>
{
    let text = text.as_str().ok_or(Span::default().schema("표현식은 문자열이어야 합니다."))?;
    let node = Node::parse(text)?;
    let expected = node.dependencies();
    let bindings = bindings.as_object().filter(|bindings| bindings.len() == expected.len() &&
        bindings.keys().all(|name| expected.contains(name.as_str())))
        .ok_or(graph_error("E_SCHEMA", "표현식 변수와 bindings의 이름이 정확히 일치해야 합니다.", "input"))?;
    let parsed = bindings.iter().map(|(name, target)| {
        if !variable_name(name)
        {
            return Err(graph_error("E_SCHEMA", "사용할 수 없는 표현식 변수 이름입니다.", "input"));
        }
        let target = target.as_str().filter(|target| Uuid::parse_str(target).is_ok_and(|id| id.to_string() == *target))
            .ok_or(graph_error("E_SCHEMA", "표현식 결합은 표준 UUID여야 합니다.", "input"))?;
        Ok((name.clone(), target.to_owned()))
    }).collect::<ExpressionResult<_>>()?;
    Ok((node, parsed))
}

fn ordered<'a>(roots: impl Iterator<Item=&'a str>, records: &'a BTreeMap<String,Record>) -> ExpressionResult<Vec<String>>
{
    let mut resolved = BTreeSet::new();
    let mut active = BTreeSet::new();
    let mut order = Vec::new();
    for root in roots
    {
        if resolved.contains(root)
        {
            continue;
        }
        let mut stack = vec![(root,0)];
        active.insert(root);
        while let Some((id,index)) = stack.last_mut()
        {
            let record = records.get(*id);
            if let Some(target) = record.and_then(|record| record.dependencies.get(*index)).map(String::as_str)
            {
                *index += 1;
                if active.contains(target)
                {
                    return Err(graph_error("E_EXPR_CYCLE","매개변수 표현식에 순환 참조가 있습니다.",target));
                }
                if !resolved.contains(target)
                {
                    active.insert(target);
                    stack.push((target,0));
                }
            }
            else
            {
                let (ready,_) = stack.pop().expect("의존 순서를 계산한 표현식");
                if record.is_some()
                {
                    order.push(ready.to_owned());
                }
                active.remove(ready);
                resolved.insert(ready);
            }
        }
    }
    Ok(order)
}

fn graph_error(code: &'static str, message: &'static str, id: &str) -> ExpressionProblem
{
    ExpressionProblem {code,message,details:json!({"field_path":format!("parameters.{id}.expression")})}
}
