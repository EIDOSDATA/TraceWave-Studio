//! @brief 선택한 작업의 현재 상태와 실행 당시 입력, 보존 산출물, 실제 종료 근거를 표시한다.

use super::*;
use selection::Source;

impl JobView
{
    /// @brief 단계와 동작은 본문에 두고 전체 식별자와 조회 문맥은 속성에 둔다.
    pub(super) fn render_detail(&self, project: &Project, row: &Value, cx: &mut Context<Workspace>) -> (Div, Div)
    {
        let mut body = self.status(row);
        let mut inspector = properties(project, row, &self.reference);
        let Some(id) = identity(&row["id"]) else
        {
            return (body, inspector);
        };
        if let Err(message) = reference::check(&self.reference, row)
        {
            let warning = div().id("job-reference-error").accessibility_id("job-reference-error")
                .role(Role::Alert).aria_label(message.clone()).child(message)
                .bg(rgb(0xffefed)).text_color(rgb(0x91251e)).p_2();
            return (body.child(warning).child(self.refresh_focus.track(self.query_button(id, cx))), inspector);
        }
        let detail = match project.desktop_job_detail(id)
        {
            Ok(detail) if selection::matches_detail(row, &detail) => detail,
            result =>
            {
                let message = result.err().map_or_else(|| "선택한 실행과 최신 기록이 일치하지 않습니다.".to_owned(),
                    |error| error.to_string());
                body = body.child(div().id("job-detail-error").accessibility_id("job-detail-error").role(Role::Alert)
                    .aria_label(message.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message))
                    .child(self.refresh_focus.track(self.query_button(id, cx)));
                return (body, inspector);
            }
        };
        let events = detail["events"].as_array().map_or(&[][..], Vec::as_slice);
        let latest = events.last().unwrap_or(&Value::Null);
        let current = text(&latest["utc"]);
        let status = format!("상태 {} · 마지막 기록 {current}", state(&detail["state"]));
        let snapshot = &latest["operation_result"]["snapshot"];
        inspector = inspector.child(context::job_authority("job-detail", &detail, false))
            .when_some(snapshot["snapshot_id"].as_str(), |panel, id|
            {
                panel.child(label("job-detail-snapshot", format!("실행 스냅샷 {id}")))
            })
            .when_some(snapshot["content_hash"].as_str(), |panel, hash|
            {
                panel.child(label("job-detail-content", format!("봉인 원문 해시 {hash}")))
            });
        body = body.when(row["active"] == true && latest["progress_basis"] == "indeterminate", |panel|
            {
                panel.child(label("job-detail-progress", "진행률 미제공".to_owned()))
                    .child(label("job-detail-progress-policy",
                        "현재 단계와 마지막 기록 시각을 표시합니다. 취소를 요청하면 같은 작업의 종료 상태를 확인합니다.".to_owned()))
            });
        let empty = detail["artifacts"].as_array().is_none_or(Vec::is_empty);
        let summary = div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap_2()
            .when(self.queried != Some(id), |panel| panel.child(label("job-detail-recent", format!("마지막 기록 {current}"))))
            .when(self.queried == Some(id), |panel| panel.child(div().id("job-query-status")
                .accessibility_id("job-query-status").role(Role::Status).aria_label(status.clone()).child(status)))
            .when(empty, |line| line.child(self.artifacts(id, &detail, cx)));
        let history = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(summary)
            .when_some(detail["native_termination_error"].as_str(), |panel, error|
            {
                panel.child(label("job-termination-read-error", format!("봉인 종료 근거를 읽을 수 없습니다. {error}")))
            })
            .when(detail["native_termination"].is_object(), |panel|
            {
                panel.child(solver_termination::completed(&detail["native_termination"]))
            })
            .when_some(solver_termination::failure(latest), |panel, evidence| panel.child(evidence))
            .when(matches!(selection::source(row), Some(Source::Solver(_))), |panel|
            {
                panel.child(log::buttons(self.cancel_generation, id, row, &detail, cx))
            })
            .when(!empty, |panel| panel.child(self.artifacts(id, &detail, cx)))
            .child(section_title("작업 이벤트").text_sm())
            .child(div().id("job-event-list").accessibility_id("job-event-list").role(Role::Group)
                .aria_label("작업 이벤트").flex().flex_col().gap_1().children(events.iter().map(|event|
                {
                    let number = event["seq"].as_u64().unwrap_or_default();
                    let message = format!("{number} · {} · {}{}", state(&event["state"]), text(&event["utc"]),
                        event_details(event));
                    label(format!("job-event-{number}"), message)
                })));
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(body)
            .child(self.detail_actions(id, row, cx))
            .child(history);
        (self.refresh_focus.track_group(panel, |parts| parts.get(1)), inspector)
    }

    /// @brief 결과 열기와 취소는 동시에 제공하지 않으며 선택한 원본에만 연결한다.
    fn detail_actions(&self, id: Uuid, row: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let mut actions = div().flex().flex_wrap().gap_2();
        if let Some(source) = selection::source(row)
        {
            let (button, name) = match source
            {
                Source::Solver(_) => ("job-open-solver-result", "이 해석 결과 열기"),
                Source::Cad(_) => ("job-open-cad-result", "CAD 형상 열기"),
                Source::Output(_) => ("job-open-output-record", "출력 기록 열기"),
            };
            let open = command(self.detail_button(button, name, 47), Some(id), cx, move |workspace, window, cx|
            {
                workspace.open_job_source(id, source, window, cx);
            });
            actions = actions.child(self.open_focus.track(open));
        }
        else if let Some(request) = cancellation::Request::capture(self.cancel_generation, row)
        {
            let button = named_control(request.element_id(), "작업 취소", 47).accessibility_id("job-request-cancel");
            let cancel = command(button, Some(id), cx, move |workspace, window, cx|
            {
                workspace.cancel_job_from_list(&request, window, cx);
            });
            actions = actions.child(self.cancel_focus.track(cancel));
        }
        let button = self.detail_button("job-back-row", "선택한 행으로", 208);
        let back = command(button, Some(id), cx, move |workspace, window, cx|
        {
            workspace.focus_job_row(id, window, cx);
        });
        actions.child(self.query_button(id, cx).track_focus(&self.refresh_focus.handle()))
            .child(self.back_focus.track(back))
    }

