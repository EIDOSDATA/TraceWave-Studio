//! @brief 선택한 저장 입력과 분리해 사용자가 요청한 개정의 실제 해석 작업을 확인한다.

use super::{Context, Div, FocusTarget, Role, Section, Value, Window, Workspace, control, div, label, rgb, rows,
    section_title, table_with_spans, text, uuid};
use crate::workspace::job_state_label;
use gpui::prelude::*;
use serde_json::json;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 최근 작업을 조회하되 결과 없는 작업을 완료 해석으로 대체하지 않는다.
#[derive(Clone, Copy)]
enum Source
{
    Saved,
    Earlier,
}

/// @brief 사용자가 조회한 시점의 실제 작업을 보관하고 다른 조건에서는 숨긴다.
struct Evidence
{
    origin: (Uuid, Uuid),
    job: Option<Uuid>,
    revision: Option<Uuid>,
    detail: Value,
    recording: String,
}

/// @brief 검토와 작업 이동은 별도 버튼으로 제공한다.
pub(super) struct History
{
    queries: [FocusTarget; 2],
    heading: FocusTarget,
    jump: FocusTarget,
    evidence: Option<Evidence>,
}

/// @brief 완료한 다른 입력 개정에서만 원래 실행을 찾는다. 개정 미상 작업은 제외한다.
pub(super) fn earlier(jobs: &[Value], saved: Uuid) -> Option<(Uuid, Uuid)>
{
    jobs.iter().find_map(|row|
    {
        let revision = uuid(&row["revision"])?;
        if revision == saved || row["state"] != "completed" || uuid(&row["solver_run"]).is_none()
        {
            return None;
        }
        Some((uuid(&row["id"])?, revision))
    })
}

/// @brief 조회된 기록 선언만 표시한다. 봉인 참조가 유실되면 조회 오류를 그대로 남긴다.
fn recordings(project: &Project, last: &Value, revision: Uuid) -> String
{
    let result = &last["operation_result"];
    if last["state"] != "completed" || !result["normalized_result"].is_object()
    {
        return "이 작업의 게시 결과 없음".to_owned();
    }
    let Some(run) = uuid(&result["artifact_id"]) else
    {
        return "게시한 실행 ID 미기록".to_owned();
    };
    if uuid(&last["run_id"]) != Some(run) || uuid(&result["snapshot"]["revision_id"]) != Some(revision)
    {
        return "실행 ID 또는 입력 개정 불일치".to_owned();
    }
    let detail = match project.describe_result(&json!({"kind":"solver", "artifact_id":run}))
    {
        Ok(detail) => detail,
        Err(error) => return format!("게시 자료 조회 오류 · {error}"),
    };
    if uuid(&detail["source_revision"]["id"]) != Some(revision)
    {
        return "게시 자료의 원래 입력 개정 불일치".to_owned();
    }
    let state = |key: &str| match detail["available_views"][key].as_bool()
    {
        Some(true) => "기록",
        Some(false) => "미기록",
        None => "미정",
    };
    format!("게시 자료 · 포트 {} · 필드 {} · 방사 {}", state("network"), state("field"), state("radiation"))
}

impl Evidence
{
    /// @brief 실제 작업 조회만 수행하며 저장된 조건·과거 원본·해석 취소 상태는 바꾸지 않는다.
    fn read(project: &Project, origin: (Uuid, Uuid), source: Source) -> Self
    {
        let saved = origin.0;
        let picked = match source
        {
            Source::Saved => project.desktop_solver_attempt(Some(saved))
                .filter(|job| job.is_run).map(|job| (job.job, saved)),
            Source::Earlier => earlier(&project.desktop_job_list(), saved),
        };
        let mut evidence = Self
        {
            origin,
            job: None,
            revision: None,
            detail: Value::Null,
            recording: String::new(),
        };
        let Some((job, revision)) = picked else
        {
            evidence.recording = match source
            {
                Source::Saved => "저장 개정의 최근 해석 작업에 실행 기록이 없습니다.",
                Source::Earlier => "다른 입력 개정의 완료 해석이 없습니다.",
            }.to_owned();
            return evidence;
        };
        evidence.job = Some(job);
        evidence.revision = Some(revision);
        match project.desktop_job_detail(job)
        {
            Ok(detail) =>
            {
                evidence.recording = rows(&detail["events"]).last()
                    .map_or_else(|| "작업 이벤트 미기록".to_owned(), |last| recordings(project, last, revision));
                evidence.detail = detail;
            }
            Err(error) => evidence.recording = format!("작업 조회 오류 · {error}"),
        }
        evidence
    }

    /// @brief 이전 입력을 현재 조건으로 추정하지 않고 식별자와 원래 수량을 함께 보고한다.
    fn render(&self, history: &History, cx: &mut Context<Workspace>) -> Div
    {
        let relevance = match self.revision
        {
            Some(id) if id == self.origin.0 => "저장 개정의 작업",
            Some(_) => "과거 입력 개정의 작업",
            None => "해석 작업 조회",
        };
        let title = div().id("solver-output-evidence").accessibility_id("solver-output-evidence")
            .role(Role::Group).aria_label(relevance).py_1().px_2().border_1().border_color(rgb(0xd5deea))
            .bg(rgb(0xf4f7fb)).focus(|style| style.border_color(rgb(0x1464ce))).child(relevance);
        let mut detail = div().flex().flex_col().gap_2().child(history.heading.track_section(title))
            .child(label("solver-output-actual-records", self.recording.clone()));
        if let Some((job, revision)) = self.job.zip(self.revision)
        {
            let state = job_state_label(self.detail["state"].as_str());
            detail = detail.child(label("solver-output-actual-job", format!("조회 당시 {state} · 작업 {job}")))
                .child(label("solver-output-actual-revision", format!("이 작업의 입력 개정 {revision}")))
                .child(termination(&self.detail));
            let open = control("solver-output-evidence-open", "해당 작업 상세 열기", 52)
                .on_click(cx.listener(move |view, _, window, cx| view.open_solver_job(job, window, cx)));
            detail = detail.child(div().flex().child(history.jump.track(open)));
        }
        detail
    }
}

