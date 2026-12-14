//! @brief 급전 저항을 편집할 때 저장 전 비교와 재열기에서 같은 단자와 기준면을 확인한다.

use super::{PendingPort, field};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tracewave_core::{Error, Project};
use uuid::Uuid;

const PORT: Uuid = Uuid::from_u128(31);
const SIGNAL: Uuid = Uuid::from_u128(4);
const RETURN: Uuid = Uuid::from_u128(3);

/// @brief 시험마다 직접 생성한 독립 사본의 상위 폴더를 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// @brief 수량마다 다른 출처를 지정해 저항과 대역의 입력이 섞이지 않는지 검사한다.
fn quantity(value: f64, dimension: &str, unit: &str, source: &str) -> Value
{
    json!({"value_si":value,"dimension":dimension,"display_unit":unit,
        "status":"user_entered","source_refs":[source]})
}

/// @brief 과거 S11이 등록된 고정 자료에 두 번째 도체와 양 단자를 잇는 급전을 추가한다.
fn port_document() -> Value
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let mut signal = document["geometry"][0].clone();
    signal["id"] = json!(SIGNAL);
    signal["name"] = json!("신호선");
    signal["start"][1]["value_si"] = json!(0.004);
    signal["end"][1]["value_si"] = json!(0.004);
    document["geometry"].as_array_mut().unwrap().push(signal);
    let point = |y: f64| [0.002, y, 0.0].map(|v| quantity(v, "length", "mm", "단자 위치"));
    document["ports"] = json!([{
        "id":PORT,"name":"입력 급전","kind":"lumped","positive_geometry_id":SIGNAL,"reference_geometry_id":RETURN,
        "resistance":quantity(50.0, "impedance", "ohm", "최초 저항"),"reference_plane":"양 단자의 접면",
        "polarity":1,"direction":[0.0,1.0,0.0],"excitation_box":{"start":point(0.002),"stop":point(0.004)},
        "validity_hz":{"min":quantity(8e9, "frequency", "GHz", "대역 하한"),"max":quantity(12e9, "frequency", "GHz", "대역 상한")}
    }]);
    document
}

/// @brief 저장본과 검토 후보를 분리하고 저장 이후 같은 요청을 다시 보내도 한 개정만 남긴다.
#[test]
fn resistance_review_preserves_terminal_order_plane_band_and_sources_after_replay()
{
    let original = port_document();
    let root = std::env::temp_dir().join(format!("tracewave-port-{}", Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let folder = Folder(root);
    let path = folder.0.join("급전 변경");
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.saved_revision();
    let saved = project.desktop_saved_ports(first).unwrap();
    let before = &saved["ports"][0];
    assert_eq!(before["terminals"][0]["id"], json!(SIGNAL));
    assert_eq!(before["terminals"][1]["id"], json!(RETURN));
    assert_eq!(before["reference_plane"], "양 단자의 접면");
    assert_eq!(before["sources"], json!({"resistance":["최초 저항"],
        "validity_hz.min":["대역 하한"],"validity_hz.max":["대역 상한"]}));
    assert_eq!(field(before, "resistance.value").as_str().unwrap().parse::<f64>().unwrap(), 50.0);

    let command = Uuid::new_v4();
    let changes = json!({"resistance.mode":"value","resistance.value":"60"});
    let receipt = project.apply_desktop_port_properties(first, PORT, command, &changes).unwrap();
    let next = receipt.new_revision;
    let pending = PendingPort::new(&project, &saved, next, PORT);
    assert!(pending.current(&project));
    assert!(!pending.created);
    assert_eq!(pending.port, PORT);
    let (title, changed, error) = pending.review();
    assert!(title.contains(&PORT.to_string()));
    assert!(error.is_none());
    assert_eq!(changed, vec![("포트 저항".to_owned(), "50.0 ohm".to_owned(), "60.0 ohm".to_owned())]);
    assert_eq!(receipt.changed_ids, vec![PORT]);
    assert_eq!(project.desktop_saved_ports(first).unwrap(), saved);
    assert!(project.desktop_saved_ports(next).is_err());
    let candidate = project.desktop_applied_port(next, PORT).unwrap();
    assert_eq!(field(&candidate, "resistance.value").as_str().unwrap().parse::<f64>().unwrap(), 60.0);
    for key in ["terminals", "reference_plane", "marker", "sources"]
    {
        assert_eq!(candidate[key], before[key], "{key}");
    }
    project.save(next).unwrap();
    assert!(!pending.current(&project));
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_port_properties(first, PORT, command, &changes).unwrap(), receipt);
    let other = json!({"resistance.mode":"value","resistance.value":"75"});
    let conflict = project.apply_desktop_port_properties(first, PORT, command, &other);
    assert!(matches!(conflict, Err(Error::IdempotencyConflict(_))));
    assert_eq!(project.head(), next);
    assert_eq!(project.saved_revision(), next);
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.desktop_saved_ports(next).unwrap()["ports"][0], candidate);
    assert_eq!(project.read_revision(first).unwrap(), original);
    let reopened = project.read_revision(next).unwrap();
    let mut expected = original;
    expected["ports"][0]["resistance"]["value_si"] = json!(60.0);
    expected["revision_id"] = json!(next);
    expected["parent_revision_ids"] = json!([first]);
    expected["metadata"]["modified_at"] = reopened["metadata"]["modified_at"].clone();
    assert_eq!(reopened, expected);
}
