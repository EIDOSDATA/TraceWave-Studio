//! @brief 두 공개 연결의 RF 검증 시험이 공유하는 저장 사본과 실행기 식별 자료다.

use super::{Project, Session, Transport, Uuid, VERSION, Value, canonical_bytes, canonical_hash, json};
use std::path::{Path, PathBuf};

mod blocked;
mod handoff;
mod receipts;

/// @brief 각 시험에 독립 개정과 항등 좌표계를 부여한다.
fn campaign_project(path: &Path) -> Project
{
    let document = json!({
        "schema_version": "rfad.project/0.6", "project_id": Uuid::new_v4(), "revision_id": Uuid::new_v4(),
        "parent_revision_ids": [], "metadata": {"name": "독립 검증 프로젝트"},
        "frames": {"world": {"handedness": "right", "translation_si": [0.0, 0.0, 0.0],
            "rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]}}
    });
    Project::create(path, &document).unwrap()
}

/// @brief 해시와 변경 감지만 시험한다. 두 파일은 실행 가능한 해석기가 아니다.
fn engine_identity(root: &Path) -> (PathBuf, PathBuf)
{
    let engine = root.join(format!("openEMS{}", std::env::consts::EXE_SUFFIX));
    let transform = root.join(format!("nf2ff{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&engine, b"openEMS fixture identity").unwrap();
    std::fs::write(&transform, b"nf2ff fixture identity").unwrap();
    (engine, transform)
}
