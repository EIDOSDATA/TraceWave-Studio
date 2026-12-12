//! @brief 표면층, 개구, 가공 참조 및 출력·해석 범위를 검증한다.

use super::*;

/// @brief 개구와 표면층의 수량에 원본과 변경 사유를 구별할 고정 출처를 남긴다.
fn surface_length(mm: f64) -> Value
{
    json!({
        "dimension": "length",
        "display_unit": "mm",
        "status": "user_entered",
        "value_si": mm * 0.001,
        "source_refs": ["제조 원문"],
    })
}

/// @brief 표면 두께와 첫 개구 폭은 각각 별도 매개변수에 연결하고 둘째 개구의 Y는 미정으로 둔다.
fn surface_source(id: Uuid) -> Value
{
    let mut source = initial();
    let thickness = Uuid::from_u128(1701);
    let width = Uuid::from_u128(1702);
    for (key, name, mm) in [(thickness, "공급처 두께", 0.015), (width, "급전 개구 폭", 3.0)]
    {
        source["parameters"][key.to_string()] = json!({
            "id": key, "name": name, "quantity": surface_length(mm),
        });
    }
    let missing = source["stackup"][0]["z_min"].clone();
    source["extensions"][physical_setup::KEY] = json!({
        "schema": physical_setup::PROFILE,
        "stack": null,
        "active_scenario_id": null,
        "parts": [],
        "scenarios": [],
        "surfaces": [{
            "id": id, "name": "상면 원본", "kind": "solder_mask", "side": "top", "coverage": "board",
            "visible": true, "include_in_export": false, "include_in_em": false, "material_id": null,
            "offset": surface_length(0.0), "thickness": {"parameter_id": thickness},
            "x": missing, "y": missing, "width": missing, "height": missing,
            "openings": [
                {"x": surface_length(1.0), "y": surface_length(2.0), "width": {"parameter_id": width}, "height": surface_length(4.0)},
                {"x": surface_length(8.0), "y": missing, "width": surface_length(2.0), "height": surface_length(3.0)}
            ],
            "source_refs": ["표면층 원문"]
        }]
    });
    source
}

/// @brief 선택한 표면층의 지정 필드만 수정하는 데스크톱 명령을 구성한다.
fn surface_edit(record: Option<Uuid>, changes: Value) -> Value
{
    json!({
        "section": "surface",
        "record_id": record,
        "operation": "set",
        "changes": changes,
        "reason": "표면층 검토",
    })
}

/// @brief 배열 순서가 바뀌어도 편집 필드의 공개 키로 값을 확인한다.
fn surface_value<'a>(view: &'a Value, key: &str) -> &'a Value
{
    let field = view["fields"].as_array().unwrap().iter().find(|field| field["key"] == key).unwrap();
    &field["value"]
}

