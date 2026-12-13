//! @brief 로그 표시용 페이지와 원문의 실행·크기 참조를 확인한다.

use super::*;

/// @brief 여러 바이트의 한글을 가르지 않고 모든 페이지를 이어 원래 문자열을 얻는다.
#[test]
fn pages_preserve_multibyte_lines()
{
    let content = format!("{}\n겨울\n{}", "한".repeat(250), "글".repeat(1000));
    let pages = page_ranges(&content);
    assert_eq!(&content[pages[0].clone()], format!("{}\n겨울\n", "한".repeat(250)));
    assert!(pages.iter().all(|range| range.len() <= PAGE_BYTES));
    assert_eq!(pages.iter().map(|range| &content[range.clone()]).collect::<String>(), content);
    assert_eq!(page_ranges(""), vec![0..0]);
}

/// @brief 파일명과 길이가 같아도 다른 실행이나 다른 경로의 파일을 대신 표시하지 않는다.
#[test]
fn source_requires_run_path_and_original_byte_count()
{
    let mut reference = serde_json::json!({"uri":"projects/한글/runs/run/excitation-1/native.log",
        "bytes":1996, "sha256":"b".repeat(64)});
    let path = "excitation-1/native.log";
    assert!(matches_source(&reference, "run", path, 1996));
    assert!(!matches_source(&reference, "run", path, 1995));
    assert!(!matches_source(&reference, "other", path, 1996));
    assert!(!matches_source(&reference, "run", "excitation-1/nf2ff.log", 1996));
    reference["sha256"] = serde_json::json!("g".repeat(64));
    assert!(!matches_source(&reference, "run", path, 1996));
}
