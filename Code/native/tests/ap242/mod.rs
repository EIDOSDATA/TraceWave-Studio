//! @brief OCCT와 BRL-CAD를 거치지 않고 AP242 원문 다섯 건의 위상과 조립 기록을 검산한다.

mod assembly;
mod entities;
mod geometry;
mod rays;
mod receiver;
mod topology;

use sha2::{Digest, Sha256};
use std::path::PathBuf;

/// @brief 입력 이름, 보정 전 SHA-256, 닫힌 셸 수 및 원통면 수다.
const ORIGINALS: [(&str, &str, usize, usize); 5] = [
    ("mixed-tracewave", "09e9de7b0430900e09315713a5a2fbac954bfffcca6a244ebd71138047206005", 2, 0),
    ("mixed-source", "526733d37081ca9026f561e9c0a1b89b76cf77dcdda5a406e35e3f3803106d25", 2, 0),
    ("mixed-export", "fcc44f39b0317e6597ee3126718530bd4fee47fee4b79f97e9e74c7c7e89ea2a", 5, 4),
    ("korean-source", "230ffdb2a6c733e8d0dc845628ed1e5e70f6ca23b51797541514c9b7e4466b59", 1, 0),
    ("korean-tracewave", "e12148a733005f60e7e0344b5ad29b1d04a29aade549f3f9b2d94c9fcc1c9097", 4, 4),
];

/// @brief 원본을 바꾸지 않고 면의 방향, 모서리 공유, 단위, 배치와 부피를 대조한다.
#[test]
#[ignore = "TRACEWAVE_AP242_ORIGINALS에 검증 기록 439의 보정 전 파일 5개가 필요합니다."]
fn unmodified_ap242_shells_and_placements()
{
    let folder = PathBuf::from(std::env::var_os("TRACEWAVE_AP242_ORIGINALS").unwrap());
    let samples = rays::load(&folder);
    for (name, digest, shells, cylinders) in ORIGINALS
    {
        let path = folder.join(format!("{name}.step"));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), digest, "{name} 원본 불일치");
        let data = entities::parse(std::str::from_utf8(&bytes).unwrap());
        print!("{name} ");
        topology::verify(&data, shells, cylinders);
        assembly::verify(&data, name, &samples);
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
