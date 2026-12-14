//! @brief 선택 수와 실제 원문을 섞거나 다른 발행의 복원 정보를 노출하지 않는다.

use super::*;

/// @brief 미리보기 일부만 받은 경우 전체 근거의 통계처럼 표시하지 않는다.
#[test]
fn counts_records_independently_from_files()
{
    let items = json!([
        {"copy_state":"included", "selected_for_copy":false},
        {"copy_state":"external_storage_reference_only", "selected_for_copy":true},
        {"copy_state":"registered_reference_only", "selected_for_copy":false},
        {"copy_state":"no_file_record", "selected_for_copy":false}
    ]);
    let text = coverage(rows(&items), 65);
    assert!(text.contains("전체 65건 중 표시 근거 4건 기준"));
    assert!(text.contains("사본 선택 1건 · 원문 포함 1건"));
    assert!(text.contains("참조만 1건 · 외부 참조 1건 · 파일 기록 없음 1건"));
}

/// @brief 등록 원문을 제외한 선택과 파일이 유실된 상태는 구분한다.
#[test]
fn reads_archived_reference_without_rewriting_the_path()
{
    for (code, caption) in [("source_omitted", "선택에서 제외"), ("source_missing", "등록 원문 없음"),
        ("external_reference", "외부 저장소 참조")]
    {
        let row = json!({"uri":"다른 파일", "reference":{"uri":"projects/한글/원본"}, "reason":code});
        assert_eq!(omission(&row), format!("{caption} · projects/한글/원본"));
    }
}

/// @brief 같은 개정에서도 발행, 봉인 원본, 프로젝트 또는 복원 조건이 다르면 대조 상태를 옮기지 않는다.
#[test]
fn binds_verified_scope_to_the_published_source()
{
    let record = json!({"profile":"p","project_id":"a","revision_id":"r","snapshot_id":"s","package_id":"x"});
    let mut scope = json!({"profile":"p","project_id":"a","revision_id":"r","snapshot_id":"s",
        "zip_entries":5,"content_hash":"d".repeat(64),"items":[]});
    let checked = Verified::new(record.clone(), scope.clone()).unwrap();
    assert!(checked.matches(&record));
    let mut other = record.clone();
    other["package_id"] = json!("y");
    assert!(!checked.matches(&other));
    for field in ["profile", "project_id", "revision_id", "snapshot_id", "content_hash", "zip_entries"]
    {
        let mut wrong = scope.clone();
        wrong[field] = json!("다른 원본");
        assert!(Verified::new(record.clone(), wrong).is_err());
    }
    other["snapshot_id"] = Value::Null;
    scope["snapshot_id"] = Value::Null;
    scope["items"] = Value::Null;
    scope["omitted"] = json!([]);
    scope["saved_revision"] = json!("이전 개정");
    scope["scope"] = json!({"sessions_and_jobs":"omitted","execution_on_restore":true});
    assert!(Verified::new(other.clone(), scope.clone()).is_err());
    scope["scope"]["execution_on_restore"] = json!(false);
    assert!(Verified::new(other, scope).is_ok());
}
