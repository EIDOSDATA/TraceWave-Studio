//! @brief 원문 바이트를 대조한 첨부 등록과 개정에 기록된 측정 적용을 구분한다.

use super::{Value, text};
use crate::core_display::attachment::{media_label, role_label};

type Row = (&'static str, &'static str, String);

/// @brief 첨부 등록에는 입력 개정과 적용 개정이 없다.
pub(super) fn attachment(item: &Value) -> [Row; 6]
{
    [
        ("edit-authority-attachment-name", "파일 이름", text(&item["name"])),
        ("edit-authority-attachment-role", "첨부 용도", role_label(item["role"].as_str().unwrap_or_default()).to_owned()),
        ("edit-authority-attachment-type", "파일 형식", media_label(&text(&item["media_type"]))),
        ("edit-authority-attachment-bytes", "원문 크기", format!("{}바이트", item["bytes"])),
        ("edit-authority-attachment-sha", "원문 SHA-256", text(&item["sha256"])),
        ("edit-authority-attachment-count", "같은 첨부의 영수증", format!("{}건", item["receipts"])),
    ]
}

/// @brief 접수 개정에 새로 등록된 기록을 표시한다. 파일이나 실측 정확도를 다시 검증했다는 뜻은 아니다.
pub(super) fn applied(record: &Value) -> [Row; 3]
{
    let kind = match record["operation"].as_str()
    {
        Some("record") => "측정 기록 적용",
        Some("import_record") => "가져온 측정 기록 적용",
        Some("align") => "측정 정렬 적용",
        Some("compare_record") => "측정 비교 적용",
        _ => "측정 자료 적용",
    };
    [
        ("edit-authority-measurement-kind", "적용 종류", kind.to_owned()),
        ("edit-authority-measurement-id", "측정 기록 ID", text(&record["id"])),
        ("edit-authority-measurement-sha", "기록에 등록된 SHA-256", text(&record["sha256"])),
    ]
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 등록한 원문의 검사 결과와 측정 개정의 색인 정보에 서로 다른 이름을 쓴다.
    #[test]
    fn registration_and_application_use_distinct_proofs()
    {
        let receipt = json!({
            "kind":"attachment", "name":"교정 자료.csv", "role":"calibration",
            "media_type":"text/csv", "bytes":98, "sha256":"a".repeat(64), "receipts":2,
        });
        let rows = attachment(&receipt);
        assert_eq!(rows[0].2, "교정 자료.csv");
        assert_eq!(rows[3].2, "98바이트");
        assert_eq!(rows[5].2, "2건");
        assert!(super::super::summary(&json!({"receipt":receipt})).contains("편집 명령 ID"));
        for (operation, label) in [
            ("record", "측정 기록 적용"), ("import_record", "가져온 측정 기록 적용"),
            ("align", "측정 정렬 적용"), ("compare_record", "측정 비교 적용"),
        ]
        {
            let edit = applied(&json!({"operation":operation, "id":"기록", "sha256":"b".repeat(64)}));
            assert_eq!(edit[0].2, label);
            assert_eq!(edit[2].2, "b".repeat(64));
            assert!(rows.iter().all(|row| edit.iter().all(|other| other.0 != row.0)));
        }
    }
}
