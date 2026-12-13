//! @brief 실제로 저장된 도체의 출처를 읽고 다른 개정·다른 역할·원문 손상과 사본 덮어쓰기를 거부한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::fs;

/// @brief 인용 위치는 1부터 시작하며 같은 행의 실제 내용이 없으면 현재 값으로 대신하지 않는다.
#[test]
fn gerber_quote_requires_exact_lines()
{
    let raw = b"G01*\r\nG75*\r\n";
    let entry = |start| json!({"spans":[{"start":start, "lines":["G75*"]}]});
    assert_eq!(checked_gerber(&entry(2), raw.to_vec()).unwrap().as_bytes(), raw);
    for start in [0, 1, 3]
    {
        assert!(matches!(checked_gerber(&entry(start), raw.to_vec()), Err(Error::Integrity(_))));
    }
}

/// @brief 저장된 G031의 급전선은 최초 도체 일부를 편집한 이후에도 원래 채택 기록을 사용한다.
#[test]
#[ignore = "TRACEWAVE_G031_PROJECT의 Rust 사본과 TRACEWAVE_G031_ARCHIVE의 원본 이중 ZIP이 필요합니다."]
fn recorded_archive_review_and_recovery()
{
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let project = open_copy("TRACEWAVE_G031_PROJECT", root, "Rust",
        "67f266549f40750902162c8e5c1458a1fd517998c05a7c481487b68c2780a456");
    let path = PathBuf::from(std::env::var_os("TRACEWAVE_G031_ARCHIVE").unwrap());
    let revision = project.head();
    let geometry = Uuid::parse_str("e9cc1f48-877e-5115-af36-034432dbbb59").unwrap();
    let before = fs::read(project.root.join("state.json")).unwrap();
    let source = project.desktop_geometry_source(revision, geometry).unwrap();
    assert_eq!(source["adoption"]["record_hash"], "441190801e4c281d5cbe521f73681687be15a9b823fcb7dc9139bf6498d22396");
    for (role, size) in [("top_copper", 24_281), ("outline_reference", 5_592), ("schematic_layout", 1_369_035)]
    {
        let reviewed = project.review_desktop_geometry_source(revision, geometry, &path, role).unwrap();
        assert_eq!(reviewed["bytes"], size);
        let destination = root.join(reviewed["file_name"].as_str().unwrap());
        let save = |target: &Path| project.save_desktop_geometry_member(revision, geometry, &path, role, target);
        assert!(save(&root.join("잘못된 확장자.txt")).is_err());
        assert!(save(&project.root.join(destination.file_name().unwrap())).is_err());
        save(&destination).unwrap();
        assert!(save(&destination).is_err());
        assert_eq!(reviewed["sha256"], sha256(&fs::read(&destination).unwrap()));
        if role == "schematic_layout"
        {
            project.verify_desktop_geometry_member_pdf(revision, geometry, &destination).unwrap();
            fs::write(&destination, b"%PDF-1.4\n%%EOF\n").unwrap();
            assert!(project.verify_desktop_geometry_member_pdf(revision, geometry, &destination).is_err());
        }
        else
        {
            assert_eq!(fs::read_to_string(&destination).unwrap(), reviewed["gerber"].as_str().unwrap());
        }
    }
    let mut damaged = fs::read(&path).unwrap();
    damaged[0] ^= 1;
    let wrong = root.join("손상.zip");
    fs::write(&wrong, damaged).unwrap();
    assert!(matches!(project.review_desktop_geometry_source(revision, geometry, &wrong, "top_copper"), Err(Error::Integrity(_))));
    assert!(matches!(project.review_desktop_geometry_source(Uuid::nil(), geometry, &path, "top_copper"), Err(Error::Conflict(_))));
    assert_eq!(project.desktop_geometry_source(revision, geometry).unwrap(), source);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}
