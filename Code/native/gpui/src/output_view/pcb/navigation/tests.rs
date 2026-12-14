//! @brief 서로 다른 화면의 선택을 섞지 않고 파일 순서로만 이동하는지 확인한다.

use super::*;

/// @brief 검토 해시가 같은 상태에서도 탭과 표시 층이 바뀌면 이전 명령을 폐기한다.
#[test]
fn pending_actions_expire_on_view_or_layer_changes()
{
    let mut preview = json!({"review_hash":"one","pcb_preview":{"view_layer_id":Uuid::from_u128(1)}});
    let visit = Uuid::new_v4();
    let first = Source::read(&preview, Tab::Gerber, visit);
    assert!(first.is_some());
    assert_ne!(first, Source::read(&preview, Tab::Gerber, Uuid::new_v4()));
    assert_ne!(first, Source::read(&preview, Tab::Job, visit));
    preview["pcb_preview"]["view_layer_id"] = json!(Uuid::from_u128(2));
    assert_ne!(first, Source::read(&preview, Tab::Gerber, visit));
    preview["review_hash"] = json!("");
    assert_eq!(Source::read(&preview, Tab::Job, visit), None);
}

/// @brief 외곽과 드릴 사이에 있는 표시 가능 파일만 순회하고 양 끝에서 멈춘다.
#[test]
fn move_in_file_order_without_reaching_other_artifacts()
{
    let a = Uuid::from_u128(1);
    let b = Uuid::from_u128(2);
    let links = [
        Pair { layer: b, layer_index: 1, file_index: 0, path: "b.gbr".to_owned() },
        Pair { layer: a, layer_index: 0, file_index: 4, path: "a.gbr".to_owned() },
    ];
    assert_eq!(destination(&links, a, "up"), Some(&links[0]));
    assert_eq!(destination(&links, b, "down"), Some(&links[1]));
    assert_eq!(destination(&links, a, "home"), Some(&links[0]));
    assert_eq!(destination(&links, b, "end"), Some(&links[1]));
    assert!(destination(&links, b, "up").is_none());
    assert!(destination(&links, a, "down").is_none());
    assert!(destination(&links, Uuid::nil(), "end").is_none());
}

/// @brief 같은 미리보기라도 생성 차단 또는 KiCad 형식에서는 생성 예정 파일을 연결하지 않는다.
#[test]
fn blocked_review_and_other_formats_have_no_file_actions()
{
    let mut preview = json!({
        "format":"gerber_job","can_build":true,
        "pcb_preview":{"layers":[{"id":Uuid::from_u128(2),"selected":true,"target_label":"mask.gbr",
            "role":"solder_mask","side":"top","state":"used"}]},
        "desktop_cam":{"job":{"FilesAttributes":[
            {"Path":"mask.gbr","FileFunction":"Soldermask,Top","FilePolarity":"Negative"}
        ]}}
    });
    assert_eq!(reviewed(&preview).len(), 1);
    preview["can_build"] = json!(false);
    assert!(reviewed(&preview).is_empty());
    preview["can_build"] = json!(true);
    preview["format"] = json!("kicad_pcb");
    assert!(reviewed(&preview).is_empty());
}
