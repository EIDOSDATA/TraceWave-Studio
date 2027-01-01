//! @brief 현재 검토와 보존 출력에서 사용한 개정, 생성자 및 실제 검수 범위를 구분한다.

use super::*;

mod active;
mod gerber;

/// @brief 발행 당시 결과와 저장된 검수 파일의 형식 판정이 일치해야 통과로 표시한다.
pub(super) fn passed(item: &Value) -> bool
{
    let report = &item["report"];
    let saved = &item["verification"];
    item["state"] == "completed" && item["profile"].is_string()
        && item["profile"] == report["profile"] && report["profile"] == saved["profile"]
        && report["status"] == "passed_profile" && saved["status"] == "passed_profile"
        && (item["profile"] != "rfad.exchange.cam/0.1" || report["reader"] == saved["reader"])
}

/// @brief 내부 파일 읽기 성공으로 외부 프로그램의 재열기나 실물 검증을 추론하지 않는다.
pub(super) fn verdict(item: &Value) -> (&'static str, &'static str)
{
    let report = &item["report"];
    let saved = &item["verification"];
    let readback = if passed(item)
    {
        "파일 독립 읽기 통과"
    }
    else if item.is_null()
    {
        "파일 독립 읽기 기록 미선택"
    }
    else if report["status"] == "failed" || saved["status"] == "failed"
    {
        "파일 독립 읽기 실패"
    }
    else
    {
        "파일 독립 읽기 통과 근거 미확립"
    };
    let recipient = if passed(item) && report["recipient_application_verified"] == true
        && saved["recipient_application_verified"] == true
    {
        "수신 프로그램 검수 완료"
    }
    else
    {
        "수신 프로그램 검수 미확립"
    };
    (readback, recipient)
}

/// @brief 오른쪽의 현재 선택과 별도로 보존된 게시 입력의 개정과 파일 출처를 표시한다.
fn record_evidence(item: &Value, selected: Option<&Value>) -> Div
{
    let snapshot = &item["snapshot"];
    let result = &item["result"];
    let report = &item["report"];
    let producer = rows(&result["artifacts"]).iter().find_map(|file| file["producer"].as_str());
    let relation = match selected
    {
        Some(current) if same_snapshot(current, snapshot) => "선택한 봉인 원본과 일치",
        Some(_) => "현재 선택과 다른 원본",
        None => "작업대 원본 미선택",
    };
    let mut evidence = div().min_w_0().flex().flex_col().gap_1()
        .child(section_title("기록의 입력과 파일").text_sm().p_2().bg(rgb(0xf4f7fb)))
        .child(label("pcb-record-relation", relation.to_owned()))
        .when_some(item["job_id"].as_str(), |panel, id|
        {
            panel.child(label("pcb-record-job", format!("조회한 작업 {id}")))
        })
        .when_some(result["original_job_id"].as_str(), |panel, id|
        {
            panel.child(label("pcb-record-original", format!("원래 게시 작업 {id}")))
        })
        .when_some(snapshot["revision_id"].as_str(), |panel, id|
        {
            panel.child(label("pcb-record-revision", format!("게시 입력 개정 {id}")))
        })
        .when_some(snapshot["snapshot_id"].as_str(), |panel, id|
        {
            panel.child(label("pcb-record-snapshot", format!("보존 스냅샷 {id}")))
        })
        .when_some(snapshot["content_hash"].as_str(), |panel, hash|
        {
            panel.child(label("pcb-record-content", format!("원본 내용 해시 {hash}")))
        })
        .when_some(producer, |panel, name|
        {
            panel.child(label("pcb-record-producer", format!("생성 도구 {name}")))
        });
    if !passed(item)
    {
        return evidence;
    }
    let reader = &report["reader"];
    if item["profile"] == "rfad.exchange.cam/0.1" && let Some(images) = gerber::recorded_images(reader)
    {
        evidence = evidence.child(images);
    }
    if let (Some(shapes), Some(edges)) = (reader["shapes"].as_u64(), reader["edge_segments"].as_u64())
    {
        evidence = evidence.child(label("pcb-kicad-verification",
            format!("구리·홀 객체 {shapes}개 · 외곽 요소 {edges}개")));
    }
    if report["limits"]["kicad_refill_verified_by_this_report"] == false
    {
        evidence = evidence.child(label("pcb-kicad-refill", "이 보고서에서 KiCad 재채움 미검증".to_owned()));
    }
    if report["limits"]["original_rf_semantics"] == "sidecar_only"
    {
        evidence = evidence.child(label("pcb-record-sidecar", "급전과 RF 조건은 sidecar.json에 보존".to_owned()));
    }
    evidence
}

