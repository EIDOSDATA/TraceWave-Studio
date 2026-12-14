//! @brief 기판 원주를 피하는 자동 표기와 사용자가 지정한 위치의 보존을 확인한다.

use super::{Group, Kind, Pin, Rim, arrange, json};
use crate::project::drawing::{create_layout, svg};
use serde_json::Value;
use std::fs;
use uuid::Uuid;

/// @brief 원 안쪽·바깥쪽의 표기는 허용하고 접선과 상자 모서리를 가로지르는 원은 검출한다.
#[test]
fn ring_crosses_text_only_near_the_circumference()
{
    let rim = Rim::new([10., 10.], 5.);
    assert!(!rim.crosses([8., 8., 12., 12.]));
    assert!(!rim.crosses([15.5, 8., 17., 12.]));
    assert!(rim.crosses([15., 8., 17., 12.]));
    assert!(rim.crosses([12., 12., 13., 14.]));
    assert!(rim.crosses([0., 0., 20., 20.]));
}

/// @brief 같은 위치라도 자동 표기는 옮기고 수동 고정점은 경고와 함께 유지한다.
#[test]
fn manual_position_is_preserved_when_it_hits_the_outline()
{
    let source = Uuid::nil();
    let id = json!(source);
    let group = Group
    {
        source: &id, key: "hole.center", title: "홀".to_owned(), label: "H2".to_owned(),
        kind: Kind::Hole, anchors: [[45., 45.], [50., 50.]], projected: false, preferred: [60., 50.],
    };
    let groups = [group];
    let rim = Rim::new([50., 50.], 10.);
    let bounds = [0., 0., 100., 100.];
    let (automatic, _) = arrange(&groups, bounds, std::iter::empty(), &[], Some(rim));
    assert!(!rim.crosses(automatic[0].label));
    let pin = Pin
    {
        source_id: source, view_id: "outline".to_owned(), key: "hole.center".to_owned(), point_mm: [60., 50.],
    };
    let (manual, report) = arrange(&groups, bounds, std::iter::once(&pin), &[], Some(rim));
    assert_eq!(manual[0].point, pin.point_mm);
    assert_eq!(report["pinned"], 1);
    assert_eq!(report["collisions"][0]["source_id"], id);
}

/// @brief 두 승인 게시본을 읽기 전용으로 대조하고 선택한 검수 폴더에만 새 SVG 사본을 만든다.
#[test]
#[ignore = "49번 A4·A3 도면의 승인 sidecar.json 사본 두 개가 필요합니다."]
fn recorded_drawing_outline_preserves_scale_and_pins()
{
    for (sheet, hash, pinned) in [
        ("A4", "d3c50b0c82a9bc0a46e65c38f7f373d07049fe04321cffe81ad44168fff5c699", 0),
        ("A3", "e27d9a9ab197eb88b2d6e41af9a5b511079aa81a01aaf99831fe1be2fea6cd1e", 1),
    ]
    {
        let file = std::env::var_os(format!("TRACEWAVE_DRAWING_{sheet}")).unwrap();
        let raw = fs::read(&file).unwrap();
        assert_eq!(crate::canonical::sha256(&raw), hash);
        let source: Value = serde_json::from_slice(&raw).unwrap();
        let input = json!({"options":source["options"], "format":"svg","snapshot":source["snapshot"]});
        let (pages, _, _) = create_layout(&source["source_semantics"], &source["snapshot"], &input).unwrap();
        assert_eq!(pages.len(), 3);
        let original = &source["native_input"]["pages"][0];
        let review = &pages[0]["annotation_review"]["placement"];
        assert_eq!(review["pinned"], pinned);
        assert_eq!(review["collisions"], json!([]), "{sheet}");
        assert_eq!(review["unavailable"], json!([]));
        assert_eq!(pages[0]["viewports"][0]["transform"], original["viewports"][0]["transform"]);
        let labels = |page: &Value| -> Vec<Value>
        {
            page["primitives"].as_array().unwrap().iter().filter(|item| item["placement_part"] == "label")
                .map(|item| json!([item["source_id"], item["dimension_key"], item["text"]])).collect()
        };
        assert_eq!(labels(&pages[0]).len(), 8);
        assert_eq!(labels(&pages[0]), labels(original));
        if pinned != 0
        {
            let label = pages[0]["primitives"].as_array().unwrap().iter()
                .find(|row| row["placement_part"] == "label" && row["dimension_key"] == "board.x").unwrap();
            assert_eq!(label["position"], json!([132.25, 266.75]));
        }
        let data = svg::write_page(&pages[0]).unwrap();
        if let Some(output) = std::env::var_os("TRACEWAVE_DRAWING_REVIEW_DIR")
        {
            use std::io::Write;
            let target = std::path::PathBuf::from(output).join(format!("{sheet}.svg"));
            fs::File::create_new(target).unwrap().write_all(&data).unwrap();
        }
        assert_eq!(fs::read(file).unwrap(), raw);
    }
}