/// @brief 임시 후보와 게시한 표면층을 분리하고 저장·재전송·삭제·실행 취소로 원본을 대조한다.
#[test]
fn surface_creation_replays_after_save_and_removal_can_be_undone()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("하면 본드플라이");
    let mut source = initial();
    source["stackup"][0]["z_min"] = surface_length(0.0);
    source["stackup"][0]["thickness"] = surface_length(0.035);
    let material = Uuid::from_u128(1801);
    source["materials"] = json!([{
        "id": material, "name": "본드플라이 시험 재료", "source_refs": ["재료 원문"]
    }]);
    let mut project = Project::create(&path, &source).unwrap();
    let revision = project.head();
    let command = Uuid::new_v4();
    let edit = surface_edit(None, json!({
        "name": "하면 접착층", "kind": "bondply", "side": "bottom", "material_id": material,
        "thickness": "0.015", "supply_thickness": "0.02", "offset": "0.005",
        "coverage": "rectangle", "x": "0", "y": "1", "width": "30", "height": "20",
        "openings": "1 2 3 4\n8 - 2 3", "include_in_export": true
    }));
    let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
    assert_eq!(preview["exists"], true);
    assert!(preview["record_id"].is_string());
    assert_eq!(preview["records"]["surface"][0]["id"], preview["record_id"]);
    assert_eq!(surface_value(&preview, "material_id"), &json!(material));
    assert_eq!(surface_value(&preview, "openings"), "1 2 3 4\n8 - 2 3");
    assert_eq!(surface_value(&preview, "supply_thickness"), "0.02");
    let interval = &preview["stack_review"]["surfaces"][0]["interval_si"];
    assert!((interval[0].as_f64().unwrap() + 0.000020).abs() < 1e-15);
    assert!((interval[1].as_f64().unwrap() + 0.000005).abs() < 1e-15);
    assert_eq!(project.read_revision(revision).unwrap(), source);
    assert_eq!(project.head(), revision);
    assert!(project.state.receipts.is_empty());
    assert!(project.state.epoch.is_none());

    let receipt = project.apply_desktop_physical_setup(revision, command, &edit).unwrap();
    assert_eq!(receipt.changed_ids.len(), 1);
    let id = receipt.changed_ids[0];
    let applied = receipt.new_revision;
    assert_eq!(project.saved_revision(), revision);
    let selected = project.desktop_physical_setup(applied, "surface", Some(id), false).unwrap();
    assert_eq!(selected["record_id"], json!(id));
    assert_eq!(selected["fields"], preview["fields"]);
    assert_eq!(selected["source_refs"], preview["source_refs"]);
    assert!(project.preview_desktop_physical_setup(revision, &edit).is_err());
    let stored = project.read_revision(applied).unwrap();
    let row = &stored["extensions"][physical_setup::KEY]["surfaces"][0];
    assert_eq!(row["openings"][1]["y"]["status"], "missing");
    assert_eq!(row["openings"][1]["y"]["value_si"], Value::Null);
    assert_eq!(row["openings"][0]["x"]["source_refs"], json!(["사용자 변경 사유: 표면층 검토"]));
    assert_eq!(stored["materials"], source["materials"]);
    assert_eq!(stored["extensions"]["rfad.network-library"], source["extensions"]["rfad.network-library"]);
    project.save(applied).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_physical_setup(revision, command, &edit).unwrap(), receipt);
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.desktop_physical_setup(applied, "surface", Some(id), false).unwrap(), selected);
    let mut remove = surface_edit(Some(id), json!({}));
    remove["operation"] = json!("remove");
    let preview = project.preview_desktop_physical_setup(applied, &remove).unwrap();
    assert_eq!(preview["exists"], false);
    assert_eq!(preview["record_id"], Value::Null);
    assert_eq!(preview["records"]["surface"], json!([]));
    assert_eq!(project.head(), applied);
    let removed = project.apply_desktop_physical_setup(applied, Uuid::new_v4(), &remove).unwrap();
    assert_eq!(removed.changed_ids, vec![id]);
    assert_eq!(project.saved_revision(), applied);
    assert!(project.desktop_physical_setup(removed.new_revision, "surface", Some(id), false).is_err());
    let undo = project.undo(&history_request(removed.new_revision)).unwrap();
    assert_eq!(project.read_revision(undo.new_revision).unwrap()["extensions"], stored["extensions"]);
    let redo = project.redo(&history_request(undo.new_revision)).unwrap();
    assert_eq!(project.read_revision(redo.new_revision).unwrap()["extensions"][physical_setup::KEY]["surfaces"], json!([]));
    assert_eq!(project.read_revision(applied).unwrap(), stored);
    assert_eq!(project.read_revision(revision).unwrap(), source);
}

/// @brief 개구 한 칸의 변경이 다른 개구와 매개변수 참조 또는 사용자 출처를 덮어쓰지 않는다.
#[test]
fn surface_edit_preserves_unchanged_opening_quantities_and_parameter_links()
{
    let folder = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(1802);
    let source = surface_source(id);
    let mut project = Project::create(&folder.path().join("개구 원문"), &source).unwrap();
    let revision = project.head();
    let edit = surface_edit(Some(id), json!({
        "name": "급전 개구 수정", "thickness": "0.015", "openings": "1 2 3 5\n8 - 2 3"
    }));
    let preview = project.preview_desktop_physical_setup(revision, &edit).unwrap();
    assert_eq!(preview["record_id"], json!(id));
    assert_eq!(surface_value(&preview, "openings"), "1 2 3 5\n8 - 2 3");
    assert_eq!(surface_value(&preview, "thickness"), "0.015");
    assert_eq!(project.read_revision(revision).unwrap(), source);
    let receipt = project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).unwrap();
    assert_eq!(receipt.changed_ids, vec![id]);
    let updated = project.read_revision(receipt.new_revision).unwrap();
    let before = &source["extensions"][physical_setup::KEY]["surfaces"][0];
    let after = &updated["extensions"][physical_setup::KEY]["surfaces"][0];
    assert_eq!(after["id"], before["id"]);
    assert_eq!(after["thickness"], before["thickness"]);
    assert_eq!(after["openings"][1], before["openings"][1]);
    for key in ["x", "y", "width"]
    {
        assert_eq!(after["openings"][0][key], before["openings"][0][key]);
    }
    let height = &after["openings"][0]["height"];
    assert_eq!(height["value_si"], 0.005);
    assert_eq!(height["source_refs"], json!(["제조 원문", "사용자 변경 사유: 표면층 검토"]));
    assert_eq!(after["source_refs"], json!(["표면층 원문", "사용자 변경 사유: 표면층 검토"]));
    assert_eq!(updated["parameters"], source["parameters"]);
    assert_eq!(updated["stackup"], source["stackup"]);
    assert_eq!(updated["geometry"], source["geometry"]);
    assert_eq!(project.read_revision(revision).unwrap(), source);
}

