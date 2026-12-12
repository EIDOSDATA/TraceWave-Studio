//! @brief 436 G001 입력 검수에서 사용한 개정으로 문헌 치수, 직접 입력과 네 초기식을 다시 계산한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use crate::project::template::ORIGIN_KEY;
use crate::{Error, Project};
use std::fs;
use uuid::Uuid;

const ENVIRONMENT: &str = "TRACEWAVE_D11_INPUT";
const REVIEW: &str = "460e0815610895e50acd7332d582b0725fd5129dd3b734799e901e9720fc9d96";

/// @brief 승인된 입력과 채택 개정을 모두 읽고 저장된 원문 및 사용자 가정에서 검토 요청을 복원한다.
fn original(root: &std::path::Path) -> (Value, Value, Value)
{
    let project = open_copy(ENVIRONMENT, root, "Rust 프로젝트",
        "cbd86b42217e7f81505d0ae2b2ba090053d3e5be551630c7cbc5ff195c777dd2");
    let revision = Uuid::parse_str("faee384b-04da-4cfe-a768-45c10be5b533").unwrap();
    let base = project.read_revision(revision).unwrap();
    assert_eq!(project.saved_revision().to_string(), "d6966408-f677-4e71-bad2-4a6f1eddbb9d");
    let saved = project.read_revision(project.saved_revision()).unwrap();
    let record = &saved["extensions"][ORIGIN_KEY]["instances"][0];
    let card = &record["card"];
    assert_eq!(record["id"], "6b026dcf-95c0-4228-9c90-a6d29633fdc8");
    assert_eq!(record["base_revision"], json!(revision));
    assert_eq!(card["template_id"], MONOPOLE);
    assert_eq!(card["evidence"]["sha256"], "3d096d85e2a57ce999a8f6c489f6b156b66cc03d5f25512ebb59b3465da7ccb5");
    let seed = &record["initial_estimate"]["request"];
    assert_eq!(seed["assumption"], "문헌 조건에 한정한 시작 길이 대조");
    let request = json!({"expected_revision":revision, "instance_id":record["id"], "mode":record["mode"],
        "template":{"template_id":card["template_id"], "version":card["version"], "content_hash":card["content_hash"]},
        "binding":record["binding"], "explicit_inputs":record["requested_inputs"], "port":record["port_recipe"],
        "target_refs":[], "seed":seed});
    (base, request, record.clone())
}

