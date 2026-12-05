//! @brief 공개 RC10의 표현식과 파생 매개변수 기준을 네이티브 코어에서 다시 계산한다.

use super::{BTreeMap, ExpressionProblem, ParameterGraph, Value, evaluate, json, parser::Node};
use crate::{Error, Result, canonical_hash};

const BASELINE: &str = "rfad.expression-portability/0.1";
const CORPUS: &str = "rfad.expression-corpus/0.1";
const REPORT: &str = "rfad.expression-portability-report/0.1";
const RC10_SOURCES: &[(&str, &str)] = &[
    ("application/canonical.py", "c55b7a56a9584fc5ee57c5e29aea1e620b7bd8c099d64fbe83108df14885de87"),
    ("domain/design.py", "38655a16ef0ecab5eee880ee583d294a94bfa348a24971a1841754402d4be834"),
    ("domain/expressions.py", "60ea67477ab925614073a2231efa215cc96c48a0fcb7bbf25bc875949086c7c8"),
    ("domain/parameter_graph.py", "d9be658e488be1b5fb34c5fb987f893def63fd161c5b49df61bfc870b2abe11b"),
    ("domain/project.py", "2518dd7a9e26e8af5f1510b286f8cc67ae7914b36c8782d5195eb057e7501570"),
    ("domain/units.py", "2d14560523f4b9dd986639b15befda6541b88a2f429e8a4797bce642728c3fe4"),
];

