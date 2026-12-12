//! @brief 검증 기록 439의 BRL-CAD 7.46.0 표준 출력과 진단을 실행별 원문 해시로 구분한다.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::Path;

/// @brief 줄바꿈과 인코딩을 변환하기 전의 원본 바이트 SHA-256이다.
const HASHES: [(&str, &str); 20] = [
    ("mixed-tracewave.strict.stdout.log", "1a0623c51cfcc04ffbcfe027288c9c366df632911a79003d5fd678d2743a7391"),
    ("mixed-tracewave.strict.stderr.log", "354e723cffdd67c86b1065f9c25165acef222a0695d60afbca09037d2a25bc95"),
    ("mixed-tracewave.safe.stdout.log", "99aa502246f5a252465162e1907006ba262f027b7c7a01cbf418fd4e74e6ee7e"),
    ("mixed-tracewave.safe.stderr.log", "d4063fb75521a6d0bafcc8744978420bf92198428d7f47e3be9e8fbc185a13f9"),
    ("mixed-source.strict.stdout.log", "be62a5e9a8bc8c8e42838ccbdc65a216aef7e925297453c44333d3e568b99063"),
    ("mixed-source.strict.stderr.log", "f5a1bb9fe5eb5a98850df06e5d942f902794837058c6badedb4c225a51f7e14c"),
    ("mixed-source.safe.stdout.log", "3565fb38421258d69ddf3f9d528ba6168713e7a79958f2756c3a0c459c3fd6f6"),
    ("mixed-source.safe.stderr.log", "5cc54a20e59f12ccfaec956ecf1030ea7c756a63d63b0d8f1a6194afe8059624"),
    ("mixed-export.strict.stdout.log", "af9eb35f50ee7ecd071093a9a1f565229e9d0c6d0d944cf0c13908616479800d"),
    ("mixed-export.strict.stderr.log", "890063fa56985b830812317364a94314fb23f23e2cf9962de516a028fdd7cdab"),
    ("mixed-export.safe.stdout.log", "e52ffb36745a6e32866ecbd1587902fd828d348bab4f95120a6091d600103d8f"),
    ("mixed-export.safe.stderr.log", "7272b54eb34e271fd8a3477e55e3ee4d5682ec5e8d12227b2d739cda345c3218"),
    ("korean-source.strict.stdout.log", "af3bb6753225b8b51b0c8fa9ddc4673aaa4ab6c14dd122f12584ff9e0a0a6d34"),
    ("korean-source.strict.stderr.log", "ac35689f07745cd450c5edd9f22a425e30fbd008f2d920a9b6945e760bad1acb"),
    ("korean-source.safe.stdout.log", "25ee41a48f614fda8e42600416b31f1f566b4529a05c29fa2c352b9054539330"),
    ("korean-source.safe.stderr.log", "3c986c052ef5b769357397c9eb2ed83b0fec2be45e8cf898020266839dba5c2e"),
    ("korean-tracewave.strict.stdout.log", "f7ddc3fe4b2bb153ca660ad576cdd36429cdd68c1fc059eb37ea51e4d176ec11"),
    ("korean-tracewave.strict.stderr.log", "cd1f7c294a08616a3915670dd43bc3d5a68a4ba96d5d008bdc369637a3e9a422"),
    ("korean-tracewave.safe.stdout.log", "a8df722d7278fa32946e3e2621013450bdfcf2673ba5b956fdcb6ac9d1f14c3e"),
    ("korean-tracewave.safe.stderr.log", "d953dfad9c3a4699851b8ee177049df8a1a784aecaf3b58b0a4d9aaaa25ba32f"),
];

/// @brief 파일 누락, 잘못된 인코딩과 다른 실행의 바이트를 구분해 거절한다.
pub(super) fn checked(path: &Path, digest: &str) -> Result<String>
{
    let bytes = fs::read(path)?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "기록이 UTF-8이 아닙니다."))?;
    if text.is_empty() || text.starts_with('\u{feff}') || text.contains('\0')
    {
        return Err(Error::new(ErrorKind::InvalidData, "원문이 비었거나 기록의 인코딩이 다릅니다."));
    }
    if actual != digest
    {
        return Err(Error::new(ErrorKind::InvalidData, "보존한 실행의 SHA-256이 다릅니다."));
    }
    Ok(text)
}

/// @brief 파일 이름으로 해당 실행과 출력 종류의 해시를 고정한다.
pub(super) fn read(folder: &Path, name: &str, stream: &str) -> String
{
    let file = format!("{name}.{stream}.log");
    let (_, digest) = HASHES.iter().find(|(candidate, _)| *candidate == file.as_str()).unwrap();
    checked(&folder.join(&file), digest).unwrap_or_else(|error| panic!("{file} 검증 실패 {error}"))
}
