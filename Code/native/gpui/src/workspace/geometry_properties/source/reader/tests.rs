//! @brief 원문 파일과 채택 해시, 인용 줄의 관계를 작은 독립 사본으로 검증한다.

use super::Document;
use serde_json::json;

fn copper() -> Document
{
    let review = json!({
        "sha256": "파일 해시", "record_hash": "채택 해시", "file_name": "400059.GTL",
        "gerber": "1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\r\n8\r\n9\r\n10\r\n11\r\n12\r\n13\r\n"
    });
    Document::checked(None, "검수.zip".into(), "top_copper", review)
}

/// @brief 화면 너비를 넘는 원문 PDF도 사용자가 붙인 사본 이름 대신 확장자까지 원래 제목에 남긴다.
#[test]
fn long_pdf_heading_keeps_the_original_file_name()
{
    let name = "NORDIC_NWP008__nWP008_4_printed_monopole_antenna_for_2.45_GHz.pdf";
    let file = Document::checked(None, "출처 원문.pdf".into(), "pdf", json!({"file_name": name}));
    assert_eq!(file.title(), format!("원문 PDF · {name}"));
}

/// @brief 복원된 같은 파일에서는 줄을 유지하고 외부 저장 사본은 자동으로 이어받지 않는다.
#[test]
fn identical_source_keeps_its_position_after_recheck()
{
    let mut file = copper();
    assert!(file.seek(7));
    file.saved = Some("이전 사본.GTL".into());
    let next = Document::checked(Some(&file), file.path.clone(), file.role, file.review.clone());
    let lines = next.lines().unwrap();
    assert_eq!(lines.label(), "원문 8~13줄 · 총 13줄");
    assert_eq!(lines.previous(), 0);
    assert_eq!(next.title(), "상부 동박 · 400059.GTL");
    assert!(next.saved.is_none());
}

/// @brief 이름이 같아도 경로와 역할, 채택 또는 원문 해시가 달라지면 처음부터 읽는다.
#[test]
fn different_file_or_record_resets_selection()
{
    let mut file = copper();
    assert!(file.seek(12));
    let checked = |path, role, review| Document::checked(Some(&file), path, role, review).first;
    assert_eq!(checked("다른.zip".into(), file.role, file.review.clone()), 0);
    assert_eq!(checked(file.path.clone(), "outline_reference", file.review.clone()), 0);
    for key in ["record_hash", "sha256"]
    {
        let mut changed = file.review.clone();
        changed[key] = json!("다른 해시");
        assert_eq!(checked(file.path.clone(), file.role, changed), 0);
    }
}

/// @brief 마지막 줄, 빈 원문과 PDF에는 범위 밖의 줄 이동을 적용하지 않는다.
#[test]
fn last_page_and_non_gerber_bounds()
{
    let mut file = copper();
    let first = file.lines().unwrap();
    assert_eq!(first.label(), "원문 1~12줄 · 총 13줄");
    assert!(file.seek(first.end));
    assert!(!file.seek(13));
    assert_eq!(file.lines().unwrap().label(), "원문 13~13줄 · 총 13줄");
    for review in [json!({"gerber": ""}), json!({"pdf_pages":[1,2,3]})]
    {
        let mut other = Document::checked(Some(&file), file.path.clone(), file.role, review);
        assert!(other.lines().is_none());
        assert!(!other.seek(0));
    }
}

/// @brief 같은 인용 순번도 선택한 원문에 따라 실제 줄을 찾아야 한다.
#[test]
fn citation_indices_are_local_to_the_member()
{
    let evidence = json!({"members":[
        {"role":"top_copper","spans":[{"start":1},{"start":8}]},
        {"role":"outline_reference","spans":[{"start":129},{"start":141}]}
    ]});
    let mut file = copper();
    assert_eq!(file.citations(&evidence)[1]["start"], 8);
    file.role = "outline_reference";
    assert_eq!(file.citations(&evidence)[1]["start"], 141);
    file.role = "schematic_layout";
    assert!(file.citations(&evidence).is_empty());
}

/// @brief 확장자 오류와 대상 폴더 충돌은 이미 대조한 위치와 이전 사본을 유지한다.
#[test]
fn target_errors_preserve_last_successful_copy()
{
    use super::feedback::SaveFailure;
    use std::path::Path;
    use tracewave_core::Error;

    let mut file = copper();
    assert!(file.seek(7));
    let previous = Path::new("검증 사본.GTL");
    file.saved_copy(previous, Ok(())).unwrap();
    for (path, cause, instruction) in [
        ("target.extension", Error::Schema("확장자 오류"), ".GTL"),
        ("target", Error::Conflict("이미 있습니다."), "이미 있습니다."),
        ("target", Error::Io(std::io::Error::other("쓰기 오류")), "다른 폴더"),
    ]
    {
        let error = Error::FieldContext { cause: Box::new(cause), path };
        let result = file.saved_copy(Path::new("실패.txt"), Err(error));
        assert!(matches!(result, Err(SaveFailure::Target(message)) if message.contains(instruction)));
        assert_eq!(file.saved.as_deref(), Some(previous));
        assert_eq!(file.first, 7);
    }
}

/// @brief 원본이 사라지거나 개정이 바뀌면 같은 종류의 오류여도 이전 사본 열기를 막는다.
#[test]
fn source_errors_invalidate_pdf_opening()
{
    use super::feedback::SaveFailure;
    use std::path::Path;
    use tracewave_core::Error;

    for cause in [
        Error::Conflict("다른 개정"), Error::Schema("원본 누락"),
        Error::Integrity("원문 해시 불일치"), Error::Io(std::io::Error::other("읽기 오류")),
    ]
    {
        let mut file = copper();
        file.saved = Some("회로.pdf".into());
        let result = file.saved_copy(Path::new("다른.pdf"), Err(cause));
        assert!(matches!(result, Err(SaveFailure::Source(_))));
        assert!(file.saved.is_none());
    }
}

/// @brief 원본이 온전해도 이미 저장한 회로 PDF만 바뀌었으면 복구할 대상을 구분한다.
#[test]
fn saved_pdf_is_not_the_archive()
{
    use super::Failure;

    let (title, action, hint) = Failure::SavedPdf.instructions();
    assert_eq!(title, "저장한 PDF 대조 실패");
    assert!(action.contains("ZIP"));
    assert!(hint.contains("새 이름"));
    assert_ne!(title, Failure::Source.instructions().0);
}
