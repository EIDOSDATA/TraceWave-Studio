//! @brief 조회한 요청과 현재·저장 개정의 관계를 읽기 전용 표로 보여 준다.

use super::*;
use crate::workspace::job_state_label;
use gpui::px;

mod cancellation;
mod measurement;
mod pcb;
mod rf;
mod selection;
mod study;
mod target;

/// @brief 영수증을 찾지 못했다는 사실을 미접수 또는 재시도 허가로 바꾸지 않는다.
pub(super) fn summary(data: &Value) -> &'static str
{
    let receipt = &data["receipt"];
    match receipt["kind"].as_str()
    {
        Some("edit") if receipt["revision"] == data["saved"] => "편집 영수증 확인 · 저장한 개정입니다.",
        Some("edit") if receipt["revision"] == data["head"] => "편집 영수증 확인 · 현재 개정에 반영됐습니다. 저장본과 다릅니다.",
        Some("edit") => "편집 영수증 확인 · 이후 개정이 있습니다.",
        Some("selection") => selection::summary(data),
        Some("study") => study::summary(receipt),
        Some("pcb") => pcb::summary(receipt),
        Some("rf") => rf::summary(receipt),
        Some("attachment") => "측정 첨부 등록 확인 · 원문 크기와 SHA-256이 일치합니다. 측정 기록 적용은 편집 명령 ID로 확인하세요.",
        Some("cancellation") => cancellation::summary(receipt),
        Some("job") if receipt["active"] == true => "작업 접수 확인 · 종료가 기록되지 않았습니다. 다시 실행하지 마세요.",
        Some("job") => "작업 접수 확인 · 마지막 종료 기록을 표시합니다.",
        Some("publication") => "발행 확인 · 등록된 ZIP의 바이트 수와 SHA-256이 일치합니다.",
        _ => "기록에서 해당 요청의 영수증을 찾을 수 없습니다. 미접수로 단정할 수 없습니다.",
    }
}

