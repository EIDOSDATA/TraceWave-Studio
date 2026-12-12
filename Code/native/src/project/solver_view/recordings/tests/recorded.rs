//! @brief 승인 사본에서 결과 부재, 계산 실패, 취소 및 원본 유실을 서로 구별한다.

use super::*;

/// @brief 새 프로젝트의 빈 목록과 계산이 끝나지 않은 개정의 등록 자료를 대조한다.
#[test]
#[ignore = "436 결과 없음과 미기록의 승인 사본이 필요합니다."]
fn recorded_s30_empty_keeps_registered_and_historical_sources_after_unsuccessful_runs()
{
    let root = tempfile::tempdir().unwrap();
    let project = approved(root.path(), "새 프로젝트", "Rust",
        "34b2f451bb4396240404d3dc06e25ab507057f37c3d40b2d00ff8a8cd2db7d88");
    assert_eq!(catalog(&project, "all")["items"], json!([]));
    assert_eq!(catalog(&project, "solver")["total"], 0);
    assert!(project.desktop_solver_attempt(None).is_none());
    assert!(project.solver_latest()["result"].is_null());

    let revision = Uuid::parse_str("3349903b-f115-415d-850b-6977ae40439f").unwrap();
    let mut saved = None;
    for (folder, digest, job, state, code) in [
        ("취소된 해석", "d769c18645d507a58482db9546693c6612a7d2750b72cf90de217fd3e30a94ea",
            "e7b9d11e-781c-461b-b635-d8eb526bd138", "cancelled", None),
        ("예산 초과", "52ed9d96857aa3cab058bf749e3f45ac3beb2a7a3a5aaf3a702dfdf11f7f1df9",
            "29a079f5-80b0-45fc-b933-f9766e5a7194", "failed", Some("E_RESOURCE")),
        ("실행 중", "d2f80544fca564cf9ccfa5ac2688ec1a4677a8b46f1af7134e52a20c52651448",
            "2c2fd212-0008-4dde-94f2-8db7e0237a91", "cancelled", None),
    ]
    {
        let project = approved(root.path(), folder, "취소 검수", digest);
        let path = project.root.join("state.json");
        let before = fs::read(&path).unwrap();
        let attempt = project.desktop_solver_attempt(Some(revision)).unwrap();
        assert_eq!(attempt.job, Uuid::parse_str(job).unwrap());
        assert_eq!(attempt.revision, Some(revision));
        assert_eq!(attempt.state, state);
        assert_eq!(attempt.error_code.as_deref(), code);
        assert!(attempt.is_run && !attempt.active);
        assert_eq!(project.job_status(attempt.job, 0).unwrap()["artifacts"], json!([]));

        let current = catalog(&project, "all");
        assert_eq!(current["current_totals"], json!({"network":2, "solver":0}));
        assert_eq!(current["total"], 2);
        assert!(current["items"].as_array().unwrap().iter().all(|row| row["source"]["kind"] == "network"));
        let past = catalog(&project, "solver");
        assert_eq!(past["total"], 3);
        assert!(past["items"].as_array().unwrap().iter().all(|row|
        {
            row["source_revision_id"] == "1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1"
        }));
        let catalogs = (current, past, project.solver_latest());
        if let Some(original) = &saved
        {
            assert_eq!(&catalogs, original);
        }
        else
        {
            saved = Some(catalogs);
        }
        assert_eq!(fs::read(path).unwrap(), before);
    }
}

/// @brief 과거 계산의 S11은 읽되 독립 기록이 없는 전력·방사·필드를 생성하지 않는다.
#[test]
#[ignore = "436 과거 해석 승인 사본이 필요합니다."]
fn recorded_s30_empty_keeps_the_original_network_when_other_views_are_unrecorded()
{
    let root = tempfile::tempdir().unwrap();
    let project = historical(root.path());
    let before = fs::read(project.root.join("state.json")).unwrap();
    let current = catalog(&project, "all");
    assert_eq!(current["current_totals"], json!({"network":1, "solver":0}));
    assert!(matches!(project.describe_result(&current["items"][0]["source"]), Err(Error::MissingArtifact(_))));
    let attempt = project.desktop_solver_attempt(Some(project.head())).unwrap();
    assert_eq!(attempt.state, "interrupted");
    let past = catalog(&project, "solver");
    assert_eq!(past["total"], 1);
    let source = &past["items"][0]["source"];
    assert_eq!(source["artifact_id"], "25ebf92e-a091-4616-94ce-642b3bde1d3c");
    let detail = project.describe_result(source).unwrap();
    assert_eq!(detail["source_revision"]["id"], "f77d73f9-06e8-40ed-9320-530031eb4b84");
    assert_eq!(detail["is_current_design"], false);
    assert_eq!(detail["descriptor"]["sample_count"], 9);
    assert_eq!(detail["descriptor"]["frequency_min_hz"].as_f64(), Some(2e9));
    assert_eq!(detail["descriptor"]["frequency_max_hz"].as_f64(), Some(4e9));
    assert_eq!(detail["available_views"]["network"], true);
    for view in ["field", "radiation", "metrics"]
    {
        assert_eq!(detail["available_views"][view], false);
    }
    let pin = &detail["pin"];
    let fields = project.read_pinned_fields(source, pin, FieldQuery::Describe).unwrap();
    assert_eq!(fields["status"], "unavailable");
    assert_eq!(fields["monitors"], json!([]));
    let metrics = project.read_pinned_metrics(source, pin).unwrap();
    assert_eq!(metrics["status"], "unavailable");
    assert_eq!(metrics["rows"], json!([]));
    assert_eq!(metrics["table_rows"], json!([]));
    assert!(matches!(project.read_pinned_radiation_pattern(source, pin, 0, RadiationObservable::Total),
        Err(Error::MissingArtifact(_))));
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}

/// @brief 작업 메모리에서만 봉인 참조를 누락시켜 방사·전력 조회가 원본 오류를 반환하는지 검증한다.
#[test]
#[ignore = "436 예산 초과 승인 사본의 기존 방사 결과가 필요합니다."]
fn recorded_s30_empty_reports_a_lost_reference_without_hiding_the_network()
{
    let root = tempfile::tempdir().unwrap();
    let mut project = approved(root.path(), "예산 초과", "취소 검수",
        "52ed9d96857aa3cab058bf749e3f45ac3beb2a7a3a5aaf3a702dfdf11f7f1df9");
    let run = Uuid::parse_str("4077ec09-a792-4de4-ba73-1ea80663e606").unwrap();
    let source = json!({"kind":"solver", "artifact_id":run});
    let detail = project.describe_result(&source).unwrap();
    let pin = &detail["pin"];
    let network = project.solver_samples(run).unwrap();
    assert_eq!(detail["available_views"]["radiation"], true);
    assert_eq!(detail["available_views"]["metrics"], true);
    let job = project.state.jobs.values_mut().find(|job| job.run_id == run).unwrap();
    let count = job.artifacts.len();
    job.artifacts.retain(|file| file["role"] != "raw/excitation-1/pcb_nf2ff.h5");
    assert_eq!(job.artifacts.len() + 1, count);
    assert!(matches!(project.read_pinned_metrics(&source, pin), Err(Error::MissingArtifact(_))));
    assert!(matches!(project.read_pinned_radiation_pattern(&source, pin, 0, RadiationObservable::Total),
        Err(Error::MissingArtifact(_))));
    assert_eq!(project.solver_samples(run).unwrap(), network);
    assert_eq!(project.describe_result(&source).unwrap(), detail);
}