/// @brief 해시로 고정한 비교 원문과 식별자를 검증하고 원래 값과 64비트 결과를 비교한다.
pub fn check_expression_baseline(baseline: &Value) -> Result<Value>
{
    let input = &baseline["inputs"];
    let expected = &baseline["expected"];
    let runtime = &baseline["origin_runtime"];
    if baseline["schema"] != BASELINE || baseline["corpus_version"] != CORPUS || baseline["engine_version"] != super::VERSION
        || baseline["canonical_version"] != "rfad.canonical/1.0"
    {
        return Err(Error::Version("지원하지 않는 수식 비교 자료의 버전입니다."));
    }
    let source = &baseline["sources"];
    let valid_runtime = runtime["python"].as_str().is_some_and(|name| !name.is_empty());
    let valid_sources = source.as_object().is_some_and(|hashes| hashes.len() == RC10_SOURCES.len() &&
        RC10_SOURCES.iter().all(|(name, hash)| hashes.get(*name).and_then(Value::as_str) == Some(hash)));
    if !valid_runtime || !valid_sources
    {
        return Err(Error::Version("공개 RC10 기준의 실행기 정보 또는 소스 해시가 다릅니다."));
    }
    if baseline["body_hash"] != canonical_hash(&json!({"inputs": input, "expected": expected}))?
    {
        return Err(Error::Integrity("수식 비교 자료의 본문 해시가 다릅니다."));
    }

    let cases = input["cases"].as_array().filter(|cases| !cases.is_empty() && cases.len() <= 256)
        .ok_or(Error::Schema("비교할 표현식 1~256개가 필요합니다."))?;
    let mut evaluated = BTreeMap::new();
    for case in cases
    {
        let id = case["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 128)
            .ok_or(Error::Schema("표현식 시험의 식별자가 유효하지 않습니다."))?;
        if evaluated.insert(id, evaluate_case(case)?).is_some()
        {
            return Err(Error::Conflict("표현식 시험 식별자가 중복되었습니다."));
        }
    }

    let mut parameters = input["parameters"].clone();
    let graph = ParameterGraph::parse(&parameters).map_err(ExpressionProblem::into_edit_error)?;
    graph.recalculate(&mut parameters).map_err(ExpressionProblem::into_edit_error)?;
    let project = &input["fixture"];
    let materials = project["materials"].as_array().ok_or(Error::Schema("문헌 기판의 원래 물성 목록이 필요합니다."))?;
    let mut fixture_parameters = project["parameters"].clone();
    let fixture_graph = ParameterGraph::parse(&fixture_parameters).map_err(ExpressionProblem::into_edit_error)?;
    let changed = fixture_graph.recalculate(&mut fixture_parameters).map_err(ExpressionProblem::into_edit_error)?;
    let fixture = json!({"canonical_hash": canonical_hash(project)?, "materials": materials,
        "validation": if changed.is_empty() { json!({"status":"valid"}) } else { json!({"status":"rejected"}) }});
    let actual = json!({"cases": evaluated, "parameters": parameters, "fixture": fixture});
    let expected_hash = canonical_hash(expected)?;
    let actual_hash = canonical_hash(&actual)?;
    let mut differences = Vec::new();
    collect_differences(&actual, expected, "result", &mut differences)?;
    Ok(json!({"schema": REPORT, "status": if differences.is_empty() {"passed"} else {"failed"},
        "comparison": "exact_canonical_bytes_and_float_hex", "origin_runtime": runtime, "origin_sources": source,
        "current_runtime": {"implementation": "Rust", "os": std::env::consts::OS, "arch": std::env::consts::ARCH},
        "case_count": cases.len(), "expected_hash": expected_hash, "actual_hash": actual_hash, "mismatch_paths": differences,
        "scope": "고정 표현식과 UUID 그래프, 문헌 기판의 수식 캐시와 물성", "project_or_baseline_modified": false, "actual": actual}))
}

fn evaluate_case(case: &Value) -> Result<Value>
{
    let vars = case["variables"].as_object().ok_or(Error::Schema("비교식에 이름별 수량 객체가 필요합니다."))?;
    let expression = case["expression"].as_str().ok_or(Error::Schema("비교할 표현식 원문이 필요합니다."))?;
    let symbols = vars.iter().map(|(key, value)| (key.as_str(), value)).collect();
    match Node::parse(expression).and_then(|node| evaluate(&node, symbols, case))
    {
        Ok(quantity) =>
        {
            let value = quantity["value_si"].as_f64().ok_or(Error::Integrity("비교식에 숫자 결과가 없습니다."))?;
            Ok(json!({"quantity": quantity, "float_hex": float_hex(value)}))
        }
        Err(problem) => Ok(json!({"error_code": problem.code})),
    }
}

/// @brief 기존 표현식 비교의 정규화된 float.hex 표현을 비트에서 만든다.
fn float_hex(value: f64) -> String
{
    let bits = value.to_bits();
    let sign = if bits >> 63 == 0 { "" } else { "-" };
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mantissa = bits & 0x000f_ffff_ffff_ffff;
    if exponent == 0 && mantissa == 0
    {
        return format!("{sign}0x0.0p+0");
    }
    let (prefix, offset) = if exponent == 0 { (0, -1022) } else { (1, exponent - 1023) };
    format!("{sign}0x{prefix}.{mantissa:013x}p{offset:+}")
}

fn collect_differences(actual: &Value, expected: &Value, path: &str, differences: &mut Vec<String>) -> Result<()>
{
    if differences.len() >= 64 || canonical_hash(actual)? == canonical_hash(expected)?
    {
        return Ok(());
    }
    if let (Some(actual), Some(expected)) = (actual.as_object(), expected.as_object())
        && actual.keys().eq(expected.keys())
    {
        for (key, expected) in expected
        {
            collect_differences(&actual[key], expected, &format!("{path}.{key}"), differences)?;
        }
    }
    else
    {
        differences.push(path.to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 해시가 유효한 원본에서도 1 ULP 차이를 허용하지 않는다.
    #[test]
    fn one_ulp_changes_exact_comparison()
    {
        let input = json!({"cases": [{"id": "sqrt", "expression": "sqrt(2)", "variables": {}, "dimension": "dimensionless",
            "display_unit": "1"}], "parameters": {}, "fixture": {"parameters": {}, "materials": []}});
        let fixture = json!({"validation": {"status": "valid"}, "canonical_hash": canonical_hash(&input["fixture"]).unwrap(),
            "materials": []});
        let mut expected = json!({"cases": {"sqrt": {"quantity": {"value_si": std::f64::consts::SQRT_2,
            "dimension": "dimensionless", "display_unit": "1", "status": "user_entered", "source_refs": []},
            "float_hex": "0x1.6a09e667f3bcdp+0"}}, "parameters": {}, "fixture": fixture});
        let source: BTreeMap<_,_> = RC10_SOURCES.iter().copied().collect();
        let baseline = |expected: &Value| {
            json!({"schema": BASELINE, "corpus_version": CORPUS, "engine_version": super::super::VERSION,
                "canonical_version": "rfad.canonical/1.0", "origin_runtime": {"python": "3.12.10"}, "sources": source,
                "body_hash": canonical_hash(&json!({"inputs": input, "expected": expected})).unwrap(),
                "inputs": input, "expected": expected})
        };
        assert_eq!(check_expression_baseline(&baseline(&expected)).unwrap()["status"], "passed");
        let one_ulp = f64::from_bits(std::f64::consts::SQRT_2.to_bits()+1);
        expected["cases"]["sqrt"]["quantity"]["value_si"] = json!(one_ulp);
        expected["cases"]["sqrt"]["float_hex"] = json!(float_hex(one_ulp));
        let invalid = check_expression_baseline(&baseline(&expected)).unwrap();
        assert_eq!(invalid["status"], "failed");
        assert_eq!(invalid["mismatch_paths"], json!(["result.cases.sqrt.float_hex", "result.cases.sqrt.quantity.value_si"]));
    }
}
