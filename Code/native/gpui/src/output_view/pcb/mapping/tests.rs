//! @brief 표시 층과 생성 예정 파일이 이름·순서·누락에 흔들리지 않는지 검수한다.

use super::{Pair, pairs};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 같은 이름의 동박 두 장과 상부 마스크를 원본 순서와 다른 파일 순서로 준비한다.
fn sample() -> (Value, Vec<Value>)
{
    let meta = json!({"layers":[
        {"id":Uuid::from_u128(1),"name":"동박","role":"conductor","state":"explicit_conductor",
            "selected":true,"target_label":"layer-02.gbr"},
        {"id":Uuid::from_u128(2),"name":"동박","role":"conductor","state":"explicit_conductor",
            "selected":true,"target_label":"layer-01.gbr"},
        {"id":Uuid::from_u128(3),"name":"마스크","role":"solder_mask","side":"top","state":"used",
            "selected":true,"target_label":"layer-03.gbr"}
    ]});
    let files = vec![
        json!({"Path":"layer-03.gbr","FileFunction":"Soldermask,Top","FilePolarity":"Negative"}),
        json!({"Path":"outline.gbr","FileFunction":"Profile,NP","FilePolarity":"Positive"}),
        json!({"Path":"layer-01.gbr","FileFunction":"Copper,L1,Top","FilePolarity":"Positive"}),
        json!({"Path":"layer-02.gbr","FileFunction":"Copper,L2,Bot","FilePolarity":"Positive"}),
    ];
    (meta, files)
}

/// @brief 파일 순서대로 반환하되 건너뛴 외곽 행과 동박의 원래 표 인덱스를 유지한다.
#[test]
fn file_order_preserves_both_source_indices()
{
    let (meta, files) = sample();
    let linked = pairs(&meta, &files);
    assert_eq!(linked[0], Pair
    {
        layer: Uuid::from_u128(3),
        layer_index: 2,
        file_index: 0,
        path: "layer-03.gbr".to_owned(),
    });
    let indices = linked.iter().map(|pair| (pair.layer_index, pair.file_index)).collect::<Vec<_>>();
    assert_eq!(indices, [(2, 0), (1, 2), (0, 3)]);
    assert_eq!(pairs(&meta, &files[1..]).len(), 2);
    assert!(pairs(&json!({}), &files).is_empty());
}

/// @brief 같은 ID나 파일 이름이 중복되면 어느 쪽도 선택하지 않는다.
#[test]
fn ambiguous_references_do_not_pick_the_first_match()
{
    let (meta, mut files) = sample();
    for key in ["id", "target_label"]
    {
        let mut conflict = meta.clone();
        conflict["layers"][0][key] = meta["layers"][1][key].clone();
        let linked = pairs(&conflict, &files);
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].layer_index, 2);
    }
    files.push(files[0].clone());
    let linked = pairs(&meta, &files);
    assert_eq!(linked.len(), 2);
    assert!(linked.iter().all(|pair| pair.layer_index != 2));
}

/// @brief 역할·면·극성 누락과 미사용·미정·미선택 상태를 채택하지 않는다.
#[test]
fn missing_or_conflicting_evidence_is_excluded()
{
    let (meta, files) = sample();
    for (key, value) in [
        ("state", json!("unknown")), ("state", json!("not_used")), ("selected", json!(false)),
        ("side", json!("bottom")), ("side", Value::Null), ("role", json!("solder_paste")),
        ("target_label", Value::Null), ("id", json!("invalid")),
    ]
    {
        let mut changed = meta.clone();
        changed["layers"][2][key] = value;
        assert_eq!(pairs(&changed, &files).len(), 2);
    }
    for (key, value) in [
        ("FileFunction", Value::Null), ("FilePolarity", Value::Null),
        ("FileFunction", json!("Soldermask,Bot")), ("FilePolarity", json!("Positive")),
        ("Path", Value::Null),
    ]
    {
        let mut changed = files.clone();
        changed[0][key] = value;
        assert_eq!(pairs(&meta, &changed).len(), 2);
    }
}

/// @brief 양 극성의 하부 페이스트만 허용하고 이름이 일치해도 외곽·가공·기타 파일은 거른다.
#[test]
fn only_layer_gerbers_can_match()
{
    let (mut meta, mut files) = sample();
    meta["layers"][2]["role"] = json!("solder_paste");
    meta["layers"][2]["side"] = json!("bottom");
    files[0]["FileFunction"] = json!("Paste,Bot");
    files[0]["FilePolarity"] = json!("Positive");
    assert_eq!(pairs(&meta, &files).len(), 3);
    for name in ["outline.gbr", "plated.xnc", "fabrication.gbrjob", ".gbr", "sub/layer.gbr"]
    {
        meta["layers"][2]["target_label"] = json!(name);
        files[0]["Path"] = json!(name);
        assert!(pairs(&meta, &files[..1]).is_empty());
    }
}

/// @brief 동박의 번호와 면을 원본 적층 방향에 맞춰 검사한다.
#[test]
fn copper_side_and_number_follow_the_stack()
{
    let (meta, mut files) = sample();
    for function in ["Copper,L1,Top", "Copper,L2,Top", "Copper,L2,Inr", "Copper,L3,Bot"]
    {
        files[3]["FileFunction"] = json!(function);
        assert_eq!(pairs(&meta, &files).len(), 2);
    }
}

/// @brief 앞뒤 구리 사이의 내층과 두 번 넘게 등록된 이름을 구분한다.
#[test]
fn inner_copper_and_repeated_paths_keep_their_original_meaning()
{
    let (mut meta, mut files) = sample();
    let inner = json!({"id":Uuid::from_u128(4),"role":"conductor","state":"explicit_conductor",
        "selected":true,"target_label":"inner.gbr"});
    meta["layers"].as_array_mut().unwrap().insert(1, inner);
    files[3]["FileFunction"] = json!("Copper,L3,Bot");
    files.push(json!({"Path":"inner.gbr","FileFunction":"Copper,L2,Inr","FilePolarity":"Positive"}));
    assert_eq!(pairs(&meta, &files).len(), 4);
    files.extend([files[4].clone(), files[4].clone()]);
    let linked = pairs(&meta, &files);
    assert_eq!(linked.len(), 3);
    assert!(!linked.iter().any(|pair| pair.path == "inner.gbr"));
}
