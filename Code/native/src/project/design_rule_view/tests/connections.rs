//! @brief 경유 도체, 별도 성분, 미정 경계와 범위 밖 도체의 기대 연결 판정을 대조한다.

use crate::Project;
use serde_json::{Value, json};
use uuid::Uuid;

const LEFT: Uuid = Uuid::from_u128(2401);
const BRIDGE: Uuid = Uuid::from_u128(2402);
const RIGHT: Uuid = Uuid::from_u128(2403);
const OTHER: Uuid = Uuid::from_u128(2404);
const END: Uuid = Uuid::from_u128(2405);
const THROUGH: Uuid = Uuid::from_u128(2411);
const APART: Uuid = Uuid::from_u128(2412);
const PARASITIC: Uuid = Uuid::from_u128(2413);
const OPEN: Uuid = Uuid::from_u128(2414);
const DIRECT: Uuid = Uuid::from_u128(2415);

/// @brief 선의 입력 순서를 섞어도 UUID별로 같은 두 성분을 얻을 수 있게 한다.
pub(super) fn source() -> Value
{
    let mut document = super::initial();
    let line = |id: Uuid, name: &str, start: f64, end: f64|
    {
        let mut row = document["geometry"][0].clone();
        row["id"] = json!(id);
        row["name"] = json!(name);
        row["start"][0]["value_si"] = json!(start / 1000.0);
        row["end"][0]["value_si"] = json!(end / 1000.0);
        row["include_in_em"] = json!(id != BRIDGE);
        row["include_in_export"] = json!(id != RIGHT);
        row
    };
    let rule = |id: Uuid, kind: &str, a: Uuid, b: Option<Uuid>|
    {
        json!({
            "id":id, "name":format!("관계 {id}"), "kind":kind,
            "object_ids":[a,b], "source_refs":["연결 명세"]
        })
    };
    document["geometry"] = json!([
        line(BRIDGE, "경유", 7.0, 13.0), line(RIGHT, "오른쪽", 12.0, 19.0),
        line(END, "별도 끝", 39.0, 50.0), line(LEFT, "왼쪽", 2.0, 8.0),
        line(OTHER, "별도 시작", 30.0, 42.0)
    ]);
    document["connections"] = json!([
        rule(THROUGH, "connected", LEFT, Some(RIGHT)),
        rule(APART, "isolated", LEFT, Some(OTHER)),
        rule(PARASITIC, "parasitic", OTHER, Some(END)),
        rule(OPEN, "isolated", LEFT, None),
        rule(DIRECT, "connected", BRIDGE, Some(RIGHT))
    ]);
    document
}

/// @brief 검사의 행 위치에 의존하지 않고 연결 ID로 판정과 근거를 찾는다.
fn check(report: &Value, id: Uuid) -> &Value
{
    report["checks"].as_array().unwrap().iter()
        .find(|row| row["details"]["connection_id"] == json!(id)).unwrap()
}

