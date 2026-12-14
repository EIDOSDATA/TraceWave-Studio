//! @brief 작업 행과 속성의 대상, 입력 개정 및 고유한 실행 연결을 대조한다.

use super::*;
use serde_json::json;

/// @brief 같은 격자의 단독 참조와 캠페인 재후처리도 소유 ID를 달리 해석한다.
#[test]
fn one_grid_does_not_identify_the_owner_or_the_result()
{
    let mut source = DesktopReferenceSource
    {
        campaign: None,
        name: "고정 PEC 다이폴".to_owned(),
        case_id: "pec-dipole-nf2ff".to_owned(),
        grid_mm: 2.5,
        phase: "postprocess".to_owned(),
        revision: Uuid::from_u128(10),
        job: Uuid::from_u128(20),
        run: Uuid::from_u128(30),
    };
    let mut row = json!({"id":source.job, "run_id":source.run, "revision":source.revision,
        "reference":{"kind":"standalone","grid_mm":2.5,"phase":"postprocess","campaign":null}});
    assert_eq!(title(&row), "단독 참조 · 2.5 mm · 재후처리");
    assert!(check(&Ok(Some(source.clone())), &row).is_ok());
    assert!(relation(&row, source.revision, source.revision).contains("기준 개정"));
    assert!(check(&Ok(None), &row).is_err());
    let owner = Uuid::from_u128(40);
    row["reference"]["kind"] = json!("campaign");
    row["reference"]["campaign"] = json!(owner);
    assert_eq!(title(&row), "RF 검증 · 2.5 mm · 재후처리");
    assert!(check(&Ok(Some(source.clone())), &row).is_err());
    source.campaign = Some(owner);
    let verified = Ok(Some(source));
    assert!(check(&verified, &row).is_ok());
    row["run_id"] = json!(Uuid::from_u128(31));
    assert!(check(&verified, &row).is_err());
}

/// @brief 고정 사례 단서가 없는 일반 작업에만 원래 제목과 설계 개정 문구를 쓴다.
#[test]
fn invalid_reference_never_falls_back_to_design()
{
    let saved = Uuid::from_u128(1);
    let mut row = json!({"title":"openEMS 해석","revision":saved});
    assert_eq!(title(&row), "openEMS 해석");
    assert_eq!(relation(&row, saved, saved), "현재 편집과 같은 입력");
    assert!(check(&Ok(None), &row).is_ok());
    row["reference"] = json!({"kind":"unknown"});
    assert_eq!(title(&row), "참조 출처 미확인");
    assert!(check(&Ok(None), &row).is_err());
    assert!(check(&Err("E_HASH".to_owned()), &row).unwrap_err().contains("E_HASH"));
}

/// @brief 원본이 바뀌었을 때는 현재 화면에서 실행할 수 있는 복구 동작을 알린다.
#[test]
fn damaged_source_guides_the_user_back_to_the_current_selection()
{
    let damaged = Err("E_HASH".to_owned());
    let job = json!({"id":Uuid::from_u128(1)});
    let event = json!({"job_id":job["id"], "seq":1});
    assert!(check(&damaged, &job).unwrap_err().contains("현재 상태를 다시 조회"));
    assert!(check(&damaged, &event).unwrap_err().contains("같은 이벤트를 다시 선택"));
}
