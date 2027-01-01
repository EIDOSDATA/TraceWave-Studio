//! @brief 전층 목록과 개별 판독 근거 및 실패 작업의 보존 범위를 확인한다.

use super::*;

/// @brief 총두께와 봉인본, 출력·검수·제조 승인 단계는 각각 자기 근거로만 표시한다.
#[test]
fn job_summary_keeps_the_sealed_source_and_unissued_status()
{
    let source = json!({"snapshot_id":"abcde012-1111-4111-8222-0123456789ab"});
    let job = json!({"GeneralSpecs":{"BoardThickness":1.07},"MaterialStackup":[{"Thickness":1.0}]});
    assert_eq!(plan::board_summary(&job,Some(&source)), "기판 전체 두께 1.07 mm · 봉인 원본 abcde012");
    assert_eq!(plan::board_summary(&job,None), "기판 전체 두께 1.07 mm · 봉인 원본 미기록");
    let incomplete = json!({"MaterialStackup":job["MaterialStackup"]});
    assert_eq!(plan::board_summary(&incomplete,None), "기판 전체 두께 미기록 · 봉인 원본 미기록");
    assert_eq!(plan::heading("적층"), "적층 · 생성 전 · 검수 미실행 · 제조 승인 미정");
}

/// @brief 같은 개정을 두 번 발행해도 재검수는 원래 발행을 가리키고 실패 시 다른 작업으로 바뀌지 않는다.
#[test]
fn job_history_identifies_the_selected_publication_and_verification_target()
{
    let old = "54dc60cc-4183-4eaa-865e-131b3f443c2f";
    let mut item = json!({"operation_method":"export.build","job_id":old,
        "snapshot":{"revision_id":Uuid::from_u128(100)}});
    assert_eq!(history::origin(&item).as_deref(),Some("발행 54dc60cc"));
    item["job_id"] = json!("63ff8ba1-2222-4333-8444-0123456789ab");
    assert_eq!(history::origin(&item).as_deref(),Some("발행 63ff8ba1"));
    item["job_id"] = json!("c1c18c5a-f7b0-49d8-84cc-55a871bbce0a");
    item["operation_method"] = json!("export.verify");
    item["result"] = json!({"original_job_id":old});
    assert_eq!(history::origin(&item).as_deref(),Some("재검수 c1c18c5a · 원 발행 54dc60cc"));
    item["result"] = Value::Null;
    item["state"] = json!("failed");
    assert_eq!(history::origin(&item).as_deref(),Some("재검수 c1c18c5a · 원 발행 미기록"));
    item["job_id"] = json!("bad-id");
    assert!(history::origin(&item).is_none());
}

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
