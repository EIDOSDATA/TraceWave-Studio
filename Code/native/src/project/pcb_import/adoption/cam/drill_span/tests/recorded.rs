//! @brief 승인 원문의 도금과 완성 치수를 확인하고 부분 관통 사본에서 전층 채택과 발행을 거절한다.

use super::*;
use crate::Project;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use std::fs;

const BOTTOM: &str = "358324a4-f1b0-5295-bb77-b21e2f73a1c5";
const TOP: &str = "6124a63f-c13c-5429-abdd-fcca316edaf0";
const THIRD: &str = "316d87f4-330e-47ce-bf6b-27c9be31dd95";
const MASK: &str = "285e8a77-b42e-5b21-9725-dec828bf19c8";

/// @brief 승인한 두 XNC 파일을 실물 바이트와 대조하고 단독 파일 수신기로 읽는다.
fn drill_records(project: &Project) -> Vec<Value>
{
    let directory = project.root.join("projects/Project/artifacts/0adf9f65-c96c-421c-9c43-cdc6c6b9133e");
    let mut records = Vec::new();
    for (name, digest) in [
        ("plated.xnc", "5ab7e697e8556008524b4546a942ff37cfec5430bc67e7cc68f2418e60fdf477"),
        ("nonplated.xnc", "678c4be0bdb806df234d73b3251b3747702ef5ec45cd3e0fa2be5330a00d4f7f"),
    ]
    {
        let bytes = fs::read(directory.join(name)).unwrap();
        assert_eq!(sha256(&bytes), digest);
        let parsed = read_xnc_package(name, &bytes, 65536).unwrap();
        records.push(parsed["records"][0].clone());
    }
    records
}

/// @brief 원문의 두 도체층에서만 PTH·NPTH 네 가공을 받아들이고 미정 공구를 추정하지 않는다.
#[test]
#[ignore = "438 시안 71의 정상 관통 및 부분 관통 승인 사본이 필요합니다."]
fn recorded_s50_drill_preserves_finished_sizes_and_rejects_a_wider_stack()
{
    let root = tempfile::tempdir().unwrap();
    let normal = open_copy("TRACEWAVE_S50_DRILL", root.path(), "Project",
        "c1b69318a95d334f7df4fe5777750c5273db87e98870a9883b2bcf593ffd4ff9");
    let partial = open_copy("TRACEWAVE_S50_DRILL_PARTIAL", root.path(), "Rust",
        "04bb41f4eb451b5389b95edcb91be555688ba30594ff29c19d40bc5b7f8c2aba");
    let state = fs::read(normal.root.join("state.json")).unwrap();
    let partial_state = fs::read(partial.root.join("state.json")).unwrap();
    let revision = normal.saved_revision();
    assert_eq!(revision.to_string(), "7a686e03-376d-43e0-8087-bbfad599eec3");
    assert_eq!(partial.saved_revision(), revision);
    let snapshot = json!({"snapshot_id":"cc37c176-d687-44aa-9491-ad9a332b05ee",
        "content_hash":"64be2a1bc54dfa359a24967a82faf983ce1cc0839aaebf8966c0d85e3c469faf"});
    let options = json!({"layer_ids":[BOTTOM, TOP, MASK]});
    let review = normal.preview_output_pcb(&snapshot, "gerber_job", &options, None).unwrap();
    assert_eq!(review["can_build"], true);
    let original = review["desktop_cam"]["drills"].as_array().unwrap();
    assert_eq!(original.len(), 4);
    assert!(original.iter().all(|row| row["span"]["through"] == true));
    let via = original.iter().find(|row| row["kind"] == "via").unwrap();
    assert_eq!(via["span"]["start"]["number"], 2);
    assert_eq!(via["span"]["end"]["number"], 1);
    assert_eq!(via["output"]["path"]["center_mm"], json!([12.0, 20.0]));
    let slot = original.iter().find(|row| row["kind"] == "capsule").unwrap();
    assert_eq!(slot["output"]["path"]["start_mm"], json!([44.696891, 19.825]));
    assert_eq!(slot["output"]["path"]["end_mm"], json!([45.303109, 20.175]));
    let records = drill_records(&normal);
    let mut destination = normal.read_revision(revision).unwrap();
    destination["pcb"]["holes"] = json!([]);
    let adopted = adopt(&destination, &records).unwrap();
    let holes = adopted["pcb"]["holes"].as_array().unwrap();
    assert_eq!(holes.len(), 4);
    for row in original
    {
        let id = row["id"].as_str().unwrap();
        let hole = holes.iter().find(|hole|
        {
            hole["origin"]["source_object_id"].as_str().unwrap().ends_with(&format!(":TraceWaveId:{id}"))
        }).unwrap();
        let file = if row["plating"] == "plated"
        {
            "plated.xnc"
        }
        else
        {
            "nonplated.xnc"
        };
        assert_eq!(row["output"]["file"], file);
        assert_eq!(hole["plating"]["state"], row["plating"]);
        assert_eq!(hole["span"]["kind"], "through_base_stackup");
        assert_eq!(hole["tool_diameter"]["status"], "missing");
        assert_eq!(hole["plating"]["thickness"]["status"], "missing");
        let shape = &hole["shape"];
        let width = if row["kind"] == "capsule"
        {
            assert!((row["tool_diameter_mm"].as_f64().unwrap() - 0.46).abs() < 1e-12);
            assert!((row["plating_thickness_mm"].as_f64().unwrap() - 0.03).abs() < 1e-12);
            assert!((shape["finished_length"]["value_si"].as_f64().unwrap() * 1000.0 - 1.1).abs() < 1.5e-6);
            &shape["finished_width"]
        }
        else
        {
            &shape["diameter"]
        };
        let finished = width["value_si"].as_f64().unwrap() * 1000.0;
        assert!((finished - row["output"]["finished_width_mm"].as_f64().unwrap()).abs() < 1e-12);
    }
    let partial_snapshot = json!({"snapshot_id":"0e783824-6bff-45d7-90fc-7ba4f27ae4df",
        "content_hash":"3fa13257e6b0bc7fdd19bed24bdf02d62c4636280fc9e6a9cd66866ebc2b24e2"});
    let layers = json!({"layer_ids":[BOTTOM, TOP, THIRD, MASK]});
    let blocked = partial.preview_output_pcb(&partial_snapshot, "gerber_job", &layers, None).unwrap();
    assert_eq!(blocked["can_build"], false);
    assert_eq!(blocked["issues"][0]["code"], "E_UNSUPPORTED");
    assert!(blocked["issues"][0]["message_ko"].as_str().unwrap().contains("부분 관통"));
    let rows = blocked["desktop_cam"]["drills"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| row["output"].is_null()));
    let via = rows.iter().find(|row| row["kind"] == "via").unwrap();
    assert_eq!(via["span"]["through"], false);
    assert_eq!(via["span"]["start"]["number"], 3);
    assert_eq!(via["span"]["end"]["number"], 2);
    assert_eq!(via["span"]["conductor_count"], 3);
    assert_eq!(rows.iter().filter(|row| row["span"]["through"] == true).count(), 3);
    let target = partial.read_revision(revision).unwrap();
    assert!(matches!(adopt(&target, &records), Err(Error::Unsupported(_))));
    assert_eq!(fs::read(normal.root.join("state.json")).unwrap(), state);
    assert_eq!(fs::read(partial.root.join("state.json")).unwrap(), partial_state);
}