/// @brief 다른 설계 누락과 구분해 지정한 표면층에 대한 차단 진단만 검사한다.
fn surface_blocked(project: &Project, purpose: &str, field: &str, code: &str) -> bool
{
    let problems = project.desktop_design_problems(purpose).unwrap();
    problems["diagnostics"].as_array().unwrap().iter().any(|row|
    {
        row["code"] == code && row["details"]["field_path"] == field
    })
}

/// @brief 표시만 수정할 때의 무효화 범위 및 STEP·EM 각 소비자의 독립적인 포함 상태를 대조한다.
#[test]
fn surface_visibility_export_and_em_are_independent()
{
    let folder = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(1803);
    let mut source = surface_source(id);
    source["extensions"][physical_setup::KEY]["surfaces"][0]["kind"] = json!("ferrite");
    let mut project = Project::create(&folder.path().join("목적별 표면"), &source).unwrap();
    let revision = project.head();
    let field = format!("surface.{id}");
    let em = format!("{field}.include_in_em");
    assert!(surface_blocked(&project, "geometry", &field, "E_GEOMETRY"));
    assert!(!surface_blocked(&project, "step", &field, "E_GEOMETRY"));
    assert!(!surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));

    let hide = surface_edit(Some(id), json!({"visible": false}));
    let hidden = project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &hide).unwrap();
    assert_eq!(json!(hidden.invalidation_set), json!(["revision", "geometry"]));
    assert!(!surface_blocked(&project, "geometry", &field, "E_GEOMETRY"));
    let export = surface_edit(Some(id), json!({"include_in_export": true}));
    let exported = project.apply_desktop_physical_setup(hidden.new_revision, Uuid::new_v4(), &export).unwrap();
    assert!(exported.invalidation_set.as_ref().unwrap().iter().any(|scope| scope == "exports"));
    assert!(surface_blocked(&project, "step", &field, "E_GEOMETRY"));
    assert!(!surface_blocked(&project, "geometry", &field, "E_GEOMETRY"));
    let excluded = project.desktop_physical_setup(exported.new_revision, "surface", Some(id), false).unwrap();
    assert_eq!(excluded["em_status"][0]["reason"], "excluded_by_user");

    let enable = surface_edit(Some(id), json!({"include_in_em": true}));
    let preview = project.preview_desktop_physical_setup(exported.new_revision, &enable).unwrap();
    assert_eq!(preview["em_status"], json!([{"section":"surface", "id":id, "reason":"unsupported_in_profile"}]));
    assert!(!surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));
    let enabled = project.apply_desktop_physical_setup(exported.new_revision, Uuid::new_v4(), &enable).unwrap();
    assert!(enabled.invalidation_set.as_ref().unwrap().iter().any(|scope| scope == "physics"));
    assert!(surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));
    assert_eq!(project.saved_revision(), revision);
    project.save(enabled.new_revision).unwrap();
    let stored = project.desktop_physical_setup(enabled.new_revision, "surface", Some(id), false).unwrap();
    assert_eq!(surface_value(&stored, "visible"), &json!(false));
    assert_eq!(surface_value(&stored, "include_in_export"), &json!(true));
    assert_eq!(surface_value(&stored, "include_in_em"), &json!(true));
    assert_eq!(stored["em_status"], preview["em_status"]);
    let undone = project.undo(&history_request(enabled.new_revision)).unwrap();
    assert!(!surface_blocked(&project, "em", &em, "E_UNSUPPORTED"));
    assert!(surface_blocked(&project, "step", &field, "E_GEOMETRY"));
    assert_eq!(project.saved_revision(), enabled.new_revision);
    assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"],
        project.read_revision(exported.new_revision).unwrap()["extensions"]);
}

