//! @brief 표면층 입력, 검토 원본과 개정 왕복을 독립 프로젝트에서 점검한다.

use super::model::{Fields, Source};
use super::review::em_status;
use serde_json::{Value, json};
use std::path::PathBuf;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 시험에서 고유하게 만든 폴더만 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief 도체 두께와 기준면만 확정하고 고정 원본과 과거 S11의 참조를 유지한다.
fn independent() -> (Folder, Project)
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    for (key, si) in [("z_min", 0.0), ("thickness", 0.000035)]
    {
        document["stackup"][0][key]["value_si"] = json!(si);
        document["stackup"][0][key]["status"] = json!("user_entered");
    }
    let path = std::env::temp_dir().join(format!("tracewave-surface-{}", Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let project = Project::create(&folder.0.join("project"), &document).unwrap();
    (folder, project)
}

/// @brief 하면의 본드플라이와 미정 Y가 있는 직사각형 개구 두 개를 구성한다.
fn bottom(source: &Source) -> Fields
{
    let mut fields = source.fields.clone();
    for (key, value) in [
        ("name", "하면 접착층"), ("kind", "bondply"), ("side", "bottom"),
        ("offset", "0.005"), ("thickness", "0.015"), ("supply_thickness", "0.02"),
        ("coverage", "rectangle"), ("x", "0"), ("y", "1"), ("width", "30"), ("height", "20"),
    ]
    {
        fields.values.insert(key.to_owned(), json!(value));
    }
    fields.values.insert("visible".to_owned(), json!(false));
    fields.values.insert("include_in_export".to_owned(), json!(true));
    fields.openings = vec!["1 2 3 4".to_owned(), "8 - 2 3".to_owned()];
    fields.reason = "제조 원문 확인".to_owned();
    fields
}

/// @brief Y 미정인 개구 뒤의 오류만 정정하고 원점 바깥의 음수 좌표는 허용한다.
#[test]
fn rejected_opening_preserves_missing_values_and_original_number()
{
    let (_folder, project) = independent();
    let source = Source::first(&project).unwrap();
    let mut fields = bottom(&source);
    assert_eq!(fields.invalid_opening(), None);
    for raw in ["10 12 -2 3", "10 12 1 0", "10 12 1", "10 12 NaN 3", "10 12 1 3 2"]
    {
        fields.openings.push(raw.to_owned());
        assert_eq!(fields.invalid_opening(), Some(2));
        assert!(source.review(&project, fields.clone(), false).is_err());
        fields.openings.pop();
    }
    fields.openings.push("-1 -2 1 3".to_owned());
    assert_eq!(fields.invalid_opening(), None);
}

/// @brief 미리보기, 실제 ID의 적용과 재열기 후 재전송은 단일 개정에 대응한다.
#[test]
fn creates_surface_with_separate_openings_and_replays_receipt()
{
    let (folder, mut project) = independent();
    let source = Source::first(&project).unwrap();
    assert!(source.id.is_none());
    let original = project.read_revision(source.revision).unwrap();
    let fields = bottom(&source);
    let review = source.review(&project, fields.clone(), false).unwrap();
    let repeated = source.review(&project, fields.clone(), false).unwrap();
    assert_ne!(review.command, repeated.command);
    let preview = &review.report;
    assert!(preview["record_id"].is_string());
    assert_eq!(em_status(preview), "사용자 설정으로 해석 제외");
    let interval = &preview["stack_review"]["surfaces"][0]["interval_si"];
    assert!((interval[0].as_f64().unwrap() + 0.000020).abs() < 1.0e-15);
    assert!((interval[1].as_f64().unwrap() + 0.000005).abs() < 1.0e-15);
    assert_eq!(project.head(), source.revision);
    let mut stale = fields.clone();
    stale.openings.pop();
    assert!(review.apply(&mut project, &stale).is_err());
    let receipt = review.apply(&mut project, &fields).unwrap();
    let id = receipt.changed_ids[0];
    assert_ne!(json!(id), preview["record_id"]);
    assert_eq!(project.saved_revision(), source.revision);
    assert!(Source::open(&project, Some(id)).is_err());
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut project = Project::open(&folder.0.join("project")).unwrap();
    assert_eq!(review.apply(&mut project, &fields).unwrap(), receipt);
    assert_eq!(project.history_status().undo_count, 1);
    let stored = Source::first(&project).unwrap();
    assert_eq!(stored.id, Some(id));
    assert_eq!(stored.fields.openings, fields.openings);
    assert_eq!(stored.fields.values["visible"], false);
    assert_eq!(stored.fields.values["include_in_export"], true);
    assert_eq!(stored.fields.values["include_in_em"], false);
    assert_eq!(stored.report["source_refs"], preview["source_refs"]);
    let edited = project.read_revision(stored.revision).unwrap();
    assert_eq!(edited["stackup"], original["stackup"]);
    assert_eq!(edited["extensions"]["rfad.network-library"], original["extensions"]["rfad.network-library"]);
    assert_eq!(project.read_revision(source.revision).unwrap(), original);
}

/// @brief 행 하나를 편집할 때 나머지 개구와 출처를 그대로 보관하고 삭제에도 별도 검토를 요구한다.
#[test]
fn edits_one_opening_and_previews_removal_without_publication()
{
    let (_folder, mut project) = independent();
    let source = Source::first(&project).unwrap();
    let original = bottom(&source);
    let review = source.review(&project, original.clone(), false).unwrap();
    let created = review.apply(&mut project, &original).unwrap();
    project.save(created.new_revision).unwrap();
    let source = Source::first(&project).unwrap();
    let mut fields = source.fields.clone();
    fields.openings[0] = "1 2 3 5".to_owned();
    fields.reason = "첫 개구 길이 확인".to_owned();
    assert_eq!(fields.changes(&source.fields).unwrap(), json!({"openings": "1 2 3 5\n8 - 2 3"}));
    assert!(source.review(&project, fields.clone(), true).is_err());
    let updated = source.review(&project, fields.clone(), false).unwrap().apply(&mut project, &fields).unwrap();
    project.save(updated.new_revision).unwrap();
    let before = project.read_revision(created.new_revision).unwrap();
    let after = project.read_revision(updated.new_revision).unwrap();
    let ext = "rfad.physical_setup";
    let old = &before["extensions"][ext]["surfaces"][0];
    let new = &after["extensions"][ext]["surfaces"][0];
    assert_eq!(old["id"], new["id"]);
    assert_eq!(old["openings"][1], new["openings"][1]);
    assert_eq!(old["openings"][0]["width"], new["openings"][0]["width"]);
    assert_eq!(new["openings"][0]["height"]["source_refs"].as_array().unwrap().len(), 2);
    let current = Source::first(&project).unwrap();
    let mut remove = current.fields.clone();
    remove.reason = "삭제 검토".to_owned();
    let pending = current.review(&project, remove, true).unwrap();
    assert_eq!(pending.report["records"]["surface"], json!([]));
    assert_eq!(project.head(), updated.new_revision);
}

/// @brief 미정과 서로 다른 잘못된 입력을 검토에서 차단한다.
#[test]
fn invalid_and_hidden_input_cannot_change_saved_project()
{
    let (_folder, project) = independent();
    let source = Source::first(&project).unwrap();
    let mut fields = bottom(&source);
    fields.reason.clear();
    assert!(source.review(&project, fields, false).is_err());
    for (key, value) in [("kind", "solder_mask"), ("coverage", "board"), ("thickness", "-1"), ("offset", "-1")]
    {
        let mut fields = bottom(&source);
        fields.values.insert(key.to_owned(), json!(value));
        assert!(source.review(&project, fields, false).is_err());
    }
    for openings in [vec!["".to_owned()], vec!["1 2 3".to_owned()], vec!["0 0 1 1".to_owned(); 9]]
    {
        let mut fields = bottom(&source);
        fields.openings = openings;
        assert!(source.review(&project, fields, false).is_err());
    }
    assert_eq!(project.head(), source.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 해석 포함 요청만으로 미지원 형상을 해석 가능하다고 표시하지 않는다.
#[test]
fn distinguishes_unsupported_surface_from_user_exclusion()
{
    let (_folder, project) = independent();
    let source = Source::first(&project).unwrap();
    let mut fields = source.fields.clone();
    fields.reason = "재료 후보 검토".to_owned();
    fields.values.insert("kind".to_owned(), json!("ferrite"));
    fields.values.insert("name".to_owned(), json!("페라이트"));
    fields.values.insert("include_in_em".to_owned(), json!(true));
    let review = source.review(&project, fields, false).unwrap();
    assert_eq!(em_status(&review.report), "현재 해석기가 지원하지 않는 표면층");
    assert_eq!(project.head(), source.revision);
}
