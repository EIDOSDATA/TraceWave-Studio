//! @brief 보존 출력의 실제 등록 파일과 별도 검수 작업이 만든 보고서 한 건을 구분한다.

use super::*;
use table::Row;

/// @brief 전층 파일을 발행한 작업인지 원래 묶음의 검수 보고서만 생성한 작업인지 판별한다.
pub(super) fn scope(item: &Value) -> String
{
    let artifacts = rows(&item["result"]["artifacts"]);
    if item["state"] == "failed"
    {
        let code = item["error"]["code"].as_str().unwrap_or("오류 코드 미기록");
        return format!("{code} · 작업 실패 · 등록 파일 {}개 · 검수 통과 근거 없음",artifacts.len());
    }
    if item["state"] != "completed"
    {
        return "완료된 게시 또는 검수 기록이 없습니다.".to_owned();
    }
    let count = artifacts.len();
    match item["operation_method"].as_str()
    {
        Some("export.verify") if item["result"]["original_job_id"].is_string() =>
        {
            format!("별도 재검수 · 이 작업의 등록 파일 {count}개 · 원래 제조 묶음과 별도 보존")
        }
        Some("export.build") if item["result"]["status"] == "generated_unverified" =>
        {
            format!("원래 게시 · 등록 파일 {count}개 · 파일 생성 완료 · 제조 승인 미정")
        }
        _ => format!("등록 파일 {count}개 · 작업 범위 미확인"),
    }
}

/// @brief 실제 판독 보고서가 가리키는 파일만 형상 판독으로 표시한다.
pub(super) fn basis(item: &Value, artifact: &Value, path: &str) -> &'static str
{
    if !evidence::passed(item) || item["report"] != item["verification"]
    {
        return "확인 보류";
    }
    let reader = &item["report"]["reader"];
    match artifact["role"].as_str()
    {
        Some("fabrication_geometry") if rows(&reader["images"]).iter().any(|image| image["path"] == path) =>
        {
            "형상 판독"
        }
        Some("drill") if reader["holes"].is_u64() => "묶음 집계",
        Some("job") if reader["files"].is_u64() => "목록 판독",
        Some("source") => "원본 보존",
        Some("verification") => "형식 보고서",
        Some("manifest") => "파일 명세",
        _ => "확인 보류",
    }
}

/// @brief 해시 열에는 등록된 SHA-256 앞부분만 쓰고 전체 값은 개정과 해시에서 따로 표시한다.
fn artifact_row(item: &Value, artifact: &Value, index: usize) -> Row
{
    let path = artifact["uri"].as_str().and_then(|uri| uri.rsplit('/').next()).unwrap_or("경로 미기록");
    let role = cam_artifact_role(artifact);
    let size = artifact["bytes"].as_u64().map_or_else(|| "크기 미기록".to_owned(), |n| format!("{n} 바이트"));
    let digest = artifact["sha256"].as_str()
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map_or_else(|| "해시 미기록".to_owned(), |hash| format!("{}…",&hash[..10]));
    let read = basis(item, artifact, path);
    Row
    {
        id:format!("output-artifact-{index}"),
        description:format!("{path} · {role} · {size} · {read}"),
        cells:[path.to_owned(),role.to_owned(),format!("{size} · {digest}"),read.to_owned()],
    }
}

/// @brief 해시가 등록됐다는 사실과 사용자 컴퓨터의 실제 재검수·수신 결과를 구분한다.
pub(super) fn contents(item: &Value, details: bool) -> Div
{
    let files = rows(&item["result"]["artifacts"]);
    let mut area = div().w_full().min_w_0().flex().flex_col().gap_2()
        .child(label("pcb-job-record-scope",scope(item)).p_2().bg(rgb(0xf4f7fb)));
    if files.is_empty()
    {
        return area;
    }
    let entries = files.iter().enumerate().map(|(index,file)| artifact_row(item,file,index)).collect();
    area = area.child(table::render("pcb-job-record-files","이 작업에서 등록한 파일과 검수 근거",entries))
        .child(label("pcb-job-record-limits",
            "등록된 SHA-256 앞 10자입니다. 전체 값은 개정과 해시에서 확인하십시오. 형식 검수만으로 제조 적합성이나 수신 성공을 판정하지 않습니다.".to_owned()));
    if details
    {
        for (index, file) in files.iter().enumerate()
        {
            if let (Some(uri),Some(hash)) = (file["uri"].as_str(),file["sha256"].as_str())
            {
                let name = uri.rsplit('/').next().unwrap_or(uri);
                area = area.child(label(format!("output-artifact-sha-{index}"),format!("{name} SHA-256 {hash}")));
            }
        }
    }
    area
}
