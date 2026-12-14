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
