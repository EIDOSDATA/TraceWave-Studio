//! @brief 기존 공개 시나리오와 독립 설치 조건의 읽기, 삭제와 이력 경계를 확인한다.

use super::*;

/// @brief 공개 시나리오는 세 필드로 고정하고 같은 이름의 다른 시나리오에 조건을 전파하지 않는다.
#[test]
fn conditions_keep_rc10_scenario_shape()
{
    let previous = source();
    let edit = json!({"record_id": FIRST, "reason": REASON, "changes": change()});
    let saved = prepare(&previous, &edit).unwrap().document;
    let row = &saved["extensions"][KEY]["scenarios"][0];
    assert_eq!(*row, json!({
        "id": FIRST, "name": "케이스 배치 검토",
        "source_refs": ["원본 도면 1", format!("사용자 변경 사유: {REASON}")],
    }));
    assert_eq!(review(&saved, FIRST, &["temperature"]).unwrap()["missing_required"], json!([]));
    assert_eq!(review(&saved, SECOND, &["temperature"]).unwrap()["missing_required"], json!(["temperature"]));
    let mut invalid = saved.clone();
    invalid["extensions"][EXTENSION][Uuid::nil().to_string()] = json!({});
    assert!(model(&invalid).is_err());
    let mut duplicate = saved.clone();
    duplicate["extensions"][KEY]["scenarios"][0][CONDITIONS] = saved["extensions"][EXTENSION][FIRST.to_string()].clone();
    assert!(model(&duplicate).is_err());
    assert!(physical_setup::archive_commands(&previous, &invalid, &[FIRST], false).is_err());
}

/// @brief 이전 인라인 기록은 읽어도 바뀌지 않으며 명시 편집에서만 출처와 함께 새 형식으로 옮긴다.
#[test]
fn legacy_record_read_and_explicit_update()
{
    let mut document = source();
    let values = json!({"orientation": {"value": "기판 윗면 +Z", "source_refs": ["기존 원문"]}});
    document["extensions"][KEY]["scenarios"][0][CONDITIONS] = values.clone();
    let original = document.clone();
    assert_eq!(review(&document, FIRST, &["orientation"]).unwrap()["missing_required"], json!([]));
    let edit = json!({"record_id": FIRST, "reason": REASON, "changes": {"name":"설치 검토 2"}});
    let revised = prepare(&document, &edit).unwrap().document;
    assert_eq!(document, original);
    assert_eq!(revised["extensions"][EXTENSION][FIRST.to_string()], values);
    assert!(revised["extensions"][KEY]["scenarios"][0].get(CONDITIONS).is_none());
    let (forward, reverse) = physical_setup::archive_commands(&document, &revised, &[FIRST], false).unwrap();
    assert_eq!(forward["payload"]["conditions"], values);
    assert_eq!(reverse["payload"]["record"][CONDITIONS], values);
}

/// @brief 설치 조건이 있는 시나리오 삭제가 다른 ID에 영향을 주거나 고아 항목을 남기지 않는다.
#[test]
fn remove_scenario_detaches_only_its_own_fields()
{
    let mut document = source();
    let remove = json!({
        "section": "scenario", "record_id": SECOND, "operation": "remove", "changes": {},
        "reason": "보조 설치 검토 종료", "step_token": null,
    });
    for id in [SECOND, FIRST]
    {
        let edit = json!({"record_id": id, "reason": REASON, "changes": change()});
        document = prepare(&document, &edit).unwrap().document;
        let admission = StepAdmission
        {
            reviewed: None,
            worker: None,
            busy: false,
        };
        let updated = physical_setup::prepare(&document, &remove, admission).unwrap().document;
        let extension = &updated["extensions"][EXTENSION];
        assert!(extension.get(SECOND.to_string()).is_none());
        if id == FIRST
        {
            assert_eq!(extension[FIRST.to_string()], document["extensions"][EXTENSION][FIRST.to_string()]);
            let mut changed = updated.clone();
            changed["extensions"][EXTENSION][FIRST.to_string()]["orientation"]["value"] = json!("다른 방향");
            assert!(physical_setup::archive_commands(&document, &changed, &[SECOND], false).is_err());
        }
        else
        {
            assert!(updated["extensions"].get(EXTENSION).is_none());
        }
        let (forward, reverse) = physical_setup::archive_commands(&document, &updated, &[SECOND], false).unwrap();
        assert_eq!(forward["payload"]["record"], Value::Null);
        assert_eq!(reverse["payload"]["conditions"], document["extensions"][EXTENSION][SECOND.to_string()]);
    }
}
