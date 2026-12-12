//! @brief 명시한 포트 순서와 원문 열 쌍으로 선택한 채널만 검토한다.

use super::*;
use crate::SelectedCsvColumns;
use std::fs;
use std::path::Path;

mod csv;
mod recorded;
mod touchstone;

/// @brief 승인 자료 없이 검토할 초기 프로젝트를 준비한다.
fn project(base: &Path) -> Project
{
    let document = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    Project::create(&base.join("열과 포트"), &document).unwrap()
}

/// @brief 선택 시점의 파일명과 원문을 그대로 확보한다.
fn selected(base: &Path, name: &str, text: &str) -> SelectedNetworkFile
{
    let path = base.join(name);
    fs::write(&path, text).unwrap();
    SelectedNetworkFile::open(path).unwrap()
}

/// @brief 대응이 거절되면 적용 해시와 대체 표시값을 생성하지 않는다.
fn rejected(review: &SelectedNetworkReview, code: &str)
{
    let preview = review.preview();
    assert_eq!(preview["can_apply"], false, "{preview}");
    assert_eq!(preview["issues"][0]["code"], code);
    assert!(preview["review_hash"].is_null());
    assert!(review.interpretation().is_null());
    assert!(matches!(review.page([0, 0], 0, 1), Err(Error::Conflict(_))));
}
