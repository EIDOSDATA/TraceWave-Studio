//! @brief 파일별 과거 응답과 현재 전송량, 읽기 작업과 설계 개정이 섞이지 않는지 검증한다.

use super::*;
use serde_json::json;

/// @brief 첫 파일을 전부 받은 뒤 두 번째 파일을 받는 동안에는 전체 완료로 표시하지 않는다.
#[test]
fn file_completion_does_not_finish_the_transfer()
{
    let item = json!({
        "action":"chunk", "state":"uploading", "format":"kicad_pcb",
        "response":{"path":"첫 번째.kicad_pcb", "received":19, "complete":true},
        "bytes":76, "received":22, "complete":false, "receipts":3, "chunks":2,
        "files":[
            {"path":"첫 번째.kicad_pcb", "bytes":19, "received":19, "complete":true, "chunks":1, "sha256":"a".repeat(64)},
            {"path":"두 번째.bin", "bytes":57, "received":3, "complete":false, "chunks":1, "sha256":"b".repeat(64)},
        ],
    });
    let rows = overview(&item);
    assert_eq!(rows[0].2, "KiCad 보드 · 파일 2개");
    assert_eq!(rows[2].2, "첫 번째.kicad_pcb · 누적 19바이트 · 파일 수신 완료");
    assert_eq!(rows[3].2, "전송 중");
    assert_eq!(rows[4].2, "76바이트 중 22바이트");
    assert_eq!(rows[5].2, "미접수");
    assert_eq!(rows[6].2, "미적용");
    let detail = files(&item);
    assert_eq!(detail.len(), 6);
    assert!(detail[2].1.contains("대조"));
    assert!(detail[5].1.contains("선언"));
    assert_eq!(detail[5].2, "b".repeat(64));
    assert_eq!(evidence(&item).len(), 1);
}

/// @brief 같은 전송을 다시 조회해도 첫 조각의 응답을 현재 누계로 바꾸지 않는다.
#[test]
fn early_response_survives_parse_and_application()
{
    let mut item = json!({
        "action":"chunk", "state":"uploading", "format":"kicad_mod", "complete":true,
        "response":{"path":"급전.kicad_mod", "received":3, "complete":false},
        "bytes":15, "received":15, "receipts":3, "chunks":2,
    });
    let initial = overview(&item);
    assert!(initial[2].2.contains("누적 3바이트 · 파일 수신 중"));
    assert_eq!(initial[3].2, "전송 완료");
    assert!(summary(&item).contains("아직 접수되지"));
    item["state"] = json!("abandoned");
    assert!(summary(&item).contains("폐기"));
    assert_eq!(overview(&item)[3].2, "전송 폐기");
    item["state"] = json!("sealed");
    item["parse_job_id"] = json!("분석");
    item["parse_state"] = json!("completed");
    item["input"] = json!("이전 개정");
    assert_eq!(overview(&item)[5].2, "완료");
    assert_eq!(overview(&item)[6].2, "미적용");
    assert_eq!(evidence(&item).len(), 3);
    item["applied_revision"] = json!("반영 개정");
    assert_eq!(overview(&item)[2], initial[2]);
    assert_eq!(evidence(&item)[2].2, "반영 개정");
    assert!(summary(&item).contains("적용 당시"));
}

/// @brief 직접 선택한 제조 문서는 공개 전송의 접수로 표시하지 않는다.
#[test]
fn desktop_sealing_has_no_transfer_request()
{
    let item = json!({"action":"desktop", "state":"sealed", "format":"ipc2581_revc", "receipts":0, "chunks":0});
    assert_eq!(overview(&item)[1].2, "직접 가져오기");
    assert!(overview(&item)[2].2.contains("전송 요청 없음"));
    assert_eq!(evidence(&item)[0].2, "0건 · 조각 0개");
    assert_eq!(format_label("vendor_ti_cc25xx_dipole"), "TI CC25xx 접힌 다이폴 · 2.4 GHz");
}