/// @brief 기존 UIA 행을 유지하며 두 열의 항목과 값에 접근성 이름을 제공한다.
pub(super) fn rows(data: &Value, scroll: &gpui::ScrollHandle) -> gpui::Stateful<Div>
{
    let item = &data["receipt"];
    let kind = item["kind"].as_str();
    let identity = match kind
    {
        Some("job" | "cancellation") => "작업 ID",
        Some("publication") => "발행 ID",
        Some("attachment") => "첨부 ID",
        Some("study") => "연구 ID",
        Some("pcb") => "PCB 전송 ID",
        Some("rf") => "RF 캠페인 ID",
        Some("selection") => "채택 명령 ID",
        Some("edit") => "명령 ID",
        _ => "조회 ID",
    };
    let mut rows = Vec::new();
    if kind == Some("study")
    {
        rows.extend(study::overview(item));
    }
    if kind == Some("pcb")
    {
        rows.extend(pcb::overview(item));
    }
    if kind == Some("rf")
    {
        rows.extend(rf::overview(item));
    }
    if let Some(id) = data["identity"].as_str()
    {
        rows.push(("edit-authority-identity", identity, id.to_owned()));
    }
    if kind == Some("attachment")
    {
        rows.extend(measurement::attachment(item));
    }
    if kind == Some("edit") && item["target"].is_object()
    {
        rows.extend(target::rows(&item["target"]));
    }
    if kind == Some("edit") && item["measurement"].is_object()
    {
        rows.extend(measurement::applied(&item["measurement"]));
    }
    if kind == Some("selection")
    {
        rows.push(("edit-authority-candidate", "채택 대상", selection::candidate(item)));
        rows.push(("edit-authority-values", "채택 당시 변경", selection::values(item)));
    }
    rows.extend([
        ("edit-authority-project", "프로젝트 ID", text(&data["project"])),
        ("edit-authority-saved", "저장 개정", text(&data["saved"])),
        ("edit-authority-head", "현재 등록 개정", text(&data["head"])),
    ]);
    if kind == Some("study")
    {
        rows.push(("edit-authority-input", "연구 기준 개정", text(&item["input"])));
    }
    else if kind == Some("pcb")
    {
        rows.extend(pcb::evidence(item));
    }
    else if kind == Some("rf")
    {
        rows.extend(rf::criteria(item));
    }
    else if kind.is_some() && kind != Some("attachment")
    {
        rows.push(("edit-authority-input", "입력 개정", text(&item["input"])));
    }
    match kind
    {
        Some("study") => rows.extend(study::evidence(item)),
        Some("selection") =>
        {
            rows.push(("edit-authority-applied", "사본 채택 개정", text(&item["revision"])));
            rows.push(("edit-authority-source-project", "원본 프로젝트 ID", text(&item["source_project"])));
            rows.push(("edit-authority-source-revision", "연구 기준 개정", text(&item["source_revision"])));
            rows.push(("edit-authority-study", "연구 ID", text(&item["study"])));
            rows.push(("edit-authority-sha", "채택 개정 정규 SHA-256", text(&item["canonical"])));
            rows.push(("edit-authority-record-hash", "채택 출처 SHA-256", text(&item["record_hash"])));
        }
        Some("edit") =>
        {
            rows.push(("edit-authority-applied", "접수 개정", text(&item["revision"])));
            rows.push(("edit-authority-objects", "변경 객체", format!("{}개", item["changes"])));
            if let Some(id) = item["instance"].as_str()
            {
                rows.push(("edit-authority-template", "템플릿 인스턴스", id.to_owned()));
            }
            rows.push(("edit-authority-sha", "접수 개정 정규 SHA-256", text(&item["canonical"])));
            rows.push(("edit-authority-file-sha", "접수 개정 파일 SHA-256", text(&item["sha256"])));
        }
        Some("job" | "cancellation") =>
        {
            rows.push(("edit-authority-job-title", "작업 종류", text(&item["title"])));
            if kind == Some("cancellation")
            {
                rows.push(("edit-authority-cancel-state", "취소 응답 당시", job_state_label(item["cancel_state"].as_str()).to_owned()));
                rows.push(("edit-authority-cancel-cursor", "응답 당시 이벤트", format!("{}번", item["cancel_cursor"])));
            }
            rows.push(("edit-authority-job-state", "마지막 기록", job_state_label(item["state"].as_str()).to_owned()));
            rows.push(("edit-authority-job-run", "실행 ID", text(&item["run"])));
            rows.push(("edit-authority-job-time", "접수 시각", text(&item["accepted"])));
            rows.push(("edit-authority-job-events", "작업 이벤트", format!("{}건", item["events"])));
            if let Some(pid) = item["pid"].as_u64()
            {
                rows.push(("edit-authority-job-pid", "기록된 작업자", format!("PID {pid}")));
            }
        }
        Some("publication") =>
        {
            let profile = match item["profile"].as_str()
            {
                Some("rfad.project-handoff/0.1") => "프로젝트 인계 · 버전 0.1".to_owned(),
                Some("rfad.project-archive/0.1") => "프로젝트 보관 · 버전 0.1".to_owned(),
                _ => text(&item["profile"]),
            };
            rows.push(("edit-authority-publication-profile", "묶음 형식", profile));
            if let Some(id) = item["snapshot"].as_str()
            {
                rows.push(("edit-authority-publication-snapshot", "스냅샷 ID", id.to_owned()));
            }
            rows.push(("edit-authority-publication-count", "같은 발행의 영수증", format!("{}건", item["receipts"])));
            rows.push(("edit-authority-publication-review", "검토 해시", text(&item["review"])));
            rows.push(("edit-authority-publication-bytes", "보존 ZIP", format!("{}바이트", item["bytes"])));
            rows.push(("edit-authority-publication-sha", "보존 ZIP SHA-256", text(&item["sha256"])));
        }
        _ => {}
    }
    let mut fields = rows.into_iter().map(|(id, title, value)|
    {
        (gpui::SharedString::from(id), gpui::SharedString::from(title), value)
    }).collect::<Vec<_>>();
    if kind == Some("pcb")
    {
        fields.extend(pcb::files(item));
    }
    if kind == Some("rf")
    {
        fields.extend(rf::history(item));
    }
    div().id("edit-authority-rows").accessibility_id("edit-authority-rows")
        .role(Role::Table).aria_label("요청과 프로젝트 기록").aria_column_count(2).aria_row_count(fields.len() + 1)
        .min_h_0().flex().flex_col().overflow_y_scroll().track_scroll(scroll)
        .child(row(0, "edit-authority-columns".into(), "항목".into(), "확인한 값".to_owned()))
        .children(fields.into_iter().enumerate().map(|(index, (id, title, value))| row(index + 1, id, title, value)))
}

/// @brief 저장되지 않은 개정은 값 없음과 구별한다.
fn text(value: &Value) -> String
{
    value.as_str().unwrap_or("미기록").to_owned()
}

/// @brief 행과 두 셀에서 같은 값이 읽히며 긴 해시도 원래 문자열을 유지한다.
fn row(index: usize, id: gpui::SharedString, title: gpui::SharedString, value: String) -> gpui::Stateful<Div>
{
    let role = if index == 0 { Role::ColumnHeader } else { Role::Cell };
    let name = format!("{title} {value}");
    div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(index)
        .aria_label(name.clone()).aria_value(name)
        .flex().flex_none().gap_2().p_2().border_b_1().border_color(rgb(0xd5deea))
        .when(index == 0, |item| item.bg(rgb(0xedf2f8)))
        .child(div().id(format!("{id}-field")).role(role).aria_column_index(0)
            .aria_label(title.clone()).w(px(185.)).child(title))
        .child(div().id(format!("{id}-value")).role(role).aria_column_index(1)
            .aria_label(value.clone()).flex_1().min_w_0().child(value))
}