impl OutputView
{
    /// @brief 기록을 연 동안 현재 화면의 표시 층이나 검토 토큰을 과거 작업에 섞지 않는다.
    pub(in crate::output_view) fn manufacturing_basis(&self) -> Div
    {
        let detail = &self.detail;
        let format = detail["result"]["format"].as_str().unwrap_or_else(|| self.pcb.format());
        let (origin, direction) = if format == "kicad_mod"
        {
            ("풋프린트 로컬 원점 · mm", "부품 로컬 좌표 · 추가 반전 없음 · 1:1")
        }
        else
        {
            ("기판 원점 · mm", "위에서 본 실제 좌표 · 1:1")
        };
        let (verification, recipient) = verdict(detail);
        // 선택한 드릴의 원본과 파일 조건을 먼저 읽되, 보존 출력에는 현재 검토의 드릴을 섞지 않는다.
        let mut basis = div().min_w_0().flex().flex_col().gap_2()
            .when(detail.is_null() && self.pcb.tab == Tab::Drill && !rows(&self.preview["desktop_cam"]["drills"]).is_empty(),
                |panel| panel.child(self.drill_basis()))
            .child(section_title("교환 기준").text_sm().p_2().bg(rgb(0xf4f7fb)))
            .child(label("pcb-origin", origin.to_owned()))
            .child(label("pcb-view-direction", direction.to_owned()))
            .child(label("pcb-profile-status", verification.to_owned()))
            .child(label("pcb-recipient-status", recipient.to_owned()).p_1().bg(rgb(0xfff6e8)));
        if !detail.is_null()
        {
            return basis.child(record_evidence(detail, self.snapshot.as_ref()));
        }
        if self.pcb.tab != Tab::Drill && navigation::Source::capture(self).is_some()
        {
            basis = basis.when_some(self.display_basis(), |panel, current| panel.child(current));
        }
        // 같은 보드도 동박을 다시 채우거나 프로젝트의 최소 치수를 바꾸면 검사 결과가 달라진다.
        if format == "kicad_pcb"
        {
            basis = basis.child(label("pcb-kicad-drc-conditions",
                "KiCad에서 동박을 다시 채우고 설계 규칙을 검사하세요. 최소 환형 폭과 간격은 제조 기준과 대조하세요.".to_owned()));
        }
        let profile = self.preview["profile"].as_str().unwrap_or("검토 전");
        basis = basis.when(self.pcb.tab == Tab::Gerber, |panel|
        {
            panel.child(label("pcb-gerber-profile", format!("Gerber X2 · {profile}")))
        }).when(self.pcb.tab == Tab::Drill, |panel|
        {
            panel.child(label("pcb-drill-profile", format!("XNC와 Excellon · {profile}")))
        });
        if let Some(snapshot) = &self.snapshot
        {
            basis = basis.when_some(snapshot["snapshot_id"].as_str(), |panel, id|
            {
                panel.child(label("pcb-source-snapshot", format!("봉인 원본 {id}")))
            }).child(label("pcb-source-time", format!("고정 시각 {}", date(&snapshot["sealed_at"]))));
        }
        basis.when_some(self.preview["review_hash"].as_str(), |panel, digest|
        {
            panel.child(label("pcb-review-hash", format!("검토 해시 {digest}")))
        })
    }
}
