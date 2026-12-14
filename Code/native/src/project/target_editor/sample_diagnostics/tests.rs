//! @brief 표본 오류 위치를 다시 읽어도 공개 필드 진단·저장 개정·입력 원문은 그대로 유지한다.

use super::{Project, Uuid, json};
use crate::Error;
use std::fs;

/// @brief 사용자 파일을 건드리지 않도록 별도 프로젝트를 만든다.
fn project_copy() -> (tempfile::TempDir, Project)
{
    let root = tempfile::tempdir().unwrap();
    let initial = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let project = Project::create(&root.path().join("표본"), &initial).unwrap();
    (root, project)
}

/// @brief 앞줄의 대역 이탈보다 뒷줄의 파싱 실패가 먼저 보고되는 원래 검증 순서를 지킨다.
#[test]
fn sample_index_follows_the_edit_diagnostic_without_writing()
{
    let (root, mut project) = project_copy();
    let base = project.head();
    let preset = Some("ble-centers/0.1");
    let state = root.path().join("표본").join("state.json");
    let before = fs::read(&state).unwrap();
    let command = Uuid::new_v4();
    let cases = [
        (json!(["2400 MHz", "문자 MHz", "2450 오타"]), 1, "E_UNIT"),
        (json!(["2402 MHz", "2450 오타"]), 1, "E_UNIT"),
        (json!(["2402 MHz", "1e-400 MHz"]), 1, "E_UNIT"),
        (json!(["2402 MHz", "2450"]), 1, "E_SCHEMA"),
        (json!(["2402 MHz", "X".repeat(129)]), 1, "E_RESOURCE"),
        (json!(["2400 MHz", "2450 MHz"]), 0, "E_SCHEMA"),
        (json!(["2402 MHz", "2450 MHz", "2.45 GHz"]), 2, "E_SCHEMA"),
        (json!(["2402 MHz", "2450 MHz", "2440 MHz"]), 2, "E_SCHEMA"),
    ];
    for (lines, expected, code) in cases
    {
        let draft = json!({"sampling.explicit":lines});
        let error = project.create_desktop_target(base, command, preset, &draft, "표본 검수").unwrap_err();
        assert!(error.to_string().starts_with(code), "{error}");
        match error
        {
            Error::Diagnostic { details, .. } => assert_eq!(details, json!({"field_path":"sampling.explicit"})),
            Error::FieldContext { path, .. } => assert_eq!(path, "sampling.explicit"),
            _ => panic!("명시 표본 진단 경로가 없습니다."),
        }
        assert_eq!(project.desktop_sample_error_index(base, None, preset, &draft), Some(expected));
    }
    assert_eq!(project.head(), base);
    assert_eq!(fs::read(state).unwrap(), before);
}

/// @brief 생략한 표본은 저장 개정에서 읽고 변경된 대역에 처음 걸리는 행만 반환한다.
#[test]
fn saved_samples_use_edited_band_and_reject_stale_context()
{
    let (_root, mut project) = project_copy();
    let preset = Some("ble-centers/0.1");
    let initial = project.head();
    let receipt = project.create_desktop_target(
        initial, Uuid::new_v4(), preset, &json!({}), "저장 표본",
    ).unwrap();
    let id = serde_json::from_value(receipt["target_id"].clone()).unwrap();
    let saved = project.head();
    project.save(saved).unwrap();
    let before = project.desktop_saved_target(Some(id)).unwrap();
    let changed = json!({"band.end.value":"2.418","band.end.unit":"GHz"});
    assert_eq!(project.desktop_sample_error_index(saved, Some(id), None, &changed), Some(9));
    assert_eq!(project.desktop_sample_error_index(initial, None, preset, &changed), None);
    assert_eq!(project.desktop_sample_error_index(saved, Some(Uuid::new_v4()), None, &changed), None);
    assert_eq!(project.desktop_sample_error_index(saved, Some(id), preset, &changed), None);
    for draft in [
        json!({"band.end.unit":"GHz"}),
        json!({"band.end.value":"2200"}),
        json!({"sampling.explicit":[]}),
        json!({"sampling.explicit":["2402 MHz","2480 MHz"]}),
        json!({"sampling.kind":"linear","sampling.count":"1"}),
    ]
    {
        assert_eq!(project.desktop_sample_error_index(saved, Some(id), None, &draft), None);
    }
    assert_eq!(project.desktop_saved_target(Some(id)).unwrap(), before);
    assert_eq!(project.saved_revision(), saved);
}
