//! @brief 436의 두 포트 저장본에서 P2 극성·방향만 고쳐 각 검사 개정과 과거 101개 표본을 대조한다.

use super::*;

const ONE: Uuid = Uuid::from_u128(0x6e);
const TWO: Uuid = Uuid::from_u128(0x6f);
const START: &str = "48bb0403-ced2-4e20-8f97-391a142a08a7";
const MIDDLE: &str = "b5427665-02a8-4b58-9f0a-b99797c089e7";
const END: &str = "df7b6cff-89c9-459c-b0ca-f8b12c37f21b";

/// @brief P1과 P2가 같은 반환 도체를 공유해도 PCB 지원 차단을 해당 급전에만 연결한다.
fn check(project: &Project, fields: &[&str]) -> Result<Value>
{
    let revision = project.saved_revision();
    let first = project.desktop_check_saved_port_input(revision, ONE)?;
    let second = project.desktop_check_saved_port_input(revision, TWO)?;
    assert_eq!(first["solver_port_diagnostic_count"], 0);
    assert_eq!(first["solver_project_diagnostic_count"], fields.len());
    assert_eq!(second["revision_id"], json!(revision));
    assert_eq!(second["project_diagnostic_count"], 0);
    assert_eq!(second["solver_port_diagnostic_count"], fields.len());
    assert_eq!(second["solver_project_diagnostic_count"], fields.len());
    let rows = second["diagnostics"].as_array().unwrap();
    assert_eq!(rows.len(), fields.len());
    for (row, field) in rows.iter().zip(fields)
    {
        assert_eq!(row["code"], "E_UNSUPPORTED");
        assert_eq!(row["field_paths"], json!([format!("ports.{TWO}.{field}")]));
    }
    Ok(second)
}

/// @brief 지원 범위 밖의 저장값을 두 개정으로 고친 뒤 같은 원본 명령의 재전송과 과거 결과를 확인한다.
#[test]
#[ignore = "TRACEWAVE_S11_TERMINALS에 436의 두 포트 방향·극성과 지원 진단 사본이 필요합니다."]
fn polarity_and_direction_keep_separate_revision_checks_and_historical_samples() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut project = recording(folder.path(), "교환-검수/급전-여기-방향과-극성/두 포트",
        "0fe2e5fd94faea790e43d089df9c72fc31cde0b6208f2b05a740dfbe6ec878a9")?;
    let initial = project.head();
    assert_eq!(initial.to_string(), START);
    let old = project.read_revision(initial)?;
    let run = Uuid::parse_str("12e00b22-78e8-4b0b-ac1d-feca91953c47").unwrap();
    let samples = project.solver_samples(run)?;
    assert_eq!(samples["samples"].as_array().unwrap().len(), 101);
    let network = project.root.join(format!("runs/{run}/network.json"));
    assert_eq!(sha256(&fs::read(&network)?), "3954c2d8716c2a133b9ffa06593ee467bc16af47a6fc35d0d7b28e8df43b8486");
    let before = check(&project, &["direction", "polarity"])?;
    let polarity = json!({"polarity":"1"});
    let direction = json!({"direction.0":"0", "direction.1":"0", "direction.2":"1"});
    let first = Uuid::parse_str("7a30e730-5b30-4c0c-bb9b-540c2faf3f92").unwrap();
    let last = Uuid::parse_str("d0899aa4-dd78-49d6-8796-0f9750b4aca1").unwrap();
    let middle = project.apply_desktop_port_properties(initial, TWO, first, &polarity)?.new_revision;
    assert!(project.desktop_check_saved_port_input(initial, TWO).is_err());
    assert!(project.desktop_check_saved_port_input(middle, TWO).is_err());
    project.save(middle)?;
    let previous = check(&project, &["direction"])?;
    let mut ports = old["ports"].clone();
    ports[1]["polarity"] = json!(1);
    assert_eq!(project.read_revision(middle)?["ports"], ports);
    let end = project.apply_desktop_port_properties(middle, TWO, last, &direction)?.new_revision;
    project.save(end)?;
    check(&project, &[])?;
    assert_eq!(before["revision_id"], json!(initial));
    assert_eq!(previous["revision_id"], json!(middle));
    assert!(project.desktop_check_saved_port_input(middle, TWO).is_err());
    ports[1]["direction"] = json!([0.0, 0.0, 1.0]);
    assert_eq!(project.read_revision(end)?["ports"], ports);
    assert_eq!(project.read_revision(initial)?, old);
    assert_eq!(project.solver_samples(run)?, samples);
    assert_eq!(sha256(&fs::read(network)?), "3954c2d8716c2a133b9ffa06593ee467bc16af47a6fc35d0d7b28e8df43b8486");

    let mut approved = recording(folder.path(), "교환-검수/급전-여기-지원-진단/두 포트",
        "a28955747a1dcc89bbfa44272f3804910cad5faf81a61f626da6da330a3b4a5e")?;
    let state = fs::read(approved.root.join("state.json"))?;
    let replay = approved.apply_desktop_port_properties(initial, TWO, first, &polarity)?;
    assert_eq!(replay.new_revision.to_string(), MIDDLE);
    let done = approved.apply_desktop_port_properties(replay.new_revision, TWO, last, &direction)?;
    assert_eq!(done.new_revision.to_string(), END);
    assert_eq!(done.new_revision, approved.saved_revision());
    assert_eq!(approved.read_revision(done.new_revision)?["ports"], ports);
    check(&approved, &[])?;
    assert_eq!(fs::read(approved.root.join("state.json"))?, state);
    Ok(())
}
