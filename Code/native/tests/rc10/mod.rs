//! @brief 공개 RC10이 생성한 비교 입력은 읽기 전용으로 두고 Rust 사본에만 산출물을 배치한다.

use super::{Digest, Error, MoveRequest, Path, Project, Sha256, Value, canonical_bytes, canonical_hash,
    coordinates, fs, read_json};
use std::path::{Component, PathBuf};

mod cad;
mod conductor;

/// @brief 상대 경로, 파일 크기와 해시를 대조한 뒤 프로젝트에 독립 사본을 쓴다.
fn stage_artifact(source: &Path, project: &Path, record: &Value) -> PathBuf
{
    let relative = Path::new(record["uri"].as_str().unwrap());
    assert!(relative.components().all(|part| matches!(part, Component::Normal(_))));
    let bytes = fs::read(source.join(relative)).unwrap();
    assert_eq!(record["bytes"], bytes.len());
    assert_eq!(record["sha256"], format!("{:x}", Sha256::digest(&bytes)));
    let destination = project.join(relative);
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    assert!(!destination.exists());
    fs::write(&destination, bytes).unwrap();
    destination
}
