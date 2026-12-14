//! @brief 복원 직후의 색인과 원문 배치를 합성하고 실제로 첨부를 재접수해 조회한다.

use super::*;
use crate::canonical_bytes;

/// @brief 첨부 등록 맵이 비어 있는 복원 사본에서 첫 재접수로 생성된 응답을 보존 기록과 대조한다.
#[test]
fn restored_record_proves_reregistration_without_a_new_descriptor() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let original = temp.path().join("원래 폴더");
    let (project, _, response) = create(&original)?;
    let id = receipt_id(&response)?;
    let descriptor = &project.state.measurement_attachments[&id];
    let owner = project.api_path()?;
    let record_id = Uuid::new_v4();
    let record = json!({
        "schema":"rfad.measurement-record/0.1", "id":record_id, "name":"복원 시료", "data_class":"synthetic_fixture",
        "data_anchor":{}, "previous_record_id":null, "created_at_utc":"2026-01-01T00:00:00Z",
        "author":"시험", "reason":"재접수 대조", "source_refs":[], "uncertainty":null, "external_processing":null,
        "attachments":[descriptor], "extra":{}, "specimen":null, "acquisition":null, "calibration":null,
        "fixture":null, "environment":null,
    });
    let raw = canonical_bytes(&json!({
        "schema":"rfad.measurement-document/0.1", "record":record, "input":{}, "execution":null,
    }))?;
    let uri = format!("{owner}/measurement/{record_id}/record.json");
    let artifact = json!({"uri":uri, "bytes":raw.len(), "sha256":sha256(&raw)});
    let mut document = project.read_revision(project.head())?;
    let revision = Uuid::new_v4();
    document["revision_id"] = json!(revision);
    document["extensions"]["rfad.measurement"] = json!({
        "schema":"rfad.measurement-registry/0.1", "alignments":[], "comparisons":[],
        "records":[{"id":record_id, "name":"복원 시료", "previous_record_id":null, "artifact":artifact}],
    });
    let document_bytes = canonical_bytes(&document)?;
    let reference = json!({"uri":format!("{owner}/revisions/{revision}/project.json"),
        "bytes":document_bytes.len(), "sha256":sha256(&document_bytes)});
    let index = json!({
        "schema":"rfad.project-archive/0.1",
        "project":{"path":owner, "current":reference, "saved":reference, "revisions":{(revision.to_string()):reference},
            "history":{"undo":[], "redo":[], "head_revision":revision}},
        "commands":{(Uuid::new_v4().to_string()):{"project_id":project.id(), "new_revision":revision,
            "measurement":{"operation":"record", "record_id":record_id, "record_artifact":artifact}}},
        "snapshots":{}, "omitted":[], "unavailable_parents":[], "scope":{},
    });
    let path = temp.path().join("다른 복원 폴더");
    drop(Project::create(&path, &document)?);
    copy_project(&original.join("projects"), &path.join("projects"));
    let record_path = path.join(uri);
    fs::create_dir_all(record_path.parent().unwrap())?;
    fs::write(&record_path, &raw)?;
    fs::create_dir(path.join("archive"))?;
    fs::write(path.join("archive/restore-index.json"), canonical_bytes(&index)?)?;
    let mut restored = Project::open(&path)?;
    let source = restored.desktop_request_source();
    assert!(source.lookup_request_id(id)?["receipt"].is_null());
    let epoch = restored.issue_epoch(100)?.id;
    assert_eq!(restored.add_measurement_attachment(epoch, KEY, &input(), 101)?, response);
    assert!(restored.state.measurement_attachments.is_empty());
    let before = fs::read(path.join(STATE_FILE))?;
    let report = source.lookup_request_key(epoch, KEY)?;
    assert_eq!(report, source.lookup_request_id(id)?);
    assert_eq!(report["receipt"]["receipts"], 1);
    assert_eq!(report["receipt"]["sha256"], sha256(RAW));
    assert_eq!(fs::read(&record_path)?, raw);
    fs::write(&record_path, b"{}")?;
    assert!(matches!(source.lookup_request_id(id), Err(Error::Integrity(_))));
    assert_eq!(fs::read(path.join(STATE_FILE))?, before);
    Ok(())
}
