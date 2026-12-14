//! @brief 실행을 고정한 상태에서 같은 개정의 다른 격자와 원본을 혼용하지 않는다.

use super::*;
use serde_json::json;

/// @brief 같은 캠페인의 서로 다른 실행은 개정이 같아도 단계와 격자를 바꾸지 않는다.
#[test]
fn selected_grid_and_phase_stay_with_the_run()
{
    let first = DesktopReferenceSource
    {
        campaign: Some(Uuid::new_v4()), name: "비교".to_owned(), case_id: "dipole-2".to_owned(), grid_mm: 2.5,
        phase: "solve".to_owned(), revision: Uuid::new_v4(), job: Uuid::new_v4(), run: Uuid::new_v4(),
    };
    let second = DesktopReferenceSource
    {
        job: Uuid::new_v4(), run: Uuid::new_v4(), phase: "postprocess".to_owned(), ..first.clone()
    };
    let mut origins = Origins::default();
    origins.latest = Some((first.job, Ok(first.clone())));
    origins.selected = Some(second.clone());
    origins.rows.insert(first.run, Ok(first.clone()));
    let detail = json!({"source":{"kind":"solver","artifact_id":second.run}});
    assert_eq!(stage(origins.selected(&detail).unwrap()), "2.5 mm · 재후처리");
    assert_eq!(kind(origins.selected(&detail).unwrap()), "RF 검증");
    assert_eq!(revision_label(&second, true), format!("검증 기준 개정 {} · 현재 개정에서 등록", first.revision));
    assert_eq!(stage(origins.latest(first.job).unwrap().as_ref().unwrap()), "2.5 mm · 해석");
    assert!(origins.latest(second.job).is_none());
    assert!(origins.row(&detail["source"]).is_none());
    assert!(origins.selected(&json!({"source":{"kind":"solver","artifact_id":first.run}})).is_none());
    assert!(origins.selected(&json!({"source":{"kind":"network","artifact_id":second.run}})).is_none());
}

/// @brief 같은 격자와 개정에 등록해도 단독 실행이 캠페인이나 사용자 설계로 바뀌지 않는다.
#[test]
fn standalone_selection_does_not_inherit_the_latest_campaign()
{
    let source = DesktopReferenceSource
    {
        campaign: None, name: "고정 PEC 다이폴".to_owned(), case_id: "pec-dipole-nf2ff".to_owned(), grid_mm: 3.0,
        phase: "solve".to_owned(), revision: Uuid::new_v4(), job: Uuid::new_v4(), run: Uuid::new_v4(),
    };
    let campaign = DesktopReferenceSource
    {
        campaign: Some(Uuid::new_v4()), job: Uuid::new_v4(), run: Uuid::new_v4(), ..source.clone()
    };
    let mut origins = Origins::default();
    origins.latest = Some((campaign.job, Ok(campaign.clone())));
    origins.rows.insert(source.run, Ok(source.clone()));
    origins.selected = Some(source.clone());
    let detail = json!({"source":{"kind":"solver","artifact_id":source.run}});
    let selected = origins.selected(&detail).unwrap();
    assert_eq!(kind(origins.row(&detail["source"]).unwrap().as_ref().unwrap()), "단독 참조");
    assert_eq!(kind(selected), "단독 참조");
    assert_eq!(kind(origins.latest(campaign.job).unwrap().as_ref().unwrap()), "RF 검증");
    assert_eq!(stage(selected), "3 mm · 해석");
    assert_eq!(revision_label(selected, false), format!("참조 기준 개정 {} · 과거 개정에서 등록", source.revision));
    assert_eq!(revision_label(selected, true), format!("참조 기준 개정 {} · 현재 개정에서 등록", source.revision));
}

/// @brief 단독 참조를 취소했을 때 앞서 게시한 캠페인의 결과를 안내하지 않는다.
#[test]
fn standalone_cancellation_uses_the_selected_scope()
{
    let mut source = DesktopReferenceSource
    {
        campaign: None, name: "고정 PEC 다이폴".to_owned(), case_id: "pec-dipole-nf2ff".to_owned(), grid_mm: 2.0,
        phase: "solve".to_owned(), revision: Uuid::new_v4(), job: Uuid::new_v4(), run: Uuid::new_v4(),
    };
    let job = DesktopSolverAttempt
    {
        job: source.job, revision: Some(source.revision), title: "openEMS 해석", state: "cancelled".to_owned(),
        active: false, is_run: true, error_code: None,
    };
    let (title, hint) = message(&source, &job, false);
    assert_eq!(title, "단독 참조 작업 취소");
    assert!(hint.contains("게시되지 않았습니다"));
    source.campaign = Some(Uuid::new_v4());
    assert_eq!(message(&source, &job, false).0, "RF 검증 작업 취소");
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