/// @brief 절삭과 제조 홀의 참조 각각에 대해 삭제를 거부하고 기존 ID를 유지하는 수정은 허용한다.
#[test]
fn surface_referenced_by_a_cutout_or_hole_cannot_be_removed()
{
    let folder = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(1804);
    for hole in [false, true]
    {
        let mut source = surface_source(id);
        let mut feature = json!({
            "id": Uuid::from_u128(1805),
            "frame_id": source["board"]["frame_id"],
            "shape": {"kind":"circle", "center":[surface_length(12.0), surface_length(12.0)], "diameter":surface_length(0.8)},
            "name":"기판 관통부", "origin":null, "source_refs":["가공 원문"], "surface_cut_ids":[id]
        });
        if hole
        {
            let missing = source["stackup"][0]["z_min"].clone();
            feature["span"] = json!({"kind":"through_base_stackup"});
            feature["tool_diameter"] = missing.clone();
            feature["plating"] = json!({"state":"unplated","thickness":missing,"material_ref":null,"net_id":null,"pad_ids":[]});
            source["pcb"] = json!({
                "schema":"rfad.pcb/0.1", "holes":[feature], "footprints":[], "artwork_layers":[],
                "apertures":[], "keepouts":[], "imports":[]
            });
        }
        else
        {
            source["board"]["cutouts"] = json!([feature]);
        }
        let mut project = Project::create(&folder.path().join(format!("표면 참조 {hole}")), &source).unwrap();
        let revision = project.head();
        let mut remove = surface_edit(Some(id), json!({}));
        remove["operation"] = json!("remove");
        assert!(matches!(project.preview_desktop_physical_setup(revision, &remove), Err(Error::Schema(_))));
        assert!(matches!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &remove), Err(Error::Schema(_))));
        assert_eq!(project.head(), revision);
        assert_eq!(project.saved_revision(), revision);
        assert!(project.state.receipts.is_empty());
        assert_eq!(project.history_status().undo_count, 0);
        assert_eq!(project.read_revision(revision).unwrap(), source);

        let rename = surface_edit(Some(id), json!({"name":"참조 유지"}));
        let updated = project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &rename).unwrap();
        assert_eq!(updated.changed_ids, vec![id]);
        let document = project.read_revision(updated.new_revision).unwrap();
        assert_eq!(document["board"], source["board"]);
        assert_eq!(document["pcb"], source["pcb"]);
        assert_eq!(document["extensions"][physical_setup::KEY]["surfaces"][0]["id"], json!(id));
    }
}

/// @brief 잘못된 재료·조건부 두께·개구·포함 플래그는 검토와 적용에서 모두 거부한다.
#[test]
fn surface_invalid_changes_leave_no_receipt_or_revision()
{
    let folder = tempfile::tempdir().unwrap();
    let id = Uuid::from_u128(1806);
    let source = surface_source(id);
    let mut project = Project::create(&folder.path().join("표면 경계값"), &source).unwrap();
    let revision = project.head();
    let lines = (1..=8).map(|n| format!("{} 1 1 1", n * 2)).collect::<Vec<_>>().join("\n");
    let candidate = surface_edit(Some(id), json!({"openings": lines}));
    let preview = project.preview_desktop_physical_setup(revision, &candidate).unwrap();
    assert_eq!(surface_value(&preview, "openings"), &json!(lines));
    for changes in [
        json!({"material_id": Uuid::from_u128(1807)}),
        json!({"supply_thickness":"0.01"}),
        json!({"thickness":"0"}),
        json!({"offset":"-0.01"}),
        json!({"include_in_em":"false"}),
        json!({"openings":"1 2 3"}),
        json!({"openings":"1 2 -1 4"}),
        json!({"openings":"1 NaN 2 3"}),
        json!({"openings":format!("{lines}\n20 1 1 1")}),
    ]
    {
        let edit = surface_edit(Some(id), changes);
        assert!(project.preview_desktop_physical_setup(revision, &edit).is_err(), "{edit}");
        assert!(project.apply_desktop_physical_setup(revision, Uuid::new_v4(), &edit).is_err(), "{edit}");
    }
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
    assert_eq!(project.read_revision(revision).unwrap(), source);
}