/// @brief 경유 도체 제외와 검사 대상 제외를 구별하고 공개 검사와 각 행을 대조한다.
#[test]
fn bridge_and_endpoint_exclusion_have_different_results()
{
    let directory = tempfile::tempdir().unwrap();
    let original = source();
    let project = Project::create(&directory.path().join("연결 범위"), &original).unwrap();
    let revision = project.saved_revision();
    for (scope, groups, counts, through, direct) in [
        ("all", json!([[LEFT, BRIDGE, RIGHT], [OTHER, END]]), [3, 1, 1], "passed", "passed"),
        ("em", json!([[LEFT], [RIGHT], [OTHER, END]]), [1, 2, 2], "failed", "not_evaluated"),
        ("export", json!([[LEFT, BRIDGE], [OTHER, END]]), [1, 1, 3], "not_evaluated", "not_evaluated"),
    ]
    {
        let report = project.desktop_check_saved_connections(revision, scope).unwrap();
        let public = project.public_rule_check(revision, &json!({
            "inclusion":scope, "target_ids":[], "manufacturing_profile_id":null,
        })).unwrap();
        let [passed, failed, missing] = counts;
        assert_eq!(report["counts"], json!({
            "passed":passed, "failed":failed, "not_evaluated":missing, "not_applicable":0,
        }));
        assert_eq!(report["scope"]["inclusion"], scope);
        assert_eq!(report["connectivity"], public["connectivity"]);
        assert_eq!(report["connectivity"]["components"], groups);
        assert_eq!(report["connectivity"]["possible_components"], groups);
        assert_eq!(report["connectivity"]["declared_net_is_connection"], false);
        assert_eq!(report["connectivity"]["parasitic_rf_coupling_evaluated"], false);
        assert_eq!(report["conductor_labels"][BRIDGE.to_string()], "경유");
        assert!(public.get("connection_evidence").is_none());
        let evidence = &report["connection_evidence"];
        let bridge = &evidence[THROUGH.to_string()];
        let (reason, indices) = match scope
        {
            "all" => ("same_component", json!([0, 0])),
            "em" => ("distinct_components", json!([0, 1])),
            "export" => ("outside_scope", json!([0, null])),
            _ => unreachable!(),
        };
        assert_eq!(bridge["reason_code"], reason);
        assert_eq!(bridge["actual_component_indices"], indices);
        assert_eq!(bridge["possible_component_indices"], indices);
        assert_eq!(evidence[OPEN.to_string()]["reason_code"], "missing_terminal");
        assert_eq!(evidence[OPEN.to_string()]["object_ids"], json!([LEFT, null]));
        assert_eq!(evidence[PARASITIC.to_string()]["relation"], "connected");
        for (id, status) in [
            (THROUGH, through), (APART, "passed"), (PARASITIC, "failed"),
            (OPEN, "not_evaluated"), (DIRECT, direct),
        ]
        {
            let row = check(&report, id);
            assert_eq!(row, check(&public, id));
            assert_eq!(row["status"], status);
            assert_eq!(row["field_paths"], json!([format!("connections.{id}")]));
            assert_eq!(row["source_refs"], json!(["연결 명세"]));
        }
    }
    assert!(project.desktop_check_saved_connections(revision, "unsupported").is_err());
    assert_eq!(project.read_revision(revision).unwrap(), original);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 경유층의 높이 미정은 해당 경로만 미평가로 두고 완전히 떨어진 성분은 분리를 유지한다.
#[test]
fn unknown_layer_contact_does_not_certify_a_bridge()
{
    let directory = tempfile::tempdir().unwrap();
    let mut document = source();
    let mut layer = document["stackup"][0].clone();
    layer["id"] = json!(Uuid::from_u128(2420));
    layer["name"] = json!("높이 미정 도체층");
    layer["order"] = json!(1);
    document["geometry"][0]["layer_id"] = layer["id"].clone();
    document["stackup"].as_array_mut().unwrap().push(layer);
    let project = Project::create(&directory.path().join("경유층"), &document).unwrap();
    let result = project.desktop_check_saved_connections(project.head(), "all").unwrap();
    let graph = &result["connectivity"];
    assert_eq!(graph["components"], json!([[LEFT], [BRIDGE], [RIGHT], [OTHER, END]]));
    assert_eq!(graph["possible_components"], json!([[LEFT, BRIDGE, RIGHT], [OTHER, END]]));
    let details = &result["connection_evidence"][THROUGH.to_string()];
    assert_eq!(details["reason_code"], "uncertain_path");
    assert_eq!(details["actual_component_indices"], json!([0, 2]));
    assert_eq!(details["possible_component_indices"], json!([0, 0]));
    assert_eq!(check(&result, THROUGH)["status"], "not_evaluated");
    assert_eq!(check(&result, DIRECT)["status"], "not_evaluated");
    assert_eq!(check(&result, APART)["status"], "passed");
    assert_eq!(check(&result, PARASITIC)["status"], "failed");
}

/// @brief 연결 기대만 편집하면 그래프는 그대로이고 저장한 개정의 판정과 출처만 달라진다.
#[test]
fn change_intent_preserves_contacts_and_replays_once()
{
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("기대 관계 변경");
    let original = source();
    let mut project = Project::create(&folder, &original).unwrap();
    let initial = project.saved_revision();
    let first = project.desktop_check_saved_connections(initial, "all").unwrap();
    let command = Uuid::new_v4();
    let edit = json!({"kind":"isolated"});
    let reason = "경유 연결 금지";
    let receipt = project.apply_desktop_connection(initial, Some(THROUGH), command, &edit, reason).unwrap();
    let revision = receipt.new_revision;
    assert_eq!(receipt.changed_ids, vec![THROUGH]);
    assert!(project.desktop_check_saved_connections(revision, "all").is_err());
    project.save(revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&folder).unwrap();
    assert_eq!(reopened.apply_desktop_connection(initial, Some(THROUGH), command, &edit, reason).unwrap(), receipt);
    assert_eq!(reopened.history_status().undo_count, 1);
    assert_eq!(reopened.read_revision(initial).unwrap(), original);
    let stored = reopened.read_revision(revision).unwrap();
    assert_eq!(stored["extensions"], original["extensions"]);
    assert_eq!(stored["geometry"], original["geometry"]);
    assert!(reopened.desktop_check_saved_connections(initial, "all").is_err());
    let current = reopened.desktop_check_saved_connections(revision, "all").unwrap();
    let history = reopened.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 2);
    for (entry, expected) in history.iter().zip([&first, &current])
    {
        assert_eq!(entry["kind"], "connections");
        assert_eq!(reopened.desktop_rule_report(entry["report_id"].as_str().unwrap()).unwrap(), *expected);
    }
    assert_eq!(first["connectivity"], current["connectivity"]);
    assert_eq!(first["connection_evidence"], current["connection_evidence"]);
    assert_eq!(check(&first, THROUGH)["status"], "passed");
    let changed = check(&current, THROUGH);
    assert_eq!(changed["rule"], "expected_isolated");
    assert_eq!(changed["status"], "failed");
    assert_eq!(changed["severity"], "blocking");
    assert_eq!(changed["object_ids"], json!([LEFT, RIGHT]));
    assert_eq!(changed["source_refs"], json!(["연결 명세", format!("사용자 변경 사유: {reason}")]));
}

