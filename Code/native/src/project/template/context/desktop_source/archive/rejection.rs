//! @brief ZIP 지정 경로·종류·크기와 내용의 불일치를 디스크에 풀지 않고 거부한다.

use super::*;
use serde_json::json;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

/// @brief 경로 검사용 최소 구조이며 실제 원문 대조에는 사용하지 않는다.
fn example() -> Vec<u8>
{
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for name in ["a.GTL", "b.GTL"]
    {
        writer.start_file(name, SimpleFileOptions::default()).unwrap();
        writer.write_all(b"record").unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// @brief 상위 경로, 역슬래시, 드라이브, Windows 장치 및 다른 대소문자의 별칭을 허용하지 않는다.
#[test]
fn strict_member_path_and_hash()
{
    let raw = example();
    let expected = json!(sha256(b"record"));
    assert_eq!(read_member(&raw, &json!("a.GTL"), &expected).unwrap(), b"record");
    for name in ["../a.GTL", "x/../a.GTL", "C:/a.GTL", "x\\a.GTL", "A.GTL", "aux.GTL", "a.GTL:other"]
    {
        assert!(read_member(&raw, &json!(name), &expected).is_err());
    }
    assert!(read_member(&raw, &json!("a.GTL"), &json!(sha256(b"other"))).is_err());
    assert!(read_member(&raw[..raw.len() - 1], &json!("a.GTL"), &expected).is_err());
}

/// @brief ZIP 리더가 중복된 이름을 합쳐도 원래 항목 수가 다르면 실패해야 한다.
#[test]
fn rejects_merged_file_names()
{
    let mut raw = example();
    for offset in 0..=raw.len() - 5
    {
        if &raw[offset..offset + 5] == b"b.GTL"
        {
            raw[offset] = b'a';
        }
    }
    assert!(read_member(&raw, &json!("a.GTL"), &json!(sha256(b"record"))).is_err());
}
