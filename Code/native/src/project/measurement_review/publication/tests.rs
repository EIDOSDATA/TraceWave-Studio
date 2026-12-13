//! @brief 측정 원문·기록의 동시 등록에서 실패 시 새 파일 회수와 같은 키의 재시도를 검증한다.

use super::*;

mod recorded;
mod selected_files;

/// @brief 쓰기 잠금 이외의 모든 파일을 대조해 게시되지 않은 개정이나 임시 파일도 찾는다.
fn files(directory: &Path) -> Result<BTreeMap<PathBuf, String>>
{
    let mut entries = BTreeMap::new();
    for item in fs::read_dir(directory)?
    {
        let item = item?;
        if item.file_type()?.is_dir()
        {
            entries.extend(files(&item.path())?);
        }
        else if item.file_name() != ".write.lock"
        {
            entries.insert(item.path(), sha256(&fs::read(item.path())?));
        }
    }
    Ok(entries)
}

/// @brief 436에서 확인한 합성 시료와 명시 입력을 갖는 최초 등록 초안을 만든다.
fn draft(revision: Uuid) -> Value
{
    json!({
        "expected_revision":revision, "draft_time_utc":"2026-12-06T18:34:41+00:00", "operation":"import_record",
        "parameters":{
            "name":"CSV 시료와 원문 동시 등록", "reason":"직접 고친 복소 열 검수",
            "changes":{"quantities":{}, "values":{"data_class":"synthetic_fixture",
                "specimen.identifier":{"evidence":"declared", "source_refs":[], "value":"가져오기 검수 시료"}}}
        }
    })
}

/// @brief 마지막 상태 교체만 막아 새 파일과 개정이 회수되고 기존 원문으로 같은 명령을 재시도할 수 있음을 확인한다.
#[test]
fn failed_state_publish_keeps_existing_source_and_allows_one_retry() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let root = folder.path().join("임시 프로젝트");
    let initial = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json"))?;
    let mut project = Project::create(&root, &initial)?;
    let expected = project.head();
    let mut input = draft(expected);
    input["parameters"]["name"] = json!("Touchstone 원문과 기록");
    let path = folder.path().join("합성 시료.s1p");
    let bytes = b"# GHz S RI R 50\r\n1 0.25 0.125\r\n2 0.5 -0.125\r\n";
    fs::write(&path, bytes)?;
    let file = SelectedNetworkFile::open(path.clone())?;
    let format = NetworkFileFormat::Touchstone;
    let preview = project.preview_selected_measurement_import(&file, format, &input)?;
    assert_eq!(preview["can_apply"], true, "{preview}");
    let hash = preview["review_hash"].as_str().unwrap();
    let uri = preview["record"]["data_anchor"]["raw"]["uri"].as_str().unwrap();
    project.seal_project_source(uri, bytes)?;
    let before = files(&root)?;
    let command = Uuid::new_v4();
    let state = root.join(STATE_FILE);
    let previous = folder.path().join("직전 상태.json");
    fs::rename(&state, &previous)?;
    fs::create_dir(&state)?;
    let result = project.apply_selected_measurement_import(&file, format, &input, hash, command);
    fs::remove_dir(&state)?;
    fs::rename(previous, &state)?;
    assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
    assert_eq!(files(&root)?, before);
    assert_eq!(project.head(), expected);
    assert_eq!(project.saved_revision(), expected);
    assert_eq!(project.edit_receipts().count(), 0);
    assert_eq!(fs::read(&path)?, bytes);
    drop(project);

    let mut project = Project::open(&root)?;
    let record = project.apply_selected_measurement_import(&file, format, &input, hash, command)?;
    assert_eq!(record["id"], preview["record_id"]);
    let current = project.read_revision(project.head())?;
    assert_eq!(current["extensions"][REGISTRY]["records"][0]["id"], record["id"]);
    let datasets = current["extensions"][NETWORK_LIBRARY]["datasets"].as_array().unwrap();
    assert!(datasets.iter().any(|row| row["id"] == preview["dataset_id"]));
    assert_eq!(project.edit_receipts().count(), 1);
    assert_eq!(project.saved_revision(), expected);
    assert_eq!(files(&root)?.len(), before.len() + 5);
    assert_eq!(fs::read(&path)?, bytes);
    Ok(())
}

/// @brief 두 번째 파일을 다른 작성자가 먼저 만들면 첫 파일만 회수하고 상태 교체를 건너뛴다.
#[test]
fn late_collision_preserves_the_other_file_and_skips_state() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let root = folder.path().canonicalize()?;
    let first = root.join("source.bin");
    let other = root.join("record.json");
    fs::write(&other, b"other")?;
    let before = files(&root)?;
    let result = batch::publish(vec![(first, b"raw"), (other, b"new")], ||
    {
        panic!("충돌한 파일이 있어 상태를 게시할 수 없습니다.");
    });
    assert!(matches!(result, Err(Error::Io(_))));
    assert_eq!(files(&root)?, before);
    Ok(())
}