/// @brief 사용자 원문 치수와 가정을 바꾸지 않고 각 초기식의 길이와 승인된 적용 해시를 확인한다.
#[test]
#[ignore = "436 G001 초기식의 저장 전후 승인 사본이 필요합니다."]
fn recorded_d11_input_reproduces_all_four_estimates_and_the_approved_geometry()
{
    let root = tempfile::tempdir().unwrap();
    let (base, mut input, approved) = original(root.path());
    let path = root.path().join("초기식 재계산");
    let mut project = Project::create(&path, &base).unwrap();
    let initial = project.saved_revision();
    let state = fs::read(path.join("state.json")).unwrap();
    for (recipe, expected) in [
        ("ideal_quarter_wave", 30.591067142857142),
        ("nwp008_base", 22.943300357142856),
        ("nwp008_trim20", 27.531960428571427),
        ("nwp008_trim30", 29.826290464285716),
    ]
    {
        input["seed"]["recipe_id"] = json!(recipe);
        let review = project.preview_desktop_template(&input).unwrap();
        assert_eq!(review["can_apply"], true, "{}", review["issues"]);
        let estimate = &review["initial_estimate"];
        assert_eq!(estimate["request"], input["seed"]);
        assert_eq!(estimate["recipe"]["id"], recipe);
        assert_eq!(estimate["source_rounded_length_mm"].as_f64(), Some(23.0));
        assert_eq!(estimate["length"]["status"], "estimated");
        assert!((estimate["length"]["value_si"].as_f64().unwrap() * 1000.0 - expected).abs() < 1e-12);
        assert_eq!(estimate["conditions_verified"], false);
        assert_eq!(review["generation"]["analysis"], "not_performed");
        assert_eq!(review["generated_ids"]["geometry"].as_array().unwrap().len(), 1);
        if recipe == "nwp008_trim30"
        {
            assert_eq!(review["preview_hash"], REVIEW);
            assert_eq!(*estimate, approved["initial_estimate"]);
        }
    }
    input["preview_hash"] = json!(REVIEW);
    let command = Uuid::new_v4();
    let mut changed = input.clone();
    changed["seed"]["assumption"] = json!("검토 이후 변경된 가정");
    assert!(matches!(project.apply_desktop_template(command, &changed), Err(Error::Conflict(_))));
    for (frequency, code) in [("2e-300", "E_UNIT"), ("1e308", "E_GEOMETRY")]
    {
        changed["seed"]["recipe_id"] = json!("ideal_quarter_wave");
        changed["seed"]["frequency"] = json!({"value":frequency, "unit":"Hz"});
        let report = project.preview_desktop_template(&changed).unwrap();
        assert_eq!(report["can_apply"], false);
        assert_eq!(report["issues"][0]["code"], code);
        assert!(report["preview_hash"].is_null());
        assert!(matches!(project.apply_desktop_template(command, &changed), Err(Error::TemplateBlocked(_))));
    }
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    let receipt = project.apply_desktop_template(command, &input).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let reopened = Project::open(&path).unwrap();
    let document = reopened.read_revision(reopened.saved_revision()).unwrap();
    assert_eq!(document["extensions"][ORIGIN_KEY]["instances"][0], approved);
    assert_eq!(document["geometry"], approved["objects"]["geometry"]);
    for key in ["board", "stackup", "materials", "ports", "targets", "analysis_definitions", "measurement_sets"]
    {
        assert_eq!(document[key], base[key], "{key}");
    }
    assert_eq!(reopened.read_revision(initial).unwrap(), base);
}

/// @brief 문헌과 직접 입력을 같은 개정의 별도 프로젝트에서 적용하고 각각의 입력 출처를 대조한다.
#[test]
#[ignore = "436 G001 초기식의 입력 전 승인 사본이 필요합니다."]
fn recorded_d11_input_keeps_explicit_user_dimensions_distinct_from_the_card()
{
    let root = tempfile::tempdir().unwrap();
    let (base, mut input, approved) = original(root.path());
    input["mode"] = json!("explicit_geometry");
    input.as_object_mut().unwrap().remove("seed");
    for (name, length, width) in [("reference", 0.023, 0.0015), ("modified", 0.024, 0.0016)]
    {
        let path = root.path().join(name);
        let mut project = Project::create(&path, &base).unwrap();
        input.as_object_mut().unwrap().remove("preview_hash");
        let values = &mut input["explicit_inputs"];
        if name == "reference"
        {
            values["length"] = json!({"source":"card"});
            values["width"] = json!({"source":"card"});
        }
        else
        {
            values["length"] = json!({"value":"24", "unit":"mm"});
            values["width"] = json!({"value":"1.6", "unit":"mm"});
        }
        let review = project.preview_desktop_template(&input).unwrap();
        assert_eq!(review["generation"]["geometry"]["source_dimensions"], name);
        assert!(review["initial_estimate"].is_null());
        input["preview_hash"] = review["preview_hash"].clone();
        let receipt = project.apply_desktop_template(Uuid::new_v4(), &input).unwrap();
        project.save(receipt.new_revision).unwrap();
        drop(project);
        let reopened = Project::open(&path).unwrap();
        let document = reopened.read_revision(reopened.saved_revision()).unwrap();
        let record = &document["extensions"][ORIGIN_KEY]["instances"][0];
        assert_eq!(record["card"], approved["card"]);
        assert_eq!(record["requested_inputs"], input["explicit_inputs"]);
        for (key, expected) in [("length", length), ("width", width)]
        {
            let field = &record["inputs"][key];
            assert_eq!(field["value_si"].as_f64(), Some(expected));
            let source = &approved["card"]["reference_inputs"][key]["quantity"];
            assert_eq!(field["source_refs"], source["source_refs"]);
            if name == "modified"
            {
                assert_eq!(field["status"], "user_entered");
            }
            else
            {
                assert_eq!(field, source);
            }
        }
    }
}
