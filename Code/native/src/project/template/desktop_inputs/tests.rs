//! @brief 문헌 입력 확인은 도체 생성·공개 적용과 독립적이며 원본 카드와 개정을 변경하지 않는다.

use super::*;
use crate::project::template::{cards, rows};
use std::fs;
use uuid::Uuid;

/// @brief 보존한 내장 카드의 버전과 원문 선택만 요청에 담고 배치 좌표는 직접 지정한다.
fn request(project: &Project, card_id: &str) -> Value
{
    let context = project.desktop_template_context().unwrap();
    let card = cards().iter().find(|row| row["evidence"]["geometry_id"] == card_id).unwrap();
    let mut values = json!({});
    for field in rows(&card["input_fields"])
    {
        let key = field["key"].as_str().unwrap();
        values[key] = match key
        {
            "offset_x" => json!({"value":"30","unit":"mm"}),
            "offset_y" => json!({"value":"20","unit":"mm"}),
            _ => json!({"source":"card"}),
        };
    }
    let layer = &context["bindings"][0];
    json!({"expected_revision":project.head(),"instance_id":Uuid::new_v4(),"mode":"explicit_geometry",
        "template":{"template_id":card["template_id"],"version":card["version"],"content_hash":card["content_hash"]},
        "binding":{"board_id":context["board"]["id"],"frame_id":context["frame_id"],
            "layer_id":layer["layer_id"],"material_id":layer["material_id"]},
        "target_refs":[],"explicit_inputs":values,"port":null})
}

/// @brief 문헌 네 카드의 원문 치수와 직접 입력을 확인하고 G001 외 카드의 초기 추정은 거부한다.
#[test]
fn desktop_inputs_keep_reference_and_user_values_without_adoption()
{
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("문헌 입력");
    let initial = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let project = Project::create(&folder, &initial).unwrap();
    let before = fs::read(folder.join("state.json")).unwrap();
    for (id, key, value) in [
        ("G001", "length", 0.023), ("G008", "arm_length", 0.0198628),
        ("G009", "arm_length", 0.021844), ("G031", "width", 0.00127),
    ]
    {
        let mut data = request(&project, id);
        let checked = project.check_desktop_template_inputs(&data).unwrap();
        assert_eq!(checked["issues"], json!([]), "{id} · {checked}");
        assert!((checked["inputs"][key]["value_si"].as_f64().unwrap() - value).abs() < 1e-12);
        assert_eq!(checked["can_apply"], false);
        for field in ["preview_hash", "generated_ids", "scene"]
        {
            assert!(checked.get(field).is_none());
        }
        data["explicit_inputs"][key] = json!({"value":"24","unit":"mm"});
        let revised = project.check_desktop_template_inputs(&data).unwrap();
        assert_eq!(revised["inputs"][key]["value_si"], json!(0.024));
        assert_eq!(revised["inputs"][key]["status"], "user_entered");
        assert_eq!(revised["inputs"][key]["source_refs"], checked["inputs"][key]["source_refs"]);
        if id != "G001"
        {
            data["mode"] = json!("initial_estimate");
            let blocked = project.check_desktop_template_inputs(&data).unwrap();
            assert_eq!(blocked["issues"][0]["code"], "E_UNSUPPORTED");
        }
    }
    assert_eq!(fs::read(folder.join("state.json")).unwrap(), before);
}

/// @brief G001의 계산 길이는 후보 검토와 같고 가정·주파수·카드 해시·기준 개정이 달라지면 차단한다.
#[test]
fn desktop_inputs_match_the_geometry_review_only_for_the_checked_seed()
{
    let root = tempfile::tempdir().unwrap();
    let initial = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let project = Project::create(&root.path().join("초기식"), &initial).unwrap();
    let mut data = request(&project, "G001");
    data["mode"] = json!("initial_estimate");
    data["explicit_inputs"]["length"] = json!({"source":"initial_estimate"});
    data["explicit_inputs"]["offset_y"] = json!({"value":"5","unit":"mm"});
    data["seed"] = json!({"frequency":{"value":"2.45","unit":"GHz"},"assumption":"문헌 조건 대조"});
    for recipe in ["ideal_quarter_wave", "nwp008_base", "nwp008_trim20", "nwp008_trim30"]
    {
        data["seed"]["recipe_id"] = json!(recipe);
        let check = project.check_desktop_template_inputs(&data).unwrap();
        let review = project.preview_desktop_template(&data).unwrap();
        assert_eq!(review["can_apply"], true, "{review}");
        assert_eq!(check["initial_estimate"], review["initial_estimate"]);
        assert_eq!(check["initial_estimate"]["conditions_verified"], false);
        assert_eq!(check["can_apply"], false);
    }
    for (path, value, code) in [
        ("/seed/assumption", "", "E_SCHEMA"),
        ("/seed/frequency/value", "2.4", "E_UNSUPPORTED"),
        ("/template/content_hash", "다른 카드", "E_CONFLICT"),
    ]
    {
        let mut changed = data.clone();
        *changed.pointer_mut(path).unwrap() = json!(value);
        let rejected = project.check_desktop_template_inputs(&changed).unwrap();
        assert_eq!(rejected["issues"][0]["code"], code);
        assert!(rejected["initial_estimate"].is_null());
    }
    data["expected_revision"] = json!(Uuid::new_v4());
    assert!(matches!(project.check_desktop_template_inputs(&data), Err(Error::Conflict(_))));
    assert_eq!(project.edit_receipts().count(), 0);
}
