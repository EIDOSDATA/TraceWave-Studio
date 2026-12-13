//! @brief 시안 29의 회로 정의와 고정 S11 결합을 GPUI가 사용하는 코어 계약으로 검증한다.

use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}};
use tracewave_core::{Error, PinnedResultQuery, Project, Result, SelectedNetworkFile, canonical_bytes};
use uuid::Uuid;

/// @brief 독립 시험에서 생성한 원본과 프로젝트만 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// @brief 정규 자료의 내용 해시와 구별되는 실제 파일의 SHA-256 및 길이를 기록한다.
fn artifact(root: &Path, name: &str, bytes: &[u8]) -> Result<Value>
{
    let uri = format!("projects/정합망/network/부하/{name}");
    let path = root.join(&uri);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, bytes)?;
    let file = SelectedNetworkFile::open(path)?;
    let (size, digest) = file.source();
    Ok(json!({"uri":uri, "bytes":size, "sha256":digest}))
}

/// @brief 과거 S11 항목에 합성 원문과 파·전류·시간 규약을 명시한 정규 복소 표를 연결한다.
fn fixed_load() -> Result<(Folder, Project, Value)>
{
    let root = std::env::temp_dir().join(format!("tracewave-matching-{}", Uuid::new_v4()));
    fs::create_dir(&root)?;
    let folder = Folder(root);
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json"))?;
    let entry = &mut document["extensions"]["rfad.network-library"]["datasets"][0];
    entry["raw"] = artifact(&folder.0, "source.bin", b"# GHz S RI R 50\n1 0 0\n2 0 0.5\n")?;
    let data = json!({
        "schema":"rfad.network-data/0.1", "parameter_kind":"S", "unit":"1",
        "port_ids":[Uuid::from_u128(31)], "port_names":["급전"], "reference_planes":["부하 접점"],
        "port_modes":["single_ended"], "current_orientation":["into_dut"],
        "wave_definition":"power", "phasor_convention":"exp(+j*omega*t)",
        "frequency_hz":[1e9, 2e9], "z0_ohm":[[[50.0, 0.0]], [[50.0, 0.0]]],
        "values_ri":[[[[0.0, 0.0]]], [[[0.0, 0.5]]]], "valid_mask":[[[true]], [[true]]],
        "sample_status":[[["valid"]], [["valid"]]], "sample_origin":["imported", "imported"],
        "conditions":null, "source_refs":["고정 S11 표"], "provenance":{"source_sha256":entry["raw"]["sha256"]}
    });
    entry["dataset"] = artifact(&folder.0, "dataset.json", &canonical_bytes(&data)?)?;
    entry["normalized_hdf5"] = Value::Null;
    let id = entry["id"].clone();
    let path = folder.0.join("정합망");
    let project = Project::create(&path, &document)?;
    fs::rename(folder.0.join("projects"), path.join("projects"))?;
    let source = json!({"kind":"network", "dataset_id":id, "revision_id":project.head(), "snapshot_id":null});
    Ok((folder, project, source))
}

/// @brief 사용자가 입력한 표시 단위와 회로·소자·저항값의 출처를 따로 지정한다.
fn series_resistor(revision: Uuid) -> Value
{
    json!({"expected_revision":revision, "operation":"circuit_save", "parameters":{
        "name":"직렬 저항", "definition":{
            "schema":"rfad.ideal-rlc/0.1", "name":"외부 회로", "em_scope":"outside_em",
            "input_reference_plane":"회로 입력", "load_reference_plane":"부하 접점",
            "source_refs":["설계도"], "assumptions":["이상 저항"],
            "elements":[{
                "id":Uuid::from_u128(32), "kind":"R", "name":"R1", "connection":"series",
                "state":"connected", "source_refs":["부품표"],
                "value":{"text":"0.05", "unit":"kohm", "source_refs":["사용자 입력"]}
            }]
        }
    }})
}

/// @brief 같은 원본과 회로를 지정하며 결과는 별개 자료로 등록한다.
fn coupling(revision: Uuid, source: &Value, circuit: &Value) -> Value
{
    json!({"expected_revision":revision, "operation":"circuit_apply", "parameters":{
        "name":"직렬 결합 S11", "dataset_id":source["dataset_id"], "circuit_id":circuit["circuit_id"]
    }})
}