/// @brief 급전 단자의 순서가 기대 연결과 반대여도 같은 범위의 실제 성분과 사유를 반환한다.
#[test]
fn reversed_port_agrees_with_connection_evidence()
{
    let directory = tempfile::tempdir().unwrap();
    let mut document = source();
    let port = Uuid::from_u128(2421);
    let quantity = |si: f64, dimension: &str, unit: &str|
    {
        json!({
            "value_si":si, "dimension":dimension, "display_unit":unit,
            "status":"user_entered", "source_refs":["연결 명세"]
        })
    };
    document["ports"] = json!([{
        "id":port, "name":"단자 순서 대조", "kind":"lumped", "direction":[1,0,0], "polarity":1,
        "reference_plane":"기판 상면", "reference_geometry_id":LEFT, "positive_geometry_id":RIGHT,
        "resistance":quantity(50.0, "impedance", "ohm"),
        "validity_hz":{"min":quantity(1e9, "frequency", "GHz"), "max":quantity(2e9, "frequency", "GHz")}
    }]);
    let project = Project::create(&directory.path().join("급전 양단"), &document).unwrap();
    let revision = project.saved_revision();
    for (scope, expected) in [
        ("all", json!([[LEFT, BRIDGE, RIGHT], [LEFT, BRIDGE, RIGHT]])),
        ("em", json!([[RIGHT], [LEFT]])),
        ("export", json!([null, [LEFT, BRIDGE]])),
    ]
    {
        let report = project.desktop_check_saved_connections(revision, scope).unwrap();
        let evidence = &report["connection_evidence"][THROUGH.to_string()];
        let checked = project.desktop_check_saved_port_connection(revision, port, scope).unwrap();
        assert_eq!(checked["terminal_ids"], json!([RIGHT, LEFT]));
        assert_eq!(checked["actual_components"], expected);
        assert_eq!(checked["relation"], evidence["relation"]);
        assert_eq!(checked["reason"], evidence["reason"]);
        assert_eq!(checked["expectations"].as_array().unwrap().len(), 1);
        assert_eq!(checked["expectations"][0]["id"], json!(THROUGH));
    }
}

/// @brief 중복 도체를 거절한 초안은 개정을 남기지 않으며 미정 끝점은 별도로 보존한다.
#[test]
fn duplicate_endpoint_does_not_consume_the_edit_or_match_missing_terminals()
{
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("연결 끝점 교정");
    let document = source();
    let mut project = Project::create(&folder, &document).unwrap();
    let initial = project.saved_revision();
    let command = Uuid::new_v4();
    let reason = "끝점 교정";
    let duplicate = json!({"object_a":LEFT, "object_b":LEFT});
    let error = project.apply_desktop_connection(initial, Some(THROUGH), command, &duplicate, reason).unwrap_err();
    assert!(error.to_string().contains("서로 다른 도체"));
    assert_eq!(project.head(), initial);
    assert_eq!(project.history_status().undo_count, 0);
    assert_eq!(project.read_revision(initial).unwrap(), document);

    let missing = json!({"object_a":"", "object_b":""});
    let receipt = project.apply_desktop_connection(initial, Some(THROUGH), command, &missing, reason).unwrap();
    assert_eq!(receipt.changed_ids, vec![THROUGH]);
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&folder).unwrap();
    assert_eq!(reopened.apply_desktop_connection(initial, Some(THROUGH), command, &missing, reason).unwrap(), receipt);
    assert_eq!(reopened.history_status().undo_count, 1);
    let report = reopened.desktop_check_saved_connections(receipt.new_revision, "all").unwrap();
    let evidence = &report["connection_evidence"][THROUGH.to_string()];
    assert_eq!(evidence["object_ids"], json!([null, null]));
    assert_eq!(evidence["reason_code"], "missing_terminal");
    assert_eq!(check(&report, THROUGH)["status"], "not_evaluated");
    assert_eq!(reopened.read_revision(initial).unwrap(), document);
}
