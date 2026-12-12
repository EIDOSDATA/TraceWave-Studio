//! @brief 봉인 대역의 두 원문 형식과 보존 명령의 정규 해시 대조를 시험한다.

use super::super::{INSERT, edit, prepare, records};
use super::{direct, initial, settings};
use crate::project::design_edit::apply_design_archive;
use crate::{Error, canonical_hash};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 임의의 실측 결과를 등록하지 않고 설계 이력 재생에 필요한 명령 원문만 구성한다.
fn replay_input(original: &Value, reused: &Value) -> (Value, Value)
{
    let mut before = initial();
    let id = Uuid::new_v4();
    let source = json!({"name":"기준 조건","settings":settings(json!({"start":2.1e9,"stop":3.9e9,"count":21}))});
    let payload = prepare(&before, &source, id).unwrap();
    edit(&mut before, &payload, true).unwrap();
    let selected = json!({"name":"과거 대역","settings":settings(reused.clone())});
    let mut payload = prepare(&before, &selected, Uuid::new_v4()).unwrap();
    payload["executed_source"] = json!({
        "artifact_id":Uuid::new_v4(),"result_revision_id":Uuid::new_v4(),"analysis_plan_id":Uuid::new_v4(),
        "analysis_plan_content_hash":canonical_hash(&json!({"검사":"보존 명령"})).unwrap(),
        "original_band_sha256":canonical_hash(original).unwrap(),"source_condition_id":id,"frequency_hz":reused
    });
    (before, json!({"type":INSERT,"payload":payload}))
}

/// @brief 등간격 객체, 직접 목록 객체 및 이전 벡터가 각각 같은 대역으로 복원되는지 확인한다.
#[test]
fn replay_accepts_the_object_and_legacy_vector_hashes()
{
    let linear = json!({"start":2e9,"stop":4e9,"count":9});
    for (original, reused) in [(linear.clone(), linear), (direct(), direct()), (direct()["points"].clone(), direct())]
    {
        let (before, operation) = replay_input(&original, &reused);
        let after = apply_design_archive(&before, &operation, &Value::Null).unwrap();
        assert_eq!(records(&after).len(), 2);
        assert_eq!(records(&after)[0], records(&before)[0]);
        assert_eq!(records(&after)[1]["settings"], settings(reused));
        assert_eq!(after["extensions"]["rfad.network-library"], before["extensions"]["rfad.network-library"]);
    }
}

/// @brief 기록과 출처의 표본을 함께 바꿔도 원래 객체나 벡터의 해시가 다르면 재생을 거부한다.
#[test]
fn replay_rejects_a_changed_middle_sample_even_when_the_copies_agree()
{
    let mut modified = direct();
    modified["points"][2] = json!(3.5e9);
    for original in [direct(), direct()["points"].clone()]
    {
        let (before, operation) = replay_input(&original, &modified);
        let error = apply_design_archive(&before, &operation, &Value::Null).unwrap_err();
        assert!(matches!(error, Error::Integrity(_)));
        assert_eq!(records(&before).len(), 1);
    }
}

/// @brief 유효한 다른 대역의 해시를 붙이거나 기준 격자를 고친 보존 명령을 거부한다.
#[test]
fn replay_rejects_unrelated_digests_and_unrequested_settings()
{
    let (before, operation) = replay_input(&direct(), &direct());
    let mut unrelated = operation.clone();
    unrelated["payload"]["executed_source"]["original_band_sha256"] =
        json!(canonical_hash(&json!({"start":2e9,"stop":4e9,"count":4})).unwrap());
    let mut changed = operation;
    changed["payload"]["record"]["settings"]["grid_mm"] = json!(1.0);
    for invalid in [unrelated, changed]
    {
        assert!(matches!(apply_design_archive(&before, &invalid, &Value::Null), Err(Error::Integrity(_))));
    }
}
