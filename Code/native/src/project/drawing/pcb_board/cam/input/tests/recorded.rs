//! @brief 438의 전체 Job과 GerbView에 넘긴 네 Gerber 파일을 게시한 원본별로 대조한다.

use super::{LIMIT, read_job_package};
use crate::Error;
use crate::project::drawing::pcb_board::cam::reader::gerber;
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

const ENVIRONMENT: &str = "TRACEWAVE_S50_GERBER";
const MANIFEST: &str = "5e1268ce994a6dcbc2c0dd8ccbacb84741182bf7d22047fd9c3c14226bf4d74a";

/// @brief 파일을 역순으로 제출해도 Job의 이름 순서에 따라 원래 층 속성을 읽어야 한다.
fn receive(files: &[(&str, Vec<u8>)]) -> crate::Result<Value>
{
    let sources = files.iter().rev().map(|(name, bytes)| (*name, bytes.as_slice())).collect::<Vec<_>>();
    read_job_package(&sources, LIMIT)
}

/// @brief 제조·외부 수신 합격을 추정하지 않고 출력 재검수와 원문 재수신을 별도로 대조한다.
#[test]
#[ignore = "438 Gerber 승인 프로젝트 사본과 GerbView 입력 폴더가 필요합니다."]
fn published_gerber_matches_the_received_layer_roles_polarities_and_counts()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(
        ENVIRONMENT, root.path(), "Project",
        "a59700dc2c986f2564052de9b03b57000044ad95c4b46b0d647b5c3cf0f68239",
    );
    let original = Uuid::parse_str("54dc60cc-4183-4eaa-865e-131b3f443c2f").unwrap();
    let before = fs::read(project.root.join("state.json")).unwrap();
    let result = project.verify_cam(Uuid::new_v4(), original, MANIFEST).unwrap();
    let report = &result["verification"];
    assert_eq!(report["status"], "passed_profile");
    assert_eq!(report["recipient_application_verified"], false);
    assert_eq!(report["manufacturing_verified"], false);
    assert_eq!(report["physics_verified"], false);
    let published = project.root.join("projects/Project/artifacts/0adf9f65-c96c-421c-9c43-cdc6c6b9133e");
    let receiver = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join("GerbView 입력");
    let mut files = Vec::new();
    for name in ["layer-01.gbr", "layer-02.gbr", "layer-03.gbr", "outline.gbr", "plated.xnc", "nonplated.xnc", "fabrication.gbrjob"]
    {
        let bytes = fs::read(receiver.join(name)).unwrap();
        assert_eq!(bytes, fs::read(published.join(name)).unwrap());
        files.push((name, bytes));
    }
    let received = receive(&files).unwrap();
    let records = received["records"].as_array().unwrap();
    assert_eq!(records.len(), 7);
    assert_eq!(records[0]["path"], "fabrication.gbrjob");
    let expected = [
        ("layer-01.gbr", "Copper,L2,Bot", "Positive", 6),
        ("layer-02.gbr", "Copper,L1,Top", "Positive", 9),
        ("layer-03.gbr", "Soldermask,Top", "Negative", 4),
        ("outline.gbr", "Profile,NP", "Positive", 4),
    ];
    for (index, (name, function, polarity, count)) in expected.into_iter().enumerate()
    {
        let entry = &records[0]["data"]["job"]["FilesAttributes"][index];
        assert_eq!(entry["Path"], name);
        assert_eq!(entry["FileFunction"], function);
        assert_eq!(entry["FilePolarity"], polarity);
        let image = &report["reader"]["images"][index];
        assert_eq!(image["path"], name);
        assert_eq!(image["function"], function);
        assert_eq!(image["polarity"], polarity);
        assert_eq!(image["objects"], json!(count));
        assert_eq!(records[index + 1]["path"], name);
        let data = &records[index + 1]["data"];
        let tags = &data["file_attributes"];
        assert_eq!(tags[".FileFunction"], json!(function.split(',').collect::<Vec<_>>()));
        assert_eq!(tags[".FilePolarity"], json!([polarity]));
        let source = gerber(&files[index].1).unwrap();
        let original_ids = source.objects.iter().map(|row| row.id.as_str()).collect::<BTreeSet<_>>();
        let objects = data["objects"].as_array().unwrap();
        let received_ids = objects.iter().map(|row| row["attributes"]["TraceWaveId"][0].as_str().unwrap())
            .collect::<BTreeSet<_>>();
        assert_eq!(received_ids, original_ids);
        assert_eq!(received_ids.len(), count);
        if name == "outline.gbr"
        {
            assert_eq!(objects.len(), 17);
        }
    }

    check_drill_members(records, &files);
    let mask = std::str::from_utf8(&files[2].1).unwrap();
    let ambiguous = mask.replacen("%TF.FilePolarity,Negative*%",
        "%TF.FilePolarity,Positive*%\n%TF.FilePolarity,Negative*%", 1);
    files[2].1 = ambiguous.into_bytes();
    assert!(matches!(receive(&files), Err(Error::Conflict(_))));
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}

/// @brief 보존 Job의 XNC 둘을 전용 판독기로 따로 읽고 같은 형상·속성인지 확인한다.
fn check_drill_members(records: &[Value], files: &[(&str, Vec<u8>)])
{
    for (index, name, role, count) in [(4, "plated.xnc", "plated", 3), (5, "nonplated.xnc", "unplated", 1)]
    {
        let (path, bytes) = &files[index];
        assert_eq!(*path, name);
        assert!(bytes.starts_with(b"M48"));
        let separate = super::read_xnc_package(name, bytes, LIMIT).unwrap();
        assert_eq!(records[index + 1], separate["records"][0]);
        let entry = &records[0]["data"]["job"]["FilesAttributes"][index];
        assert_eq!(entry["Path"], name);
        assert_eq!(entry["FilePolarity"], "Positive");
        let drill = &records[index + 1]["data"];
        assert_eq!(drill["schema"], "rfad.xnc-read/0.1");
        assert_eq!(drill["plating"], role);
        assert_eq!(drill["unit"], "mm");
        assert!(drill["file_attributes"].get(".FilePolarity").is_none());
        let holes = drill["holes"].as_array().unwrap();
        assert_eq!(holes.len(), count);
        assert!(holes.iter().all(|hole| hole["tool_diameter_mm"].is_null()));
    }
    let slot = &records[5]["data"]["holes"][1];
    assert_eq!(slot["kind"], "slot");
    assert_eq!(slot["finished_width_mm"], 0.4);
    assert_eq!(slot["start_mm"], json!([44.696891, 19.825]));
    assert_eq!(slot["end_mm"], json!([45.303109, 20.175]));
}
