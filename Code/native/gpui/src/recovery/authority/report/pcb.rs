//! @brief PCB 원문 전송의 응답, 현재 수신량과 별도의 분석·설계 적용 기록을 비교한다.

use super::{Value, job_state_label, text};
use crate::core_display::pcb::format_label;
use gpui::SharedString;

type Row = (&'static str, &'static str, String);

#[cfg(test)]
mod tests;

/// @brief 파일 수신과 설계 적용을 구분하고 폐기된 전송을 다시 보내도록 유도하지 않는다.
pub(super) fn summary(item: &Value) -> &'static str
{
    match item["state"].as_str()
    {
        Some("abandoned") => "PCB 전송 폐기 확인 · 폐기 전에 받은 원문은 보존되어 있습니다.",
        Some("sealed") if item["applied_revision"].is_string() =>
        {
            "PCB 적용 기록 확인 · 적용 당시 개정과 현재 저장 개정을 대조하세요."
        }
        Some("sealed") => "PCB 원문 봉인 확인 · 분석 작업과 설계 적용은 별도로 진행됩니다.",
        Some("uploading") if item["complete"] == true =>
        {
            "PCB 파일 수신 완료 · 원문을 대조했습니다. 분석 작업은 아직 접수되지 않았습니다."
        }
        _ => "PCB 전송 중 · 받은 조각만 대조했습니다. 전체 파일의 해시는 선언한 값입니다.",
    }
}

/// @brief 전송 키에 대응하는 당시 응답만 읽는다. 조각의 접수량은 해당 파일의 누계다.
fn response(item: &Value) -> (&'static str, String)
{
    let reply = &item["response"];
    match item["action"].as_str()
    {
        Some("begin") => ("전송 시작", format!("전송 시작 · 조각당 최대 {}바이트", reply["chunk_bytes"])),
        Some("chunk") =>
        {
            let state = if reply["complete"] == true { "파일 수신 완료" } else { "파일 수신 중" };
            ("조각 접수", format!("{} · 누적 {}바이트 · {state}", text(&reply["path"]), reply["received"]))
        }
        Some("abandon") => ("전송 폐기", "전송 폐기 · 받은 원문 보존".to_owned()),
        Some("desktop") => ("직접 가져오기", "파일을 직접 봉인 · 전송 요청 없음".to_owned()),
        _ => ("미기록", "미기록".to_owned()),
    }
}

/// @brief 총량과 누계에 단위를 각각 붙인다.
fn progress(value: &Value) -> String
{
    format!("{}바이트 중 {}바이트", value["bytes"], value["received"])
}

/// @brief 원문 접수량과 분석 및 적용 여부를 표의 첫 화면에 둔다.
pub(super) fn overview(item: &Value) -> [Row; 7]
{
    let (action, reply) = response(item);
    let state = match item["state"].as_str()
    {
        Some("abandoned") => "전송 폐기",
        Some("sealed") => "원문 봉인",
        Some("uploading") if item["complete"] == true => "전송 완료",
        Some("uploading") => "전송 중",
        _ => "미기록",
    };
    let applied = if item["applied_revision"].is_string() { "적용 기록 있음" } else { "미적용" };
    let parse = item["parse_state"].as_str().map_or("미접수", |state| job_state_label(Some(state)));
    let format = format_label(item["format"].as_str().unwrap_or_default());
    let count = item["files"].as_array().map_or(0, Vec::len);
    [
        ("edit-authority-pcb-format", "원문 형식", format!("{format} · 파일 {count}개")),
        ("edit-authority-pcb-action", "조회한 요청", action.to_owned()),
        ("edit-authority-pcb-response", "접수 당시 응답", reply),
        ("edit-authority-pcb-state", "마지막 전송 상태", state.to_owned()),
        ("edit-authority-pcb-progress", "전체 수신량", progress(item)),
        ("edit-authority-pcb-parse", "원문 분석 작업", parse.to_owned()),
        ("edit-authority-pcb-apply", "설계 반영", applied.to_owned()),
    ]
}

/// @brief 원문 분석 작업과 적용 개정은 실제 기록이 있을 때만 제공한다.
pub(super) fn evidence(item: &Value) -> Vec<Row>
{
    let mut rows = Vec::new();
    if let Some(job) = item["parse_job_id"].as_str()
    {
        rows.push(("edit-authority-pcb-job", "분석 작업 ID", job.to_owned()));
        rows.push(("edit-authority-input", "분석 입력 개정", text(&item["input"])));
    }
    if let Some(revision) = item["applied_revision"].as_str()
    {
        rows.push(("edit-authority-applied", "적용 당시 개정", revision.to_owned()));
    }
    rows.push(("edit-authority-pcb-count", "전송 영수증", format!("{}건 · 조각 {}개", item["receipts"], item["chunks"])));
    rows
}

/// @brief 파일별 수신량과 선언·대조 해시를 서로 다른 접근성 행에 표시한다.
pub(super) fn files(item: &Value) -> Vec<(SharedString, SharedString, String)>
{
    let mut rows = Vec::new();
    for (index, file) in item["files"].as_array().into_iter().flatten().enumerate()
    {
        let proof = if file["complete"] == true { "대조 SHA-256" } else { "선언 SHA-256" };
        for (field, title, value) in [
            ("name", "이름", text(&file["path"])),
            ("bytes", "수신량", format!("{} · 조각 {}개", progress(file), file["chunks"])),
            ("sha", proof, text(&file["sha256"])),
        ]
        {
            let id = format!("edit-authority-pcb-{field}-{index}");
            rows.push((id.into(), format!("파일 {} · {title}", index + 1).into(), value));
        }
    }
    rows
}
