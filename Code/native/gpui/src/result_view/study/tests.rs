//! @brief 저장한 판정과 기준 실행, 전계 적응 비교 및 원본 이동의 경계를 검사한다.

use super::assessment::{comparability, pair_cells, publication};
use super::navigation::matching_run;
use super::properties::{reference, relation};
use serde_json::json;
use uuid::Uuid;

/// @brief 완료를 판정 게시나 수렴 충족과 혼동하지 않는다.
#[test]
fn completion_without_publication_has_no_inferred_comparison()
{
    let report = json!({"state":"completed", "assessment":null});
    assert_eq!(publication(&report), "실행 완료 · 저장 당시 판정 미게시");
    assert_eq!(comparability(&report["assessment"]), "저장된 비교 판정이 없습니다.");
    assert_eq!(reference(&report), "기준 방사 수지 미게시");
    assert_eq!(publication(&json!({"state":"interrupted"})), "당시 판정 미게시");
}

/// @brief 비교 조건이 같아도 최소 수준과 당시 쌍별 실패를 각각 유지한다.
#[test]
fn comparable_radiation_does_not_override_failed_pairs_or_missing_levels()
{
    let pair = json!({"left":0, "right":1,
        "port":{"status":"failed", "acceptance_profile":{"max_s11_complex_delta":0.02},
            "metrics":{"max_s11_complex_delta":0.023421440602809842, "worst_s11_frequency_hz":4e9}},
        "radiation":{"guards":{"passed":true}, "status":"failed"}});
    let mut saved = json!({"minimum_levels_met":false, "comparisons":[pair]});
    assert_eq!(comparability(&saved), "인접 비교 1쌍 · 방사 비교 조건 일치 · 최소 수준 미충족");
    assert_eq!(pair_cells(&pair, &json!({}), false),
        ["1–2", "0.023421440602809842", "0.02", "4 GHz", "포트 실패 · 방사 실패"]);
    saved["comparisons"][0]["radiation"]["guards"]["passed"] = json!(false);
    assert!(comparability(&saved).contains("비교 조건 불일치"));
}

/// @brief 전계 적응 기록은 실제 요약값과 봉인 조건을 사용하고 방사 비교를 만들지 않는다.
#[test]
fn adaptive_pairs_use_common_samples_and_the_sealed_limit()
{
    let pair = json!({"left":1,"right":2,"sample_count":31,"passed":false,
        "max_s11_complex_delta":0.03,"worst_frequency_hz":2.5e9});
    let profile = json!({"field_adaptive":{"limits":{"max_s11_complex_delta":0.01}}});
    assert_eq!(pair_cells(&pair, &profile, true), ["2–3", "0.03", "0.01", "2.5 GHz", "포트 실패 · 공통 표본 31개"]);
    assert_eq!(pair_cells(&json!({}), &profile, true)[0], "미기록–미기록");
}

/// @brief 실행 식별자·입력 개정·봉인 해시가 모두 맞을 때만 원본 실행으로 이동한다.
#[test]
fn opening_a_run_requires_its_own_case_and_input()
{
    let run = Uuid::from_u128(1);
    let head = Uuid::from_u128(2);
    let other = Uuid::from_u128(3);
    let report = json!({"snapshot":{"revision_id":head,"content_hash":"input"},
        "cases":[{"phase":"done","result_id":run}]});
    let detail = json!({"source":{"kind":"solver","artifact_id":run},
        "source_document_role":"calculation_snapshot","source_revision":{"id":head,"hash":"input"}});
    assert!(matching_run(&report, &detail, run));
    assert_eq!(relation(&report, head), "현재 설계");
    assert_eq!(relation(&report, other), "과거 설계");
    for path in ["/source/artifact_id", "/source_revision/id", "/source_revision/hash", "/source_document_role"]
    {
        let mut changed = detail.clone();
        *changed.pointer_mut(path).unwrap() = json!(other);
        assert!(!matching_run(&report, &changed, run));
    }
    let mut incomplete = report.clone();
    incomplete["cases"][0]["phase"] = json!("solve");
    assert!(!matching_run(&incomplete, &detail, run));
}

/// @brief 마지막 완료 실행과 기준 자료가 다르면 방사 수지의 기준을 추정하지 않는다.
#[test]
fn reference_requires_the_last_completed_case()
{
    let run = Uuid::from_u128(10);
    let mut report = json!({"cases":[{"phase":"done","grid_mm":0.4,"result_id":run}],
        "assessment":{"reference_radiation_budget":{},"case_result_ids":[run]}});
    assert_eq!(reference(&report), "방사 수지 기준 · 수준 1 · 0.4 mm");
    report["assessment"]["case_result_ids"][0] = json!(Uuid::from_u128(11));
    assert_eq!(reference(&report), "기준 실행 확인 필요");
}
