//! @brief 해석 준비와 격자 연구 시험의 원본 개정 및 조건 ID를 한 곳에서 확인한다.

use crate::canonical::sha256;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

/// @brief 사용자 검수 폴더의 개정 문서만 읽고 잠금과 작업 이력은 임시 사본에 한정한다.
fn source(folder: &str, revision: &str, digest: &str) -> Value
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_S20_REVIEW").unwrap());
    let file = base.join(folder).join("revisions").join(revision).join("project.json");
    let bytes = fs::read(file).unwrap();
    assert_eq!(sha256(&bytes), digest);
    let document: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(document["revision_id"], revision);
    document
}

/// @brief 단일 급전 17점의 고정 개정과 조건 식별자를 함께 읽는다.
pub(super) fn single_port() -> (Value, Uuid)
{
    let document = source("단일 급전", "09a61a73-9027-4c25-afcf-7eff877b43f8",
        "85ca7403c038dda7d19a2d6f594efeab8e9094272799b76926312ebf36143385");
    let condition = Uuid::parse_str("473fac4b-7d14-4d80-ae94-c2411c45edb4").unwrap();
    (document, condition)
}

/// @brief 독립 손실 적분을 요청한 차단 사례의 원본과 조건을 함께 읽는다.
pub(super) fn unsupported_loss() -> (Value, Uuid)
{
    let document = source("기록 차단", "3fd6a8f3-28a7-43f3-b883-f36a3da961b8",
        "fd99e72cc6e07560526305d685e3ec2ae6a53cab205182991204ab26bd32dc32");
    let condition = Uuid::parse_str("480e85d3-a451-4660-aaca-91644555cb75").unwrap();
    (document, condition)
}