    /// @brief 같은 작업을 다시 선택하거나 조회하면 이전 상세의 접근성 요청을 새 단추로 전달하지 않는다.
    fn detail_button(&self, key: &'static str, name: &'static str, order: isize) -> Stateful<Div>
    {
        named_control(format!("{key}-{}", self.cancel_generation), name, order).accessibility_id(key)
    }

    /// @brief 상태를 다시 읽는 명령은 취소 접수 뒤에도 같은 초점 대상을 유지한다.
    fn query_button(&self, id: Uuid, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        command(self.detail_button("job-refresh-state", "현재 상태 조회", 48), Some(id), cx,
            move |workspace, window, cx| workspace.refresh_job_from_list(id, window, cx))
    }

    /// @brief 사용자가 펼친 작업에 등록된 파일만 보여 주고 원본 파일의 재검수와 구분한다.
    fn artifacts(&self, id: Uuid, detail: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let files = detail["artifacts"].as_array().map_or(&[][..], Vec::as_slice);
        let count = label("job-detail-artifacts", format!("기록 산출물 {}개", files.len()));
        if files.is_empty()
        {
            return div().child(count);
        }
        let expanded = self.artifacts_open == Some(id);
        let toggle = self.detail_button("job-artifacts-toggle", "산출물과 해시", 207).aria_expanded(expanded);
        let button = command(toggle, Some(id), cx, move |workspace, window, cx|
        {
            if let Some(view) = workspace.jobs.as_mut()
            {
                view.artifacts_open = (!expanded).then_some(id);
                view.artifacts_focus.focus_after_layout(&workspace.scroll, window, cx);
                cx.notify();
            }
        });
        let header = div().flex().flex_wrap().items_center().gap_2().child(count)
            .child(button.track_focus(&self.artifacts_focus.handle()));
        let mut rows = artifact_rows(files).map(|(index, description, digest)|
        {
            div().min_w_0().p_2().bg(rgb(0xf4f7fb))
                .child(label(format!("job-artifact-{index}"), description))
                .when_some(digest, |item, digest|
                {
                    item.child(label(format!("job-artifact-sha-{index}"), digest))
                })
        });
        // 목록 전체의 높이와 관계없이 펼친 단추와 안내, 첫 파일의 경계만 함께 확인한다.
        let first = div().w_full().min_w_0().flex().flex_col().gap_1().child(header)
            .when(expanded, |panel| panel
                .child(label("job-artifact-policy", "등록 당시의 파일 정보와 해시입니다. 현재 파일은 재검수하지 않았습니다.".to_owned()))
                .when_some(rows.next(), |list, row| list.child(row)));
        div().w_full().min_w_0().flex().flex_col().gap_1()
            .child(self.artifacts_focus.track_group(first, |parts| parts.first()))
            .when(expanded, |panel| panel.children(rows))
    }
}

/// @brief 첫 항목과 이어지는 목록에 같은 원본 순번을 사용한다. 파일을 다시 열거나 해시를 대신 계산하지 않는다.
pub(super) fn artifact_rows(files: &[Value]) -> impl Iterator<Item = (usize, String, Option<String>)> + '_
{
    files.iter().enumerate().map(|(index, artifact)|
    {
        let name = text(&artifact["uri"]);
        let role = text(&artifact["role"]);
        let bytes = artifact["bytes"].as_u64().map_or_else(|| "크기 미기록".to_owned(), |n| format!("{n}바이트"));
        let digest = artifact["sha256"].as_str().map(|hash| format!("SHA-256 {hash}"));
        (index, format!("{role} · {name} · {bytes}"), digest)
    })
}

/// @brief 선택 당시의 입력을 현재 편집과 마지막 저장 개정 양쪽에 대조한다.
fn properties(project: &Project, row: &Value, verified: &reference::Verified) -> Div
{
    let head = project.head();
    let saved = project.saved_revision();
    let relation = reference::relation(row, head, saved);
    div().min_w_0().flex().flex_col().gap_2().p_2().text_sm().text_color(rgb(0x20344c))
        .child(section_title("작업 문맥").text_sm())
        .when_some(reference::properties("job-detail", verified, row), |pane, scope| pane.child(scope))
        .child(label("job-detail-relation", relation.to_owned()).p_2()
            .bg(rgb(if identity(&row["revision"]) == Some(head) { 0xe7f1ff } else { 0xfff6e8 })))
        .child(label("job-detail-revision", format!("입력 개정 {}", text(&row["revision"]))))
        .child(label("job-detail-current-revision", format!("현재 편집 개정 {head}")))
        .child(label("job-detail-saved-revision", format!("마지막 저장 개정 {saved}")))
        .child(label("job-detail-id", format!("작업 {}", text(&row["id"]))))
        .when_some(row["solver_run"].as_str(), |panel, id|
        {
            panel.child(label("job-detail-run-id", format!("해석 실행 {id}")))
        })
        .when(!row["solver_run"].is_string(), |panel| panel
            .child(label("job-detail-execution", format!("실행 {}", text(&row["run_id"])))))
        .child(label("job-detail-accepted", format!("접수 시각 {}", text(&row["accepted_utc"]))))
}