/// @brief 화면에서 읽는 고정 S11의 두 주파수 표본을 돌려준다.
fn samples(project: &Project, source: &Value, pin: &Value) -> Result<Value>
{
    let query = PinnedResultQuery::Page {channel:[0, 0], offset:0, limit:8};
    let mut result = project.read_pinned_result(source, pin, query)?;
    Ok(result["page"]["samples"].take())
}

/// @brief 50 Ω 직렬 저항을 더한 뒤의 반사계수와 첫 표본의 전력 수지를 독립 계산값과 대조한다.
fn check_coupled(project: &Project, result: &Value, review: &Value, load_pin: &Value) -> Result<()>
{
    let detail = project.describe_result(result)?;
    let pin = &detail["pin"];
    assert_ne!(pin["dataset_sha256"], load_pin["dataset_sha256"]);
    assert_eq!(detail["descriptor"]["reference_planes"], json!(["회로 입력"]));
    let basis = project.desktop_matching_conditions(result, pin)?;
    assert_eq!(basis, review["matching_conditions"]);
    assert_eq!(basis["source_hash"], load_pin["dataset_sha256"]);
    assert_eq!(basis["load_reference_plane"], "부하 접점");
    assert_eq!(basis["input_reference_plane"], "회로 입력");
    let rows = samples(project, result, pin)?;
    assert_eq!(rows, review["page"]["samples"]);
    let near = |value: &Value, expected: f64| {
        assert!((value.as_f64().unwrap() - expected).abs() < 1e-12, "{value} != {expected}");
    };
    near(&rows[0]["real"], 1.0 / 3.0);
    near(&rows[0]["imag"], 0.0);
    near(&rows[1]["real"], 11.0 / 37.0);
    near(&rows[1]["imag"], 8.0 / 37.0);
    let entry = project.pinned_network_record(result, pin)?;
    let page = project.read_pinned_network_diagnostics(result, pin, &entry["dataset"], &json!({"offset":0, "limit":8}))?;
    assert_eq!(page["diagnostics"], review["diagnostics"]);
    let power = &page["diagnostics"][0]["power_budget"];
    near(&power["after_reflected_fraction"], 1.0 / 9.0);
    near(&power["after_load_fraction"], 4.0 / 9.0);
    near(&power["ideal_circuit_loss_fraction"], 4.0 / 9.0);
    Ok(())
}

