//! @brief 검색한 이벤트에서 동일 작업의 완료 로그만 열고 검색 조건과 선택한 행을 보존한다.

use super::*;

/// @brief 실행 중이던 시점도 같은 작업의 최종 로그를 열 수 있지만 다른 실행의 파일은 연결하지 않는다.
fn matches(row: &Value, detail: &Value) -> bool
{
    let Some(events) = detail["events"].as_array() else
    {
        return false;
    };
    let mut found = events.iter().filter(|event| event["seq"] == row["seq"]);
    detail["job_id"] == row["job_id"] && detail["state"] == "completed"
        && events.last().is_some_and(|last| last["state"] == "completed" && last["run_id"] == row["run_id"])
        && found.next().is_some_and(|event| event["run_id"] == row["run_id"]
            && event["state"] == row["state"] && event["utc"] == row["utc"])
        && found.next().is_none()
}

/// @brief 진단 JSON과 구분해 완료 작업에 실제로 봉인한 로그만 제공한다.
pub(in crate::workspace::job_view) fn event_buttons(
    owner: Uuid, row: &Value, detail: &Value, targets: &[super::super::FocusTarget], cx: &mut Context<Workspace>,
) -> Option<Div>
{
    let job = identity(&row["job_id"])?;
    let run = row["run_id"].as_str()?;
    let input = row["revision"].as_str()?;
    let logs = detail["sealed_logs"].as_array()?;
    if logs.is_empty() || !matches(row, detail)
    {
        return None;
    }
    Some(div().flex().flex_wrap().items_center().gap_2()
        .child(label("job-events-logs", "같은 작업의 완료 로그".to_owned()))
        .children(logs.iter().enumerate().filter_map(|(index, log)|
        {
            let path = log.as_str()?.to_owned();
            let run = run.to_owned();
            let input = input.to_owned();
            let button = named_control(format!("job-events-log-{index}"), caption(&path, index), 44 + index as isize);
            let target = targets.get(index)?;
            Some(target.track(action(button, owner, cx, move |workspace, window, cx|
            {
                open(workspace, job, &run, &input, &path, window, cx);
            })))
        })))
}

/// @brief 이벤트로 진입한 경우에만 목록 재구성을 건너뛰고 원래 행을 다시 가리킨다.
pub(super) fn close(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let Some(view) = workspace.jobs.as_mut() && let Some(events) = view.events.as_mut()
    {
        view.log = None;
        events.refresh_source(&workspace.project);
        workspace.scroll.set_offset(Default::default());
        events.focus_selection(window, cx);
        workspace.error = None;
        cx.notify();
    }
    else
    {
        workspace.open_jobs(window, cx);
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 과거 상태와 완료 상태는 달라도 되며 순번·실행·기록 시각은 같아야 한다.
    #[test]
    fn historical_event_only_links_to_its_own_completed_run()
    {
        let row = json!({"job_id":"j","seq":2,"run_id":"r","state":"running","utc":"start"});
        let mut detail = json!({"job_id":"j","state":"completed","events":[row,
            {"seq":3,"run_id":"r","state":"completed","utc":"end"}]});
        assert!(matches(&row, &detail));
        for (key, value) in [("job_id","other"), ("run_id","other"), ("utc","end"), ("state","completed")]
        {
            let mut other = row.clone();
            other[key] = json!(value);
            assert!(!matches(&other, &detail));
        }
        detail["events"][1]["seq"] = json!(2);
        assert!(!matches(&row, &detail));
    }
}
