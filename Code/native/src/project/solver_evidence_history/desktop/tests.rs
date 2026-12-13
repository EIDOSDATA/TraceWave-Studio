//! @brief 같은 도체가 가진 실제 사유, 두 개정의 채택 원문과 공개 조회 형식의 불변성을 검사한다.

use super::*;
use crate::project::recorded_fixture::open_copy;

/// @brief 공백은 원문대로 보존하고 취소, 모호한 출처와 미기록에는 사유를 만들어 넣지 않는다.
#[test]
fn history_reason_is_specific_to_the_edit()
{
    let read = |record: &Value| reason(Some(&CommandLink::Original { id: Uuid::from_u128(1), record }));
    let mut record = json!({"precision_editor":{"reason":"  시험 도체 간격  "}});
    assert_eq!(read(&record).as_deref(), Some("  시험 도체 간격  "));
    record["history_action"] = json!({"direction":"undo"});
    assert_eq!(read(&record), None);
    record["history_action"] = Value::Null;
    record["pcb_editor"] = json!({"reason":"다른 작업"});
    assert_eq!(read(&record), None);
    assert_eq!(read(&json!({"reason":"최상위 메모"})), None);
    assert_eq!(reason(None), None);
}

/// @brief 원본 해시의 불일치를 채택 유지로 표시하거나 조회 시점의 값으로 덮어쓰지 않는다.
#[test]
fn changed_origin_is_not_reported_as_preserved()
{
    let id = Uuid::from_u128(7);
    let mut before = json!({"geometry":[{"id":id, "name":"이전"}]});
    let after = json!({"geometry":[{"id":id, "name":"변경"}]});
    let details = context(&before, &after, id, 3, None).unwrap();
    assert_eq!(details["position"], 3);
    assert_eq!(details["before_name"], "이전");
    assert_eq!(details["after_name"], "변경");
    assert!(details["after_origin_hash"].is_null());
    before["extensions"] = json!({"rfad.template-origin":{"schema":"invalid","instances":[]}});
    assert!(context(&before, &after, id, 3, None).is_err());
}

/// @brief 네 변경과 원호의 31개 부모 구간을 재검사하고 공개 결과용 이력에는 화면 정보가 없어야 한다.
#[test]
#[ignore = "TRACEWAVE_UI24_HISTORY에 시안 80 도체와 원호의 저장 사본이 필요합니다."]
fn desktop_origin_and_page_bounds_do_not_modify_solver_history()
{
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    for name in ["시안80 도체 이력", "시안80 이전 이력"]
    {
        std::fs::create_dir(root.join(name)).unwrap();
    }
    let project = open_copy("TRACEWAVE_UI24_HISTORY", root, "시안80 도체 이력/Rust 프로젝트",
        "f7a26f343a3f007bd8f6090edeae80bf0d7182294a1a398a08511aa8b81f8272");
    let id = Uuid::parse_str("48fcbc62-a5c0-54b1-a24e-eec2d46b795e").unwrap();
    let head = project.head();
    let history = project.desktop_geometry_history(head, id, 0).unwrap();
    let original = "679bfa183a253758d0f6a21aeaa8fe89dc45a05bcfe6cebb97c536e3d038817f";
    assert_eq!(history["examined"], 4);
    for index in 0..4
    {
        let context = &history["rows"][index]["desktop"];
        assert_eq!(context["after_origin_hash"], original);
        assert_eq!(context["before_origin_hash"].is_null(), index == 3);
        assert!(context["reason"].is_null());
    }
    let public = project.solver_edit_history(&project.read_revision(head).unwrap(), id, 0).unwrap();
    assert!(public.get("examined").is_none());
    assert!(public["rows"][0].get("desktop").is_none());
    let arc = open_copy("TRACEWAVE_UI24_HISTORY", root, "시안80 이전 이력/Rust",
        "a39c19d00044d15aef06df180f9211223eed41f82e50916c30e7007b57b35601");
    let id = Uuid::parse_str("1e77bf97-8129-4029-b20f-7519810a7e2c").unwrap();
    for (offset, examined) in [(0, 12), (12, 12), (24, 7)]
    {
        let page = arc.desktop_geometry_history(arc.head(), id, offset).unwrap();
        assert_eq!(page["offset"], offset);
        assert_eq!(page["examined"], examined);
    }
}
