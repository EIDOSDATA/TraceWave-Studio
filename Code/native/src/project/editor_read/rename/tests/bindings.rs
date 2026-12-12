//! @brief 매개변수의 표시 이름과 표현식에 저장한 변수 식별자를 구분한다.

use super::*;

/// @brief 입력과 파생 매개변수의 이름을 차례로 바꿔도 수식 원문과 UUID 및 출처는 그대로다.
#[test]
fn expressions_keep_original_bindings_when_both_parameters_are_renamed()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("원문과 결합");
    let mut project = Project::create(&path, &connected()).unwrap();
    let derived = Uuid::from_u128(2706);
    let created = project.apply_desktop_properties(project.head(), Uuid::new_v4(), b"test.new_parameter",
        &json!({"kind":"new_parameter","id":derived}), &json!({
            "name":"두 배 폭","mode":"expression","expression":"선폭 * 2","bindings":{"선폭":PARAMETER}
        })).unwrap();
    let before = created.new_revision;
    let original = project.read_revision(before).unwrap();
    let mut expected = original["parameters"].clone();
    let key = derived.to_string();
    assert_eq!(expected[&key]["expression"]["bindings"], json!({"선폭":PARAMETER}));
    assert_eq!(expected[&key]["expression"]["dependencies"], json!([PARAMETER]));
    assert_eq!(expected[&key]["quantity"]["source_refs"], json!(["원본 선폭"]));
    assert_eq!(expected[&key]["quantity"]["value_si"], json!(0.001));

    for (id, name) in [(PARAMETER, "설계 기준 폭"), (derived, "확장된 폭")]
    {
        let receipt = project.apply_desktop_object_name(project.head(), Uuid::new_v4(), "parameter", id, name).unwrap();
        expected[id.to_string()]["name"] = json!(name);
        let current = project.read_revision(receipt.new_revision).unwrap();
        assert_eq!(current["parameters"], expected);
        assert_eq!(current["geometry"], original["geometry"]);
    }
    project.save(project.head()).unwrap();
    drop(project);
    let reopened = Project::open(&path).unwrap();
    let saved = reopened.read_revision(reopened.saved_revision()).unwrap();
    assert_eq!(saved["parameters"], expected);
    assert_eq!(reopened.read_revision(before).unwrap(), original);
}
