//! @brief 단독 참조의 실제 공개 작업과 등록 캠페인을 작업표·최근 도크·상세 조회에서 대조한다.

use super::*;

const NAME: &str = "독립 네이티브 프로젝트";
const SINGLE: &str = "274ea7f450867381d6a3825bffee1830638131ae54704d7ca8f3285cb567ade2";
const STOP: &str = "a035c62790f7c05c60089a0e2c71184a668256c4883ddfab6a3bcf7060fda464";
const CAMPAIGN: &str = "f2636d200a66bf525f5d33e7c4840751b49b1e4f4f06cb7b9ccdd5eeef6ecc8c";

/// @brief 같은 시각에 시작한 두 작업도 접수 당시의 고유 ID로만 대조한다.
fn selected<'a>(rows: &'a [Value], id: &str) -> &'a Value
{
    rows.iter().find(|item| item["id"] == id).unwrap()
}

/// @brief 입력·계획·준비·실행·재후처리를 같은 단계로 읽지 않고 기존 공개 목록과 상태 파일을 보존한다.
#[test]
#[ignore = "TRACEWAVE_D53_SINGLE 아래 세 격자의 단독 PEC 참조 원문이 필요합니다."]
fn standalone_jobs_and_original_terminations_match_each_grid() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_D53_SINGLE", root.path(), NAME, SINGLE);
    let before = fs::read(project.root.join(STATE_FILE))?;
    let page = catalog(&project)?;
    let rows = project.desktop_job_list();
    assert_eq!(page["total"], 6);
    assert_eq!(rows.len(), 13);
    assert_eq!(project.desktop_job_preview(2), rows[..2]);
    assert_eq!(project.head().to_string(), "28a821ba-d61d-595f-b32a-c2926ca81c3a");
    assert!(project.state.rf_validations.is_empty());
    assert!(project.desktop_design_attempt(project.head())?.is_none());
    let snapshot = selected(&rows, "fa490caf-f119-4119-a402-64be98f5205c");
    assert!(snapshot["reference"].is_null());
    let cases = [
        (3.0, 9087, 116.3339355, [
            "d03f02e8-a9c0-4c98-901d-907ffbac290d", "63856378-9c76-4d28-a352-2877600e246d",
            "600ec098-9b7c-44af-a86b-245cb9743d08", "dbd70639-6073-4f5d-87d4-a2b48dbd99e9",
        ]),
        (2.5, 8190, 146.1122314, [
            "3c2b4c56-74f3-4622-bf35-fc9f6b7a63be", "4c80ee90-8c14-4f73-82b4-308eec1d574e",
            "d805bfcc-27ee-411a-b2f0-644b6a52c2a5", "30618aee-0f87-47dd-bf1a-9204b9565049",
        ]),
        (2.0, 7332, 182.4992335, [
            "9258c163-6742-4aa9-b829-0848416f750e", "7ac372b7-1216-40d9-bec7-837832f8aaa0",
            "aaab0f13-af9e-4b09-8ee5-24bbebd16075", "7f7cbf44-b4f1-460b-8477-42d3eaf7f911",
        ]),
    ];
    for (grid, steps, seconds, ids) in cases
    {
        let mut original = None;
        for (phase, id) in ["plan", "prepare", "solve", "postprocess"].into_iter().zip(ids)
        {
            let row = selected(&rows, id);
            let reference = &row["reference"];
            assert_eq!(reference["kind"], "standalone");
            assert_eq!(reference["grid_mm"].as_f64(), Some(grid));
            assert_eq!(reference["phase"], phase);
            assert!(reference["campaign"].is_null());
            let source = project.desktop_reference_job(id.parse().unwrap())?.unwrap();
            assert!(source.campaign.is_none());
            assert_eq!(source.name, "고정 PEC 다이폴");
            assert_eq!(source.case_id, "pec-dipole-nf2ff");
            assert_eq!(source.phase, phase);
            assert_eq!(source.grid_mm, grid);
            assert_eq!(source.revision, project.head());
            assert_eq!(row["id"], json!(source.job));
            assert_eq!(row["run_id"], json!(source.run));
            assert_eq!(project.desktop_reference_run(source.run)?.as_ref(), Some(&source));
            if matches!(phase, "plan" | "prepare")
            {
                assert!(row["solver_run"].is_null());
                continue;
            }
            assert_eq!(row["solver_run"], json!(source.run));
            let result = page["items"].as_array().unwrap().iter()
                .find(|item| item["source"]["artifact_id"] == row["solver_run"]).unwrap();
            assert_eq!(result["source"], json!({"kind":"solver", "artifact_id":source.run}));
            let detail = project.desktop_job_detail(source.job)?;
            assert!(detail["native_termination_error"].is_null());
            let stop = &detail["native_termination"];
            assert_eq!(stop["reused"], phase == "postprocess");
            let first = &stop["runs"][0];
            assert_eq!(first["timesteps"], steps);
            assert_eq!(first["max_timesteps"], 30000);
            assert_eq!(first["target_energy_ratio"].as_f64(), Some(1e-5));
            assert!((first["elapsed_seconds"].as_f64().unwrap() - seconds).abs() < 1e-9);
            let samples = project.solver_samples(source.run)?;
            if phase == "solve"
            {
                original = Some(samples["samples"].clone());
            }
            else
            {
                assert_eq!(original.as_ref(), Some(&samples["samples"]));
            }
        }
    }
    assert_eq!(catalog(&project)?, page);
    assert_eq!(fs::read(project.root.join(STATE_FILE))?, before);
    Ok(())
}

