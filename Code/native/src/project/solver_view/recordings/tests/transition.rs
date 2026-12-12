//! @brief 과거 결과를 선택한 상태에서 현행 해석의 실제 완료 게시와 중복 접수를 검증한다.

use super::*;
use std::time::{Duration, Instant};

/// @brief 준비와 실행 중에는 기존 선택 목록을 유지하고 완료 이벤트에서만 새 실행을 허용한다.
fn complete(project: &mut Project, job: Uuid, before: &Value, budget: f64)
{
    let deadline = Instant::now() + Duration::from_secs_f64(budget + 15.0);
    let mut observed_running = false;
    loop
    {
        if Instant::now() >= deadline
        {
            project.stop_desktop_solver().unwrap();
            panic!("네이티브 해석이 예산과 종료 대기 시간을 초과했습니다.");
        }
        let status = project.tick_desktop_solver_run(job).unwrap();
        match status["state"].as_str().unwrap()
        {
            "completed" =>
            {
                assert_eq!(status["native_worker_attached"], true);
                assert!(observed_running);
                return;
            }
            "preparing" | "running" | "postprocessing" =>
            {
                if status["state"] == "running" && !observed_running
                {
                    let attempt = project.desktop_solver_attempt(Some(project.head())).unwrap();
                    assert!(attempt.active && attempt.is_run);
                    assert_eq!(attempt.job, job);
                    assert_eq!(attempt.state, "running");
                    assert_eq!(catalog(project, "all"), *before);
                    assert_eq!(catalog(project, "solver")["total"], 1);
                    observed_running = true;
                }
            }
            _ => panic!("완료 전 예상 밖의 해석 상태입니다. {status}"),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// @brief 9점의 과거 해석을 보존하며 17점의 현재 결과를 한 번만 게시하고 재개방 후 확인한다.
#[test]
#[ignore = "436 과거 해석 승인 사본과 네이티브 openEMS가 필요합니다."]
fn recorded_s30_empty_only_publishes_a_new_solver_result_after_native_completion()
{
    let root = tempfile::tempdir().unwrap();
    let mut project = historical(root.path());
    let path = project.root.clone();
    let revision = project.saved_revision();
    assert_eq!(revision.to_string(), "09a61a73-9027-4c25-afcf-7eff877b43f8");
    let document = project.read_revision(revision).unwrap();
    let current = catalog(&project, "all");
    assert_eq!(current["current_totals"]["solver"], 0);
    let past = catalog(&project, "solver");
    let old_source = &past["items"][0]["source"];
    let old_run = serde_json::from_value(old_source["artifact_id"].clone()).unwrap();
    let old_network = project.solver_samples(old_run).unwrap();
    let old_detail = project.describe_result(old_source).unwrap();
    assert_eq!(old_network["samples"].as_array().unwrap().len(), 9);

    let condition = Uuid::parse_str("473fac4b-7d14-4d80-ae94-c2411c45edb4").unwrap();
    let command = Uuid::new_v4();
    let pending = project.begin_desktop_solver_preparation(revision, condition, command).unwrap();
    let ready = project.publish_desktop_solver_preparation(pending.compute().unwrap()).unwrap();
    let plan = &ready["prepared_plan"];
    let prepared = serde_json::from_value(plan["prepared_plan_id"].clone()).unwrap();
    let hash = plan["content_hash"].as_str().unwrap();
    let budget = ready["budget_seconds"].as_f64().unwrap();
    assert_eq!(catalog(&project, "all"), current);
    let job = project.start_desktop_solver_run(revision, prepared, hash, budget, command).unwrap();
    assert_eq!(project.job_status(job, 0).unwrap()["state"], "queued");
    assert_eq!(catalog(&project, "all"), current);
    complete(&mut project, job, &current, budget);

    let changed = catalog(&project, "all");
    assert_eq!(changed["current_totals"], json!({"network":1, "solver":1}));
    assert_eq!(changed["items"][1], current["items"][0]);
    let stale = json!({"kind":"all", "offset":0, "limit":25, "catalog_hash":current["catalog_hash"]});
    assert!(matches!(project.result_sources(&stale), Err(Error::Conflict(_))));
    let new_source = &changed["items"][0]["source"];
    let latest = project.solver_latest();
    assert_eq!(latest["job_id"], json!(job));
    assert_eq!(latest["result"]["artifact_id"], new_source["artifact_id"]);
    assert_ne!(new_source, old_source);
    let detail = project.describe_result(new_source).unwrap();
    assert_eq!(detail["is_current_design"], true);
    assert_eq!(detail["source_revision"]["id"], json!(revision));
    assert_eq!(detail["descriptor"]["sample_count"], 17);
    assert_eq!(catalog(&project, "solver")["total"], 2);
    project.save(revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&path).unwrap();
    let before_replay = fs::read(path.join("state.json")).unwrap();
    assert_eq!(reopened.start_desktop_solver_run(revision, prepared, hash, budget, command).unwrap(), job);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), before_replay);
    assert_eq!(reopened.saved_revision(), revision);
    assert_eq!(reopened.read_revision(revision).unwrap(), document);
    assert_eq!(catalog(&reopened, "all"), changed);
    assert_eq!(catalog(&reopened, "solver")["total"], 2);
    assert_eq!(reopened.describe_result(new_source).unwrap(), detail);
    assert_eq!(reopened.describe_result(old_source).unwrap(), old_detail);
    assert_eq!(reopened.solver_samples(old_run).unwrap(), old_network);
}
