//! @brief 실행을 고정한 상태에서 같은 개정의 다른 격자와 원본을 혼용하지 않는다.

use super::*;
use serde_json::json;

/// @brief 같은 캠페인의 서로 다른 실행은 개정이 같아도 단계와 격자를 바꾸지 않는다.
#[test]
fn selected_grid_and_phase_stay_with_the_run()
{
    let first = DesktopRfSource
    {
        campaign: Uuid::new_v4(), name: "비교".to_owned(), case_id: "dipole-2".to_owned(), grid_mm: 2.5,
        phase: "solve".to_owned(), revision: Uuid::new_v4(), job: Uuid::new_v4(), run: Uuid::new_v4(),
    };
    let second = DesktopRfSource
    {
        job: Uuid::new_v4(), run: Uuid::new_v4(), phase: "postprocess".to_owned(), ..first.clone()
    };
    let mut origins = Origins::default();
    origins.latest = Some((first.job, Ok(first.clone())));
    origins.selected = Some(second.clone());
    origins.rows.insert(first.run, Ok(first.clone()));
    let detail = json!({"source":{"kind":"solver","artifact_id":second.run}});
    assert_eq!(stage(origins.selected(&detail).unwrap()), "2.5 mm · 재후처리");
    assert_eq!(stage(origins.latest(first.job).unwrap().as_ref().unwrap()), "2.5 mm · 해석");
    assert!(origins.latest(second.job).is_none());
    assert!(origins.row(&detail["source"]).is_none());
    assert!(origins.selected(&json!({"source":{"kind":"solver","artifact_id":first.run}})).is_none());
    assert!(origins.selected(&json!({"source":{"kind":"network","artifact_id":second.run}})).is_none());
}

/// @brief 실패한 출처는 같은 개정의 다른 행이나 작업에 전파하지 않는다.
#[test]
fn invalid_source_keeps_its_own_run()
{
    let id = Uuid::new_v4();
    let mut origins = Origins::default();
    origins.rows.insert(id, Err("보존 계획 누락".to_owned()));
    assert!(origins.row(&json!({"kind":"solver","artifact_id":id})).unwrap().is_err());
    assert!(origins.row(&json!({"kind":"solver","artifact_id":Uuid::new_v4()})).is_none());
    assert!(origins.latest(id).is_none());
    assert!(origins.row(&json!({"kind":"network","artifact_id":id})).is_none());
}
