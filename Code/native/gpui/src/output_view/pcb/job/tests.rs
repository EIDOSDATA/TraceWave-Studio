//! @brief 전층 목록과 개별 판독 근거 및 실패 작업의 보존 범위를 확인한다.

use super::*;

/// @brief 선언한 제조 파일과 실제 발행기가 붙일 네 파일 외에 타 형식이나 드릴을 추정하지 않는다.
#[test]
fn job_plan_preserves_file_order_and_unissued_status()
{
    let files = [json!({"Path":"mask.gbr","FileFunction":"Soldermask,Top","FilePolarity":"Negative"}),
        json!({"Path":"outline.gbr","FileFunction":"Profile,NP","FilePolarity":"Positive"})];
    let rows = plan::entries(&files);
    let names = rows.iter().map(|row| row.cells[0].as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["mask.gbr","outline.gbr","fabrication.gbrjob","validation.json","sidecar.json","manifest.json"]);
    assert!(rows.iter().all(|row| row.cells[2] == "생성 전" && row.cells[3] == "미실행"));
    assert_eq!(rows[0].cells[1], "Soldermask,Top · 음 극성");
    assert!(plan::dimensions(&Value::Null).is_none());
    let drill = [json!({"Path":"plated.xnc","FileFunction":"Plated,1,2,PTH","FilePolarity":"Positive"})];
    assert_eq!(plan::entries(&drill)[0].cells[1], "Plated,1,2,PTH · Job 표기 양 극성");
}

/// @brief 판독한 파일의 형식 검사와 보고서 등록, 실측·제조 승인 여부를 분리한다.
#[test]
fn job_history_does_not_project_file_passes_onto_a_different_artifact()
{
    let image = json!({"role":"fabrication_geometry"});
    let report = json!({"profile":"rfad.exchange.cam/0.1","status":"passed_profile",
        "reader":{"files":3,"holes":0,"images":[{"path":"top.gbr"}]},"recipient_application_verified":false});
    let mut item = json!({"state":"completed","profile":report["profile"],"report":report,
        "verification":report,"operation_method":"export.build",
        "result":{"status":"generated_unverified","artifacts":[image]}});
    assert!(history::scope(&item).contains("제조 승인 미정"));
    assert_eq!(history::basis(&item, &image, "top.gbr"), "형상 판독");
    assert_eq!(history::basis(&item, &image, "other.gbr"), "확인 보류");
    item["operation_method"] = json!("export.verify");
    item["result"] = json!({"original_job_id":Uuid::from_u128(7),"artifacts":[{"role":"verification"}]});
    assert!(history::scope(&item).contains("별도 재검수 · 이 작업의 등록 파일 1개"));
    item["verification"]["recipient_application_verified"] = json!(true);
    assert_eq!(history::basis(&item, &image, "top.gbr"), "확인 보류");
    let failure = json!({"state":"failed","error":{"code":"E_HASH"}});
    assert_eq!(history::scope(&failure), "E_HASH · 작업 실패 · 등록 파일 0개 · 검수 통과 근거 없음");
}
