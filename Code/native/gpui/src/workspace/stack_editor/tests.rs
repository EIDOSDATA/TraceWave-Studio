//! @brief 창 없이 적층 검토와 실제 저장 경계를 확인한다.

use super::model::{Fields, Source};
use super::section::{millimeters, nominal};
use serde_json::{Value, json};
use std::path::PathBuf;
use tracewave_core::{LengthDisplayUnit, Project};
use uuid::Uuid;

/// @brief 이번 시험에서만 만든 임시 폴더를 프로젝트를 닫은 뒤 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief 원본 프로젝트와 분리된 빈 기판을 만든다.
fn blank() -> (Folder, PathBuf, Project)
{
    let path = std::env::temp_dir().join(format!("tracewave-stack-{}", Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let design = Project::create_desktop_blank(&folder.0, "design", "기본 적층 시험", LengthDisplayUnit::Micrometer).unwrap();
    let project = Project::open(&design).unwrap();
    (folder, design, project)
}

/// @brief 두께가 미정이거나 영에 가까울 때에도 구분해 표시한다.
#[test]
fn distinguishes_missing_zero_and_small_values()
{
    assert_eq!(nominal(""), "미정");
    assert_eq!(nominal("1.60"), "1.60 mm");
    assert_eq!(millimeters(&Value::Null), "미정");
    assert_eq!(millimeters(&json!(0.0)), "0");
    assert_eq!(millimeters(&json!(0.000035)), "0.035");
    assert_eq!(millimeters(&json!(-0.000015)), "-0.015");
    assert_ne!(millimeters(&json!(1.0e-15)), "0");
}

/// @brief 표시 필드의 순서가 바뀌어도 원본 두께를 불필요하게 재입력하지 않는다.
#[test]
fn sends_only_edited_fields_and_requires_reason()
{
    let initial = Fields::read(&json!({
        "fields": [
            {"key": "scope", "value": "base"},
            {"key": "nominal", "value": "1.60"},
        ],
    })).unwrap();
    let mut draft = initial.clone();
    draft.reason = "범위 변경".to_owned();
    assert!(draft.changes(&initial).is_err());
    draft.scope = "with_surfaces".to_owned();
    assert_eq!(draft.changes(&initial).unwrap(), json!({"scope": "with_surfaces"}));
    draft.reason = "  ".to_owned();
    assert!(draft.changes(&initial).is_err());
    draft.reason = "미정 유지".to_owned();
    draft.nominal.clear();
    draft.scope = initial.scope.clone();
    assert_eq!(draft.changes(&initial).unwrap(), json!({"nominal": ""}));
}

/// @brief 범위만 변경해도 사유를 받으며 글자 수를 바이트 수로 오인하지 않는다.
#[test]
fn changed_scope_routes_invalid_reason_to_its_own_field()
{
    let original = Fields { nominal: "1.2".into(), scope: "base".into(), reason: String::new() };
    let mut input = original.clone();
    assert!(!input.needs_reason(&original));
    input.scope = "with_surfaces".into();
    assert!(input.needs_reason(&original));
    input.reason = "검".repeat(512);
    assert!(!input.needs_reason(&original));
    input.reason.push('토');
    assert!(input.needs_reason(&original));
}

/// @brief 소수점 오류와 영 두께는 각각 교정이 필요하고, 비어 있는 명목값은 미정으로 검토할 수 있다.
#[test]
fn malformed_zero_and_unknown_nominal_values_are_distinct()
{
    let (_folder, _design, project) = blank();
    let source = Source::open(&project).unwrap();
    let fields = |nominal: &str| Fields
    {
        nominal: nominal.to_owned(),
        scope: if source.fields.scope == "base" { "with_surfaces" } else { "base" }.to_owned(),
        reason: "기본 적층 범위 확인".to_owned(),
    };
    assert!(matches!(source.review(&project, fields("1.2.3")), Err(tracewave_core::Error::Unit(_))));
    assert!(matches!(source.review(&project, fields("0.0000")), Err(tracewave_core::Error::Schema(_))));
    let missing = source.review(&project, fields("")).unwrap();
    assert!(Fields::read(&missing.report).unwrap().nominal.is_empty());
    assert!(missing.report["stack_review"]["nominal_difference_si"].is_null());
    assert_eq!(project.head(), source.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 검토 이후 값 또는 사유가 바뀌면 코어에 적용하지 않는다.
#[test]
fn stale_review_and_invalid_thickness_leave_project_unchanged()
{
    let (_folder, _design, mut project) = blank();
    let source = Source::open(&project).unwrap();
    let mut fields = Fields
    {
        nominal: "-1".to_owned(),
        scope: "base".to_owned(),
        reason: "설계 검토".to_owned(),
    };
    assert!(source.review(&project, fields.clone()).is_err());
    fields.nominal = "1.6".to_owned();
    let review = source.review(&project, fields.clone()).unwrap();
    for key in ["nominal", "scope", "reason"]
    {
        let mut changed = fields.clone();
        match key
        {
            "nominal" => changed.nominal.clear(),
            "scope" => changed.scope.clear(),
            _ => changed.reason.push('값'),
        }
        assert!(review.apply(&mut project, &changed).is_err());
    }
    assert_eq!(project.head(), source.revision);
    assert_eq!(project.saved_revision(), source.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 검토와 적용, 저장을 분리하고 재열기 후 같은 명령이 중복 개정을 만들지 않는지 확인한다.
#[test]
fn reviewed_change_saves_once_and_preserves_original_stack()
{
    let (_folder, design, mut project) = blank();
    let source = Source::open(&project).unwrap();
    let old = project.read_revision(source.revision).unwrap();
    let fields = Fields
    {
        nominal: "1.6".to_owned(),
        scope: "base".to_owned(),
        reason: "기판 원문 확인".to_owned(),
    };
    let review = source.review(&project, fields.clone()).unwrap();
    assert_eq!(project.head(), source.revision);
    assert_eq!(review.report["stack_review"]["base_sum_si"], Value::Null);
    let applied = review.apply(&mut project, &fields).unwrap();
    assert_ne!(applied, source.revision);
    assert_eq!(project.head(), applied);
    assert_eq!(project.saved_revision(), source.revision);
    assert!(Source::open(&project).is_err());
    project.save(applied).unwrap();
    drop(project);

    let mut reopened = Project::open(&design).unwrap();
    assert_eq!(review.apply(&mut reopened, &fields).unwrap(), applied);
    assert_eq!(reopened.history_status().undo_count, 1);
    let saved = Source::open(&reopened).unwrap();
    assert_eq!(saved.revision, applied);
    assert_eq!(saved.fields.nominal, "1.6");
    assert_eq!(saved.fields.scope, "base");
    assert_eq!(saved.report["source_refs"], review.report["source_refs"]);
    assert_eq!(saved.report["stack_review"], review.report["stack_review"]);
    assert_eq!(reopened.read_revision(applied).unwrap()["stackup"], old["stackup"]);
    assert_eq!(reopened.read_revision(source.revision).unwrap(), old);
}