/// @brief 검토·적용을 분리하고 저장 후 두 명령을 재전송해도 과거 부하와 새 결과가 한 건씩 남는다.
#[test]
fn fixed_s11_and_circuit_survive_save_reopen_and_replay() -> Result<()>
{
    let (folder, mut project, source) = fixed_load()?;
    let initial = project.saved_revision();
    let before = project.describe_result(&source)?;
    let pin = &before["pin"];
    let original = project.pinned_network_record(&source, pin)?;
    let old = samples(&project, &source, pin)?;
    assert_eq!(old[1]["imag"], 0.5);
    assert_eq!(before["descriptor"]["reference_planes"], json!(["부하 접점"]));
    assert_eq!(before["source_refs"], json!(["고정 S11 표"]));

    let definition = series_resistor(initial);
    let preview = project.preview_network_edit(&definition)?;
    assert_eq!(preview["can_apply"], true, "{}", preview["issues"]);
    let digest = preview["review_hash"].as_str().unwrap();
    let define = Uuid::new_v4();
    assert_eq!(project.head(), initial);
    let circuit = project.apply_circuit_definition_review(&definition, digest, define)?;
    let defined = project.head();
    assert_eq!(circuit["revision_id"], json!(defined));
    assert_ne!(defined, initial);
    let library = project.network_library(defined)?;
    let record = &library["circuits"][0];
    assert_eq!(record["id"], circuit["circuit_id"]);
    assert_eq!(record["display"], preview["circuit_display"]);
    assert_eq!(record["definition"]["source_refs"], json!(["설계도"]));
    let resistor = &record["definition"]["elements"][0];
    assert_eq!(resistor["source_refs"], json!(["부품표"]));
    assert_eq!(resistor["value"]["source_refs"], json!(["사용자 입력"]));
    assert_eq!(resistor["value"]["value_si"], 50.0);
    assert_eq!(resistor["value"]["display_unit"], "kohm");

    let input = coupling(defined, &source, &circuit);
    let review = project.preview_network_edit(&input)?;
    assert_eq!(review["can_apply"], true, "{}", review["issues"]);
    let hash = review["review_hash"].as_str().unwrap();
    let apply = Uuid::new_v4();
    assert_eq!(project.network_library(defined)?, library);
    let result = project.apply_circuit_application_review(&input, hash, apply)?;
    let published = project.head();
    assert_ne!(published, defined);
    assert_eq!(result["revision_id"], json!(published));
    assert_ne!(result["dataset_id"], source["dataset_id"]);
    assert_eq!(project.saved_revision(), initial);
    project.save(published)?;
    drop(project);

    let mut project = Project::open(&folder.0.join("정합망"))?;
    assert_eq!(project.apply_circuit_definition_review(&definition, digest, define)?, circuit);
    assert_eq!(project.apply_circuit_application_review(&input, hash, apply)?, result);
    let mut renamed = input.clone();
    renamed["parameters"]["name"] = json!("다른 결합 요청");
    let conflict = project.apply_circuit_application_review(&renamed, hash, apply);
    assert!(matches!(conflict, Err(Error::IdempotencyConflict(_))));
    assert_eq!(project.head(), published);
    assert_eq!(project.saved_revision(), published);
    assert_eq!(project.history_status().undo_count, 2);
    let saved = project.network_library(published)?;
    assert_eq!(saved["circuits"], library["circuits"]);
    let datasets = saved["datasets"].as_array().unwrap();
    assert_eq!(datasets.len(), 2);
    assert!(datasets.contains(&original));
    let coupled = datasets.iter().find(|row| row["id"] == result["dataset_id"]).unwrap();
    assert_eq!(coupled["inputs"], json!([source["dataset_id"]]));
    assert_eq!(coupled["circuit_id"], circuit["circuit_id"]);
    assert_eq!(coupled["created_revision"], json!(defined));
    assert_eq!(project.describe_result(&source)?["pin"], *pin);
    assert_eq!(samples(&project, &source, pin)?, old);
    check_coupled(&project, &result, &review, pin)
}

/// @brief 검토 후 저항값이나 부하 원문을 바꿔도 기존 해시로는 개정과 결과를 추가할 수 없다.
#[test]
fn changed_resistance_and_replaced_source_block_publication() -> Result<()>
{
    let (folder, mut project, source) = fixed_load()?;
    let saved = project.saved_revision();
    let definition = series_resistor(saved);
    let review = project.preview_network_edit(&definition)?;
    let digest = review["review_hash"].as_str().unwrap();
    let mut changed = definition.clone();
    changed["parameters"]["definition"]["elements"][0]["value"]["text"] = json!("0.075");
    let rejected = project.apply_circuit_definition_review(&changed, digest, Uuid::new_v4());
    assert!(matches!(rejected, Err(Error::Conflict(_))));
    assert_eq!(project.head(), saved);
    let circuit = project.apply_circuit_definition_review(&definition, digest, Uuid::new_v4())?;
    let defined = project.head();
    let library = project.network_library(defined)?;
    let input = coupling(defined, &source, &circuit);
    let preview = project.preview_network_edit(&input)?;
    let hash = preview["review_hash"].as_str().unwrap();
    let raw = library["datasets"][0]["raw"]["uri"].as_str().unwrap();
    fs::write(folder.0.join("정합망").join(raw), b"# GHz S RI R 50\n1 0 0\n2 0 0.4\n")?;
    let blocked = project.preview_network_edit(&input)?;
    assert_eq!(blocked["can_apply"], false);
    assert_eq!(blocked["issues"][0]["code"], "E_HASH");
    assert!(blocked["review_hash"].is_null());
    let rejected = project.apply_circuit_application_review(&input, hash, Uuid::new_v4());
    assert!(matches!(rejected, Err(Error::Conflict(_))));
    assert_eq!(project.saved_revision(), saved);
    assert_eq!(project.network_library(defined)?, library);
    assert_eq!(project.history_status().undo_count, 1);
    Ok(())
}
