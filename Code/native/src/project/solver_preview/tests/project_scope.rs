//! @brief 저장 PCB에 지원 범위 밖의 자료가 있을 때 실제 검토와 실행 전 확인이 가리키는 입력을 대조한다.

use super::*;

/// @brief 외곽을 유지한 채 가공 자료나 물리 설정만 추가한 경우를 공개 검토와 데스크톱에서 각각 읽는다.
#[test]
fn pcb_scope_blocker_identifies_saved_extension()
{
    let root = tempfile::tempdir().unwrap();
    let mut pcb = initial();
    pcb["pcb"] = crate::project::pcb_import::patch::empty_pcb();
    let mut setup = initial();
    let empty = crate::physical_setup::model(&setup).unwrap();
    setup["extensions"][crate::physical_setup::KEY] = empty;
    for (name, source, field, part) in [
        ("가공", pcb, "pcb", "가공·교환"),
        ("물리", setup, "extensions.rfad.physical_setup", "물리 설정"),
    ]
    {
        let project = Project::create(&root.path().join(name), &source).unwrap();
        let report = review(&project, settings());
        check_first(&report, field, part);
    }
}

/// @brief 연구 후보의 준비 계획은 기존 미지원 분류를 직접 반환한다.
#[test]
fn pcb_scope_preserves_native_candidate_error()
{
    let mut source = initial();
    source["pcb"] = crate::project::pcb_import::patch::empty_pcb();
    let native = native_pcb_settings(&settings(), "연구 후보").unwrap();
    let plan = crate::solver::make_native_plan(Value::Null, source, native, Path::new("실행하지 않는 작업자"));
    assert!(matches!(plan, Err(Error::Unsupported(message)) if message.contains("가공·교환")));
}

fn check_first(report: &Value, field: &str, part: &str)
{
    let row = &report["blocking_diagnostics"][0];
    assert_eq!(row["code"], "E_UNSUPPORTED", "{row}");
    assert_eq!(row["details"]["field_path"], field);
    assert_eq!(row["field_paths"], json!([field]));
    let reason = row["message_ko"].as_str().unwrap();
    assert!(reason.contains(part) && !reason.contains("직사각"), "{reason}");
    assert!(report.get("mesh").is_none());
}

/// @brief 원본 폴더를 프로젝트로 열지 않고 해시가 맞는 단일 개정만 읽어 새 임시 사본을 만든다.
fn source(key: &str, relative: &str, hash: &str) -> Value
{
    let file = PathBuf::from(std::env::var_os(key).unwrap()).join(relative);
    let bytes = fs::read(file).unwrap();
    assert_eq!(crate::canonical::sha256(&bytes), hash);
    serde_json::from_slice(&bytes).unwrap()
}

/// @brief 정상 17점 설계와 21·51번 입력을 각각 검사한다. 차단된 두 사본은 스냅샷만 만들고 계획을 게시하지 않는다.
#[test]
#[ignore = "TRACEWAVE_S20_REVIEW, TRACEWAVE_S21_PART, TRACEWAVE_S50_PCB와 TRACEWAVE_OPENEMS가 필요합니다."]
fn recorded_pcb_scope_compares_native_step_and_pcb()
{
    let root = tempfile::tempdir().unwrap();
    let (normal, condition) = crate::project::solver_review_fixture::single_port();
    let ready = Project::create(&root.path().join("정상"), &normal).unwrap();
    let review = ready.desktop_prepare_solver_preview(ready.saved_revision(), condition).unwrap().compute();
    assert_eq!(review["estimated"]["estimated_grid_points"], 282240);
    assert_eq!(review["desktop_scope"]["model_report"]["frequency_hz"].as_array().unwrap().len(), 17);
    assert!(ready.desktop_job_list().is_empty());

    let step = source("TRACEWAVE_S21_PART", "revisions/75d4d50c-f38a-4fc1-a70c-52c130b5ba9c/project.json",
        "dd095cb47dd78b7dfe1d96affbb3243e7109266a8e29304259b7a1c5e937ad1c");
    let parts = step["extensions"][crate::physical_setup::KEY]["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| part["kind"] == "step" && part["include_in_em"] == false));
    let pcb = source("TRACEWAVE_S50_PCB", "Project/revisions/7a686e03-376d-43e0-8087-bbfad599eec3/project.json",
        "c33a752e5f132d029f863bfb39e402b22e24f743c353416ee58f513d1299d5e3");
    assert_eq!(pcb["board"]["cutouts"].as_array().unwrap().len(), 3);
    for (name, document, field, part) in [
        ("외부 STEP", step, "extensions.rfad.physical_setup", "STEP"),
        ("PCB 기록", pcb, "pcb", "기판 절삭"),
    ]
    {
        assert_eq!(document["board"]["outline"]["kind"], "rectangle");
        let mut project = Project::create(&root.path().join(name), &document).unwrap();
        let original = project.saved_revision();
        let id = Uuid::new_v4();
        let receipt = project.create_desktop_solver_condition(original, id, "범위 확인", &settings()).unwrap();
        let revision = receipt.new_revision;
        project.save(revision).unwrap();
        let report = project.desktop_prepare_solver_preview(revision, id).unwrap().compute();
        check_first(&report, field, part);
        assert!(project.desktop_job_list().is_empty());
        let pending = project.begin_desktop_solver_preparation(revision, id, Uuid::new_v4()).unwrap();
        let jobs = project.desktop_job_list();
        assert_eq!(jobs.len(), 1);
        let Err(error) = pending.compute() else { panic!("지원 범위 밖의 분석 계획 준비") };
        assert!(matches!(&error, Error::FieldContext { path, .. } if *path == field));
        assert_eq!(error.to_string(), format!("E_UNSUPPORTED {}", report["blocking_diagnostics"][0]["message_ko"].as_str().unwrap()));
        assert_eq!(project.desktop_job_list(), jobs);
        assert_eq!(project.read_revision(original).unwrap(), document);
        assert_eq!(project.saved_revision(), revision);
    }
}
