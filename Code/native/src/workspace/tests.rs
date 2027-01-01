//! @brief 새 프로젝트의 하위 폴더 이름 검사와 첫 개정 저장의 일치 여부를 확인한다.

use super::{Error, LengthDisplayUnit, Project};
use std::fs;

/// @brief 표시 이름과 별도로 공백을 포함한 한글 폴더와 255자까지의 단일 이름을 허용한다.
#[test]
fn desktop_folder_accepts_a_single_component_up_to_255_characters()
{
    let longest = "가".repeat(255);
    for folder in ["안테나 설계 01", "기판  A.2", "COM10", longest.as_str()]
    {
        Project::validate_desktop_folder_name(folder).unwrap();
    }
}

/// @brief 미리보기에서 거절한 폴더는 실제 저장에서도 같은 오류로 거절하고 임시 파일을 남기지 않는다.
#[test]
fn desktop_folder_rejections_match_creation_and_leave_no_files()
{
    let root = tempfile::tempdir().unwrap();
    let too_long = "가".repeat(256);
    for folder in [
        "", ".", "..", "상위/하위", "상위\\하위", "이름.", "이름 ", " ", "NUL", "con.txt", "COM1", "Lpt².dat",
        "가:나", "가<나", "가>나", "가\"나", "가|나", "가?나", "가*나", "가\t나", "가\0나", too_long.as_str(),
    ]
    {
        let preview = Project::validate_desktop_folder_name(folder);
        let saved = Project::create_desktop_blank(root.path(), folder, "설계", LengthDisplayUnit::Micrometer);
        assert!(matches!(preview, Err(Error::Schema("새 프로젝트 폴더 이름을 확인하십시오."))), "{folder:?}");
        assert!(matches!(saved, Err(Error::Schema("새 프로젝트 폴더 이름을 확인하십시오."))), "{folder:?}");
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

/// @brief 폴더로 쓸 수 없는 256자 프로젝트 이름도 별도 폴더를 지정하면 원문과 표시 단위를 보존한다.
#[test]
fn separate_desktop_folder_preserves_256_character_title_and_unit()
{
    let root = tempfile::tempdir().unwrap();
    let name = "한".repeat(256);
    let unit = LengthDisplayUnit::Micrometer;
    let rejected = Project::create_desktop_blank(root.path(), &name, &name, unit);
    assert!(matches!(rejected, Err(Error::Schema("새 프로젝트 폴더 이름을 확인하십시오."))));
    let path = Project::create_desktop_blank(root.path(), "한글 설계", &name, unit).unwrap();
    let project = Project::open(&path).unwrap();
    assert_eq!(project.head(), project.saved_revision());
    assert_eq!(project.revision_ids().count(), 1);
    let document = project.read_revision(project.saved_revision()).unwrap();
    assert_eq!(document["metadata"]["name"].as_str(), Some(name.as_str()));
    assert!(LengthDisplayUnit::from_document(&document) == unit);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}