/// @brief 같은 초의 취소와 원시 자료 해시 실패는 기존 여섯 결과나 완료 작업의 종료값을 대신 표시하지 않는다.
#[test]
#[ignore = "TRACEWAVE_D53_STOP 아래 단독 참조 취소 및 실패 원문이 필요합니다."]
fn standalone_stop_and_failure_have_no_new_result() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_D53_STOP", root.path(), NAME, STOP);
    let before = fs::read(project.root.join(STATE_FILE))?;
    let page = catalog(&project)?;
    let rows = project.desktop_job_list();
    let dock = project.desktop_job_preview(2);
    assert_eq!(dock, rows[..2]);
    assert_eq!(page["total"], 6);
    assert!(project.desktop_design_attempt(project.head())?.is_none());
    for (id, phase, state) in [
        ("a0751703-fbc2-458d-9ef2-216e43199745", "solve", "cancelled"),
        ("6b59d6df-900a-4bc3-b61c-10baeb69948c", "postprocess", "failed"),
    ]
    {
        let row = selected(&dock, id);
        assert_eq!(row["reference"]["kind"], "standalone");
        assert_eq!(row["reference"]["phase"], phase);
        assert_eq!(row["reference"]["grid_mm"].as_f64(), Some(3.0));
        assert!(row["solver_run"].is_null());
        let source = project.desktop_reference_job(id.parse().unwrap())?.unwrap();
        assert_eq!(source.phase, phase);
        assert_eq!(source.revision, project.head());
        assert_eq!(source.grid_mm, 3.0);
        assert!(source.campaign.is_none());
        assert_eq!(project.desktop_reference_run(source.run)?.as_ref(), Some(&source));
        let detail = project.desktop_job_detail(source.job)?;
        assert_eq!(detail["state"], state);
        assert!(detail["native_termination"].is_null());
        if state == "failed"
        {
            assert_eq!(detail["events"].as_array().unwrap().last().unwrap()["error"]["code"], "E_HASH");
        }
    }
    assert_eq!(catalog(&project)?, page);
    assert_eq!(fs::read(project.root.join(STATE_FILE))?, before);
    Ok(())
}

/// @brief 3 mm 준비 계획의 손상으로 원해석과 재후처리의 출처는 차단하고 다른 격자는 계속 읽는다.
#[test]
#[ignore = "TRACEWAVE_D53_SINGLE 아래 단독 참조 준비 원문이 필요합니다."]
fn tampered_preparation_cannot_become_a_design_or_change_another_grid() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_D53_SINGLE", root.path(), NAME, SINGLE);
    let path = project.root.join("projects").join(NAME)
        .join("solver-artifacts/7b41d311-b3d5-4bfa-b7c5-2aa4b835ebf1/prepared-plan.json");
    let original = fs::read(&path)?;
    let job = Uuid::parse_str("600ec098-9b7c-44af-a86b-245cb9743d08").unwrap();
    let reused = Uuid::parse_str("bfe9a3a1-ee3c-4f4f-ba29-101b2214aea8").unwrap();
    let other = Uuid::parse_str("43a65ac3-1411-4fea-8f81-1fbcbb28f4a6").unwrap();
    let source = project.desktop_reference_job(job)?.unwrap();
    fs::write(&path, b"{}")?;
    assert!(project.desktop_reference_job(job).is_err());
    assert!(project.desktop_reference_run(reused).is_err());
    assert_eq!(project.desktop_reference_run(other)?.unwrap().grid_mm, 2.5);
    assert_eq!(fs::read(&path)?, b"{}");
    fs::write(path, original)?;
    assert_eq!(project.desktop_reference_job(job)?, Some(source));
    assert_eq!(project.desktop_reference_run(reused)?.unwrap().grid_mm, 3.0);
    Ok(())
}

/// @brief 등록 캠페인의 모든 단계는 기존 권위 조회와 같은 소유자·격자·개정 및 실행을 가리킨다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full 캠페인의 원문이 필요합니다."]
fn campaign_and_standalone_queries_preserve_registered_owners() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = copy(root.path(), "full", CAMPAIGN)?;
    let rows = project.desktop_job_list();
    assert_eq!(rows.len(), 12);
    assert_eq!(project.desktop_job_preview(2), rows[..2]);
    for row in rows
    {
        let id = serde_json::from_value(row["id"].clone())?;
        let owner = project.desktop_rf_job(id)?.unwrap();
        let source = project.desktop_reference_job(id)?.unwrap();
        assert_eq!(source.campaign, Some(owner.campaign));
        assert_eq!(source.name, owner.name);
        assert_eq!(source.case_id, owner.case_id);
        assert_eq!(source.grid_mm, owner.grid_mm);
        assert_eq!(source.phase, owner.phase);
        assert_eq!(source.revision, owner.revision);
        assert_eq!(source.job, owner.job);
        assert_eq!(source.run, owner.run);
        let reference = &row["reference"];
        assert_eq!(reference["kind"], "campaign");
        assert_eq!(reference["campaign"], json!(owner.campaign));
        assert_eq!(reference["phase"], owner.phase);
        assert_eq!(reference["grid_mm"].as_f64(), Some(owner.grid_mm));
        assert_eq!(project.desktop_reference_run(owner.run)?, Some(source));
    }
    Ok(())
}
