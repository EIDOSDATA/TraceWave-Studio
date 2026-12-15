//! @brief 전력 표의 수준 전환, 주파수 순서 변경과 원문 교체를 구분한다.

use super::{PowerHistory, StudyPower};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 같은 실행을 가리키는 서로 다른 수준도 입력 순번을 분리해 확인한다.
fn power(candidate: usize) -> StudyPower
{
    StudyPower
    {
        study: Uuid::from_u128(1),
        candidate,
        run: Uuid::from_u128(10),
        frequency: None,
        report: Value::Null,
    }
}

/// @brief 입력 순서를 변형할 수 있는 두 주파수의 직접 기록을 만든다.
fn report(values: &[f64]) -> Value
{
    let rows = values.iter().map(|hz| json!({"frequency_hz":hz})).collect::<Vec<_>>();
    json!({"source":{"kind":"solver","artifact_id":Uuid::from_u128(10)},"pin":{"hash":"same"},"rows":rows})
}

/// @brief 화면에는 검증을 마친 표만 넘기고 실패한 경우 이전 선택을 유지한다.
fn read(history: &mut PowerHistory, index: usize, data: Value) -> Result<StudyPower, String>
{
    let mut selected = power(index);
    let saved = history.previous(selected.study, index, selected.run)?;
    selected.restore(saved, data, None)?;
    history.remember(&selected);
    Ok(selected)
}

/// @brief 같은 연구의 서로 다른 두 수준에서 주파수를 각각 복원한다.
#[test]
fn independent_frequencies_follow_levels_not_array_offsets()
{
    let mut history = PowerHistory::default();
    history.select(power(0).study);
    let mut first = read(&mut history, 0, report(&[2.5e9, 2.8e9])).unwrap();
    first.frequency = Some(2.8e9);
    history.remember(&first);
    let second = read(&mut history, 1, report(&[2.5e9, 2.8e9])).unwrap();
    assert_eq!(second.frequency, Some(2.5e9));
    history.select(first.study);
    for index in [0, 1, 0]
    {
        let restored = read(&mut history, index, report(&[2.8e9, 2.5e9])).unwrap();
        let expected = if index == 0
        {
            first.frequency
        }
        else
        {
            second.frequency
        };
        assert_eq!(restored.frequency, expected);
    }
}

/// @brief 연구를 바꾸면 같은 위치의 이전 선택이나 뒤늦은 갱신이 새 연구에 남지 않는다.
#[test]
fn changing_study_clears_the_selection_and_rejects_stale_writes()
{
    let mut history = PowerHistory::default();
    let original = power(0).study;
    history.select(original);
    let loaded = read(&mut history, 0, report(&[2.8e9])).unwrap();
    assert!(history.previous(original, 0, Uuid::from_u128(11)).is_err());
    history.select(Uuid::from_u128(3));
    history.remember(&loaded);
    assert!(history.levels.is_empty());
    assert!(history.previous(original, 0, loaded.run).is_err());
    history.select(original);
    assert_eq!(read(&mut history, 0, report(&[2.5e9, 2.8e9])).unwrap().frequency, Some(2.5e9));
}

/// @brief 출처나 봉인, 정확한 주파수가 다르면 원래 값이 복구될 때까지 다른 전력 표를 보이지 않는다.
#[test]
fn changed_or_missing_evidence_never_replaces_the_original()
{
    let mut history = PowerHistory::default();
    history.select(power(0).study);
    let original = report(&[2.8e9]);
    read(&mut history, 0, original.clone()).unwrap();
    for key in ["source", "pin"]
    {
        let mut changed = original.clone();
        changed[key]["other"] = json!(true);
        assert!(read(&mut history, 0, changed).is_err());
    }
    assert!(read(&mut history, 0, report(&[2.5e9, 2.8e9 + 1.0])).is_err());
    assert!(read(&mut history, 0, report(&[])).is_err());
    assert_eq!(read(&mut history, 0, report(&[2.5e9, 2.8e9])).unwrap().frequency, Some(2.8e9));
}

/// @brief 명시적으로 고른 표본도 원본문서와 봉인을 확인하며 실패한 선택은 기존 주파수를 바꾸지 않는다.
#[test]
fn explicit_sample_checks_pin_before_replacing_frequency()
{
    let mut history = PowerHistory::default();
    let mut next = power(0);
    history.select(next.study);
    let original = report(&[2.5e9, 2.8e9]);
    read(&mut history, 0, original.clone()).unwrap();
    let prior = history.previous(next.study, 0, next.run).unwrap();
    let mut changed = original.clone();
    changed["pin"]["hash"] = json!("other");
    assert!(next.restore(prior, changed, Some(2.8e9)).is_err());
    assert!(next.restore(prior, report(&[2.5e9]), Some(2.8e9)).is_err());
    assert_eq!(prior.unwrap().frequency, Some(2.5e9));
    next.restore(prior, original, Some(2.8e9)).unwrap();
    assert_eq!(next.frequency, Some(2.8e9));
}
