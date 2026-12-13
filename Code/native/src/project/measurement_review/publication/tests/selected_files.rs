//! @brief 선택한 파일과 대응표를 재검토할 때 현재 바이트를 확인하고 게시 영수증은 독립적으로 재사용한다.

use super::*;

/// @brief 선택한 원문 또는 대응표가 바뀌면 재검토와 게시를 막고 복원 후 같은 명령 하나만 기록한다.
#[test]
fn changed_source_or_mapping_blocks_a_fresh_preview_but_not_a_saved_receipt() -> Result<()>
{
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("복소 자료와 시료");
    let initial = serde_json::from_slice(include_bytes!("../../../../../tests/fixtures/initial.json"))?;
    let mut project = Project::create(&root, &initial)?;
    let csv = temporary.path().join("합성 시료.csv");
    let mapping = temporary.path().join("대응표.json");
    fs::write(&csv, b"GHz,im,re\r\n2.8,0.125,-0.25\r\n3.4,-0.375,0.5\r\n")?;
    let seed = json!({"parameter_kind":"S","delimiter":",","port_count":1,"frequency_column":0,
        "ignored_columns":[],"frequency_unit":"GHz","header":true,"complex_format":"RI",
        "pairs":[{"row":0,"column":0,"first_column":1,"second_column":2}],"value_unit":"1","z0_ohm":[75]});
    fs::write(&mapping, serde_json::to_vec(&seed)?)?;
    let file = SelectedNetworkFile::open(csv.clone())?;
    let original = SelectedCsvColumns::open(mapping.clone())?;
    let mut revised = original.description().1.clone();
    revised["pairs"][0]["first_column"] = json!(2);
    revised["pairs"][0]["second_column"] = json!(1);
    let columns = SelectedCsvColumns::desktop_mapping(revised, Some(&original));
    let format = NetworkFileFormat::Csv(&columns);
    let draft = draft(project.head());
    let before = files(&root)?;
    let preview = project.preview_selected_measurement_import(&file, format, &draft)?;
    assert_eq!(preview["can_apply"], true, "{preview}");
    assert_eq!(preview["page"]["samples"][1]["imag"].as_f64(), Some(-0.375));
    let hash = preview["review_hash"].as_str().unwrap();
    let command = Uuid::new_v4();
    for path in [&csv, &mapping]
    {
        let original = fs::read(path)?;
        fs::write(path, [&original[..], b" "].concat())?;
        let changed = project.preview_selected_measurement_import(&file, format, &draft);
        assert!(matches!(changed, Err(Error::Conflict(_))));
        let apply = project.apply_selected_measurement_import(&file, format, &draft, hash, command);
        assert!(matches!(apply, Err(Error::Conflict(_))));
        assert_eq!(files(&root)?, before);
        fs::write(path, original)?;
        assert_eq!(project.preview_selected_measurement_import(&file, format, &draft)?["review_hash"], hash);
    }
    let record = project.apply_selected_measurement_import(&file, format, &draft, hash, command)?;
    project.save(project.head())?;
    drop(project);
    fs::remove_file(csv)?;
    fs::remove_file(mapping)?;
    let mut reopened = Project::open(&root)?;
    let saved = files(&root)?;
    assert_eq!(reopened.apply_selected_measurement_import(&file, format, &draft, hash, command)?, record);
    assert_eq!(reopened.edit_receipts().count(), 1);
    assert_eq!(json!(reopened.saved_revision()), record["revision_id"]);
    assert_eq!(files(&root)?, saved);
    Ok(())
}

/// @brief 세 포트 전체 202점 중 마지막 전송과 세 번째 교정 포트를 같은 자료의 기록으로 대조한다.
#[test]
fn three_port_review_preserves_the_last_sample_and_the_declared_plane() -> Result<()>
{
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("세 포트");
    let initial = serde_json::from_slice(include_bytes!("../../../../../tests/fixtures/initial.json"))?;
    let project = Project::create(&root, &initial)?;
    let before = files(&root)?;
    let path = temporary.path().join("합성 비대칭.s3p");
    let mut source = "# MHz S RI R 50\n".to_owned();
    for mhz in 1000..=1201
    {
        source.push_str(&format!("{mhz} 0.11 0 0.12 0 0.13 0\n0.21 0 0.22 0 0.23 0\n0.31 0 0.32 0 0.33 0\n"));
    }
    fs::write(&path, source)?;
    let mut file = SelectedNetworkFile::open(path)?;
    file.set_port_mapping(None, Some(&[None, None, Some("세 번째 자료면".to_owned())]));
    let format = NetworkFileFormat::Touchstone;
    let review = project.review_selected_network_mapping(&file, format)?;
    assert_eq!(review.preview()["can_apply"], true, "{}", review.preview());
    let last = review.page([2, 0], 201, 1)?;
    assert_eq!(last["samples"][0]["real"].as_f64(), Some(0.31));
    let id = &review.preview()["descriptor"]["port_ids"][2];
    let mut input = draft(project.head());
    let changes = &mut input["parameters"]["changes"]["values"];
    changes["calibration.port_ids"] = json!({"value":[id],"evidence":"declared","source_refs":[]});
    changes["calibration.reference_planes"] = json!({"value":[{"port_id":id,"reference_plane":"세 번째 교정면"}],
        "evidence":"declared","source_refs":[]});
    let candidate = project.preview_selected_measurement_import(&file, format, &input)?;
    assert_eq!(candidate["can_apply"], true, "{candidate}");
    assert_eq!(candidate["dataset_id"], review.preview()["record_id"]);
    assert_eq!(candidate["descriptor"], review.preview()["descriptor"]);
    assert_eq!(candidate["descriptor"]["sample_count"], 202);
    assert_eq!(candidate["descriptor"]["reference_planes"][2], "세 번째 자료면");
    assert_eq!(candidate["page"]["samples"].as_array().unwrap().len(), 201);
    let plane = &candidate["record"]["calibration"]["reference_planes"]["value"][0];
    assert_eq!(&plane["port_id"], id);
    assert_eq!(plane["reference_plane"], "세 번째 교정면");
    assert_eq!(files(&root)?, before);
    Ok(())
}
