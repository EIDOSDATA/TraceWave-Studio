//! @brief 설계 이름과 계산 입력을 구분하고 다른 실행의 핀과 변조된 파일을 거부한다.

use super::{Value, json, physical, row};
use crate::project::recorded_fixture::open_copy;
use std::fs;

/// @brief 표시 이름·출처와 UUID가 바뀌어도 실제 사용된 좌표와 물성만 비교한다.
#[test]
fn compares_consumed_values_and_preserves_unknowns()
{
    let document = json!({
        "board":{"outline":{"kind":"rectangle","width":{"parameter_id":"width"},
            "height":{"dimension":"length","value_si":0.01}}},
        "parameters":{"width":{"quantity":{"dimension":"length","value_si":0.03}}},
        "stackup":[{"role":"dielectric","z_min":{"dimension":"length","value_si":0.0},
            "thickness":{"dimension":"length","value_si":0.001}}],
        "environment":[]
    });
    let case = json!({
        "ports":[{"id":"a","name":"급전","axis":2,"resistance_ohm":50,"reference_plane":"하부",
            "start_mm":[1,1,0],"stop_mm":[1,1,1]}],
        "properties":[{"model":"dielectric","epsilon_r":3.2,"conductivity_s_m":0,
            "start_mm":[0,0,0],"stop_mm":[30,10,1]}]
    });
    let mut other = document.clone();
    other["parameters"]["width"]["quantity"]["source_refs"] = json!(["다른 출처"]);
    other["board"]["name"] = json!("다른 이름");
    assert_eq!(physical::board(&document, &case), physical::board(&other, &case));
    other["parameters"]["width"]["quantity"]["value_si"] = json!(0.031);
    assert_ne!(physical::board(&document, &case), physical::board(&other, &case));
    assert_eq!(physical::environment(&document).unwrap().0, json!([]));
    other["environment"] = json!([{"id":"case"}]);
    assert!(physical::environment(&other).is_none());
    assert!(physical::environment(&Value::Null).is_none());

    let mut changed = case.clone();
    changed["ports"][0]["id"] = json!("b");
    changed["ports"][0]["name"] = json!("급전 변경");
    assert_eq!(physical::ports(&case), physical::ports(&changed));
    changed["ports"][0]["start_mm"][0] = json!(2);
    assert_ne!(physical::ports(&case), physical::ports(&changed));
    changed["properties"][0]["conductivity_s_m"] = json!(0.003);
    assert_ne!(physical::materials(&case), physical::materials(&changed));
    assert_eq!(physical::board(&document, &case), physical::board(&document, &changed));
    changed["properties"][0]["epsilon_r"] = Value::Null;
    assert_eq!(row(physical::materials(&changed), "물성 미정"), json!({"display":"물성 미정","value":null}));
    assert!(physical::ports(&changed).is_some());
}

/// @brief 같은 입력 개정에서 격자를 달리한 두 실행의 실제 입력을 임시 사본 안에서만 대조한다.
#[test]
#[ignore = "TRACEWAVE_D22_CUT에 격자 방사 연구 승인 사본이 필요합니다."]
fn recorded_installation_inputs_keep_the_frozen_case()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_D22_CUT", root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let state = fs::read(project.root.join("state.json")).unwrap();
    let [a, b] = ["393874f0-eda9-43a6-a51b-5002e63d7fdb", "dc73a065-7fa8-40d9-9b8a-8144bc7da59b"].map(|id|
    {
        let source = json!({"kind":"solver","artifact_id":id});
        let detail = project.describe_result(&source).unwrap();
        let data = project.installation_inputs(&source, &detail["pin"]).unwrap();
        assert_eq!(data["revision_id"], "1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1");
        assert_eq!(data["board"]["display"], "30 × 10 mm · 3층");
        assert_eq!(data["ports"]["display"], "1번 50 Ω · x=5.0 mm");
        assert_eq!(data["materials"]["display"], "εr 3.2 · σ 0 S·m⁻¹ · 도전 시트 4개");
        assert_eq!(data["materials"]["value"][0]["conductivity_s_m"], 58_000_000.0);
        assert_eq!(data["environment"]["value"], json!([]));
        data
    });
    for field in ["board", "ports", "materials", "environment"]
    {
        assert_eq!(a[field], b[field]);
    }
    assert!(project.installation_inputs(&a["source"], &b["pin"]).is_err());
    let run = a["source"]["artifact_id"].as_str().unwrap();
    let case = project.root.join("runs").join(run).join("case.json");
    let mut bytes = fs::read(&case).unwrap();
    bytes.push(b' ');
    fs::write(&case, bytes).unwrap();
    assert!(project.installation_inputs(&a["source"], &a["pin"]).is_err());
    assert!(project.installation_inputs(&b["source"], &b["pin"]).is_ok());
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}
