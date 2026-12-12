//! @brief 저장 개정의 DRC 성분을 기대 연결과 급전 단자에서 같은 기준으로 해석한다.

use crate::{Error, Result};
use std::collections::HashMap;
use serde_json::{Value, json};

/// @brief 성분 인덱스는 이 검사 범위의 정렬된 두 성분 표에서만 유효하다.
pub(super) struct Evidence
{
    pub(super) actual: [Option<usize>; 2],
    possible: [Option<usize>; 2],
    pub(super) relation: &'static str,
    pub(super) reason: &'static str,
    code: &'static str,
}

/// @brief 도체 원본 ID를 포함하는 연결 성분을 찾는다.
fn component(groups: &Value, id: &Value) -> Option<usize>
{
    groups.as_array()?.iter().position(|group| group.as_array().is_some_and(|items| items.contains(id)))
}

/// @brief 실제 성분이 다르더라도 가능 성분이 같으면 분리를 확정하지 않는다.
pub(super) fn inspect(graph: &Value, terminals: [&Value; 2]) -> Evidence
{
    let actual = terminals.map(|id| component(&graph["components"], id));
    let possible = terminals.map(|id| component(&graph["possible_components"], id));
    classify(terminals, actual, possible)
}

/// @brief 단일 포트와 일괄 연결 검사에서 같은 우선순위로 판정 사유를 정한다.
fn classify(terminals: [&Value; 2], actual: [Option<usize>; 2], possible: [Option<usize>; 2]) -> Evidence
{
    let (relation, code, reason) = if terminals.iter().any(|terminal| terminal.is_null())
    {
        ("not_evaluated", "missing_terminal", "저장된 단자 도체가 미정입니다.")
    }
    else if actual[0].is_some() && actual[0] == actual[1]
    {
        ("connected", "same_component", "양단이 실제로 같은 도체 연결 성분에 있습니다.")
    }
    else if possible.iter().any(Option::is_none)
    {
        ("not_evaluated", "outside_scope", "단자 도체가 검사 범위에 없거나 개정에 기록되지 않았습니다.")
    }
    else if possible[0] != possible[1]
    {
        ("separated", "distinct_components", "양단은 실제와 가능한 연결 그래프에서 서로 다른 성분에 있습니다.")
    }
    else
    {
        ("not_evaluated", "uncertain_path", "치수 또는 접촉이 미정인 경로가 있습니다.")
    };
    Evidence { actual, possible, relation, reason, code }
}

/// @brief 일괄 검사는 도체별 성분 번호를 한 번만 색인한다.
fn component_index(groups: &Value) -> HashMap<&str, usize>
{
    let mut index = HashMap::new();
    for (position, group) in groups.as_array().into_iter().flatten().enumerate()
    {
        for id in group.as_array().into_iter().flatten().filter_map(Value::as_str)
        {
            index.insert(id, position);
        }
    }
    index
}

/// @brief 공개 검사 행과 식별자를 바꾸지 않고, 데스크톱에만 추가할 규칙별 성분 근거를 만든다.
pub(super) fn connections(document: &Value, graph: &Value) -> Result<Value>
{
    let mut evidence = serde_json::Map::new();
    let actual = component_index(&graph["components"]);
    let possible = component_index(&graph["possible_components"]);
    for rule in document["connections"].as_array().into_iter().flatten()
    {
        let key = rule["id"].as_str().ok_or(Error::Integrity("기대 연결의 식별자가 없습니다."))?;
        let ends = &rule["object_ids"];
        let terminals = [&ends[0], &ends[1]];
        let pair = classify(
            terminals,
            terminals.map(|id| actual.get(id.as_str()?).copied()),
            terminals.map(|id| possible.get(id.as_str()?).copied()),
        );
        let row = json!({
            "object_ids":ends, "relation":pair.relation, "reason_code":pair.code, "reason":pair.reason,
            "actual_component_indices":pair.actual, "possible_component_indices":pair.possible,
        });
        if evidence.insert(key.to_owned(), row).is_some()
        {
            return Err(Error::Integrity("기대 연결의 식별자가 중복됩니다."));
        }
    }
    Ok(Value::Object(evidence))
}
