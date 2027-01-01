//! @brief 저장 개정의 네이티브 PCB 해석 범위를 검사하고 처음 막힌 입력을 가리킨다.

use crate::{Error, Result};
use serde_json::Value;

/// @brief 좌표계 형식과 적용 범위는 유지하고 외곽, 가공 자료, 물리 설정을 서로 다른 경로로 보고한다.
pub(crate) fn restriction(document: &Value) -> Result<Option<(&'static str, &'static str)>>
{
    let board = &document["board"];
    let frame = &document["frames"]["board"];
    let rotation: [[f64; 3]; 3] = serde_json::from_value(frame["rotation"].clone())?;
    let translation: [f64; 3] = serde_json::from_value(frame["translation_si"].clone())?;
    let cuts = board.get("cutouts").is_some_and(|value| value.as_array().is_none_or(|items| !items.is_empty()));
    // PCB나 물리 설정 자체가 남은 개정에서는 형상이나 포함 여부만 바꿔도 계산할 수 없다.
    let (path, reason) = if document.get("pcb").is_some()
    {
        ("pcb", if cuts {
            "현재 해석기는 PCB 가공·교환 자료가 있는 개정을 지원하지 않습니다. 기판 절삭도 지원 범위를 벗어납니다."
        } else {
            "현재 해석기는 PCB 가공·교환 자료가 있는 개정을 지원하지 않습니다."
        })
    }
    else if let Some(setup) = document["extensions"].get(crate::physical_setup::KEY)
    {
        let step = setup["parts"].as_array().is_some_and(|items| items.iter().any(|part| part["kind"] == "step"));
        ("extensions.rfad.physical_setup", if step {
            "현재 해석기는 물리 설정이 있는 개정을 지원하지 않습니다. STEP 물체의 ‘해석 포함’을 꺼도 이 제한은 유지됩니다."
        } else {
            "현재 해석기는 표면층이나 설치 환경 등 물리 설정이 있는 개정을 지원하지 않습니다."
        })
    }
    else if board["outline"]["kind"] != "rectangle"
    {
        ("board.outline.kind", "현재 해석기는 직사각형 기판 외곽을 지원합니다.")
    }
    else if frame["id"] != board["frame_id"]
    {
        ("board.frame_id", "기판의 좌표계 식별자가 저장된 기판 좌표계와 다릅니다.")
    }
    else if rotation != [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]
    {
        ("frames.board.rotation", "현재 해석기는 회전하지 않은 기판 좌표계를 지원합니다.")
    }
    else if translation != [0.,0.,0.]
    {
        ("frames.board.translation_si", "현재 해석기는 원점이 이동하지 않은 기판 좌표계를 지원합니다.")
    }
    else if cuts
    {
        ("board.cutouts", "현재 해석기는 기판 절삭이 있는 개정을 지원하지 않습니다.")
    }
    else if !document["environment"].as_array().ok_or(Error::Schema("저장 PCB의 계약에 목록 값이 필요합니다."))?.is_empty()
    {
        ("environment", "현재 해석기는 외부 환경 물체가 있는 개정을 지원하지 않습니다.")
    }
    else
    {
        return Ok(None);
    };
    Ok(Some((path, reason)))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 지원하던 개정에서 제한 하나씩만 바꾸고 사유와 입력 위치를 대조한다.
    #[test]
    fn pcb_scope_separates_each_input_and_rejects_empty_extensions()
    {
        let mut source: Value = serde_json::from_slice(include_bytes!("../tests/fixtures/initial.json")).unwrap();
        source["board"]["cutouts"] = json!([]);
        assert!(restriction(&source).unwrap().is_none());
        for (pointer, value, field) in [
            ("/board/outline/kind", json!("polygon"), "board.outline.kind"),
            ("/board/frame_id", json!("different"), "board.frame_id"),
            ("/frames/board/rotation", json!([[0.,-1.,0.],[1.,0.,0.],[0.,0.,1.]]), "frames.board.rotation"),
            ("/frames/board/translation_si", json!([0.,0.,0.001]), "frames.board.translation_si"),
            ("/board/cutouts", json!([{}]), "board.cutouts"),
            ("/board/cutouts", Value::Null, "board.cutouts"),
            ("/environment", json!([{}]), "environment"),
            ("/pcb", json!({}), "pcb"),
            ("/extensions/rfad.physical_setup", json!({}), "extensions.rfad.physical_setup"),
        ]
        {
            let mut document = source.clone();
            let (parent, key) = pointer.rsplit_once('/').unwrap();
            document.pointer_mut(parent).unwrap()[key] = value;
            let (path, reason) = restriction(&document).unwrap().unwrap();
            assert_eq!(path, field, "{pointer}");
            assert!(!reason.is_empty(), "{pointer}");
        }
        source["frames"]["board"]["rotation"] = Value::Null;
        assert!(matches!(restriction(&source), Err(Error::Json(_))));
    }
}