/// @brief 에너지 미도달은 오류에 남은 기록에서만, 완료는 봉인한 작업 기록에서만 읽는다.
pub(super) fn terminations(detail: &Value) -> &[Value]
{
    match detail["state"].as_str()
    {
        Some("completed") => rows(&detail["native_termination"]["runs"]),
        Some("failed") => rows(&detail["events"]).last()
            .and_then(|event| event["error"]["details"].get("native_termination"))
            .filter(|item| item.is_object()).map(std::slice::from_ref).unwrap_or_default(),
        _ => &[],
    }
}

/// @brief 실제 단계, 에너지 기준과 실행 시간은 해당 작업의 종료 기록에 있는 수치만 사용한다.
fn termination(detail: &Value) -> Div
{
    let mut pane = div().flex().flex_col().gap_1();
    if let Some(error) = detail["native_termination_error"].as_str()
    {
        return pane.child(label("solver-output-actual-error", error.to_owned()).text_color(rgb(0x91251e)));
    }
    if let Some(last) = rows(&detail["events"]).last()
        && let Some(code) = last["error"]["code"].as_str()
    {
        pane = pane.child(label("solver-output-actual-error", format!("{code} · {}", text(&last["error"]["message_ko"]))));
    }
    if terminations(detail).is_empty()
    {
        return pane.child(label("solver-output-actual-none", "조회한 작업에 종료 근거가 없습니다.".to_owned()));
    }
    let data = terminations(detail).iter().enumerate().map(|(index, row)|
    {
        let reached = match row["state"].as_str()
        {
            Some("end_criterion_reached") => "도달",
            Some("energy_threshold_unmet") => "미도달",
            _ => "미기록",
        };
        let number = |key: &str| row[key].as_u64().map_or_else(|| "미기록".to_owned(), |value| value.to_string());
        let steps = format!("{}단계 · 최대 {}", number("timesteps"), number("max_timesteps"));
        let ratio = row["target_energy_ratio"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value:.3e}"));
        let elapsed = row["elapsed_seconds"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value:.2} 초"));
        (format!("solver-output-actual-{index}"), vec![number("excited_port"), reached.to_owned(), steps, ratio, elapsed])
    }).collect();
    pane.child(table_with_spans("solver-output-actual", "작업별 잔류 에너지 종료 근거",
        &["급전", "기준", "실행 단계와 상한", "목표 비율", "계산 시간"], &[1, 2, 3, 2, 2], data))
        .when(detail["native_termination"]["reused"] == true, |pane|
        {
            pane.child(label("solver-output-reused", "재후처리에 사용한 원래 계산의 기록입니다.".to_owned()))
        })
}

impl History
{
    /// @brief 검토 범위와 조회 근거, 실제 작업 순으로 이동한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            queries: std::array::from_fn(|i| FocusTarget::new(49 + i as isize, window, cx)),
            heading: FocusTarget::new(51, window, cx),
            jump: FocusTarget::new(52, window, cx),
            evidence: None,
        }
    }

    /// @brief 현재 선택 조건과 개정으로 조회한 근거만 표시하고 재조회 시 원본을 다시 읽는다.
    pub(super) fn render(&self, origin: (Uuid, Uuid), cx: &mut Context<Workspace>) -> Div
    {
        let commands = [
            ("solver-output-history-saved", "저장 개정의 최근 해석", Source::Saved),
            ("solver-output-history-past", "과거 개정의 완료 해석", Source::Earlier),
        ];
        let actions = commands.into_iter().enumerate().map(|(index, (id, title, source))|
        {
            let action = control(id, title, 49 + index as isize).on_click(cx.listener(move |workspace, _, window, cx|
            {
                let Some(view) = &mut workspace.conditions else
                {
                    return;
                };
                if view.section != Section::Output || view.revision().zip(view.selected) != Some(origin)
                    || workspace.project.saved_revision() != origin.0
                {
                    return;
                }
                let history = &mut view.review_focus.history;
                history.evidence = Some(Evidence::read(&workspace.project, origin, source));
                history.heading.focus(window, cx);
                cx.notify();
            }));
            self.queries[index].track(action)
        });
        div().flex().flex_col().gap_2().pt_2()
            .child(section_title("실제 해석 기록"))
            .child(label("solver-output-history-scope", "작업의 입력 개정별로 조회합니다. 같은 개정에도 다른 조건의 작업이 있을 수 있습니다.".to_owned()))
            .child(div().flex().flex_wrap().gap_2().children(actions))
            .when_some(self.evidence.as_ref().filter(|record| record.origin == origin), |pane, record|
            {
                pane.child(record.render(self, cx))
            })
    }
}
