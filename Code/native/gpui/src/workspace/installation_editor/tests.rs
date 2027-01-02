//! @brief 창과 장비 없이 설치 조건 입력에서 검토·적용·저장까지 실제 프로젝트로 검증한다.

use super::details::{missing, part_status};
use super::model::{Source, field};
use serde_json::{Value, json};
use std::path::PathBuf;
use tracewave_core::Project;
use uuid::Uuid;

const ACTIVE: Uuid = Uuid::from_u128(101);
const OTHER: Uuid = Uuid::from_u128(102);

/// @brief 시험이 만든 독립 프로젝트만 닫힌 뒤 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// @brief 같은 이름의 시나리오 두 개를 넣고 활성 항목을 두 번째에 둔다.
fn project() -> (Folder, Project)
{
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    document["extensions"]["rfad.physical_setup"] = json!({
        "schema": "rfad.physical-setup/0.1",
        "stack": null, "surfaces": [], "parts": [], "active_scenario_id": ACTIVE,
        "scenarios": [
            {"id": OTHER, "name": "설치 환경", "source_refs": ["도면 B"]},
            {"id": ACTIVE, "name": "설치 환경", "source_refs": ["도면 A"]},
        ]
    });
    let path = std::env::temp_dir().join(format!("tracewave-installation-{}", Uuid::new_v4()));
    let project = Project::create(&path, &document).unwrap();
    (Folder(path), project)
}

/// @brief 같은 이름의 후보라도 선택한 ID만 열고 오래된 개정과 없는 ID에서 활성 환경으로 건너뛰지 않는다.
#[test]
fn candidate_conditions_follow_the_selected_id_and_saved_revision()
{
    let (_folder, mut project) = project();
    let revision = project.saved_revision();
    let source = Source::for_candidate(&project, revision, OTHER).unwrap();
    assert_eq!(source.scenario, OTHER);
    assert_eq!(source.selection["active_scenario_id"], json!(ACTIVE));
    assert_eq!(source.selection["source_refs"], json!(["도면 B"]));
    assert!(Source::for_candidate(&project, revision, Uuid::new_v4()).is_err());
    assert!(Source::for_candidate(&project, Uuid::new_v4(), OTHER).is_err());
    assert_eq!(project.history_status().undo_count, 0);
    let mut fields = source.fields.clone();
    fields.values.insert("temperature", "23.5".to_owned());
    fields.reason = "비활성 환경의 온도 확인".to_owned();
    let review = source.review(&project, fields.clone()).unwrap();
    let applied = review.apply(&mut project, &fields).unwrap();
    assert!(Source::for_candidate(&project, revision, OTHER).is_err());
    assert!(Source::for_candidate(&project, applied, OTHER).is_err());
    project.save(applied).unwrap();
    assert!(Source::for_candidate(&project, revision, OTHER).is_err());
    let saved = Source::for_candidate(&project, applied, OTHER).unwrap();
    assert_eq!(saved.fields.values["temperature"], "23.5");
    assert_eq!(saved.selection["active_scenario_id"], json!(ACTIVE));
}

/// @brief 온도 표시 자릿수와 지수 표기는 유지하되 실제 변경한 습도와 교정 문구로 복귀한다.
#[test]
fn review_skips_equivalent_temperature_when_locating_the_first_change()
{
    let (_folder, mut project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let mut entered = source.fields.clone();
    entered.values.insert("temperature", "23.5".to_owned());
    entered.reason = "기준 온도".to_owned();
    let first = source.review(&project, entered.clone()).unwrap();
    let revision = first.apply(&mut project, &entered).unwrap();
    project.save(revision).unwrap();
    let saved = Source::open(&project, Some(OTHER)).unwrap();
    for (temperature, humidity, expected) in [
        ("23.5000", "0", "humidity"),
        ("2.35e1", "", "measurement_calibration"),
        ("23.5001", "37.25", "temperature"),
    ]
    {
        let mut values = saved.fields.clone();
        values.reason = "시험 조건".to_owned();
        values.values.insert("temperature", temperature.to_owned());
        values.values.insert("humidity", humidity.to_owned());
        values.values.insert("measurement_calibration", "미정".to_owned());
        let review = saved.review(&project, values).unwrap();
        assert_eq!(review.first_change(&saved), Some(expected));
        assert_eq!(review.fields.values["temperature"], temperature);
    }
    assert_eq!(project.head(), revision);
}

/// @brief 이탈 확인에서 직접 쓴 미정과 공란을 구분하고 잘못된 수치도 원문을 유지한다.
#[test]
fn unsaved_values_show_units_and_the_destination()
{
    let (_folder, project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let mut draft = source.fields.clone();
    draft.values.insert("humidity", "100.010".to_owned());
    draft.values.insert("orientation", "미정".to_owned());
    draft.reason = "습도 확인".to_owned();
    let rows = source.comparisons(&draft);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1, "미정");
    assert_eq!(rows[0].2, "“미정” (직접 입력)");
    assert_eq!(rows[1], ("습도 (%)".to_owned(), "미정".to_owned(), "100.010".to_owned()));
    let target = source.destination(super::departure::Departure::Select(ACTIVE));
    assert!(target.contains("설치 환경") && target.contains(&ACTIVE.to_string()));
}

/// @brief 범위·수치 변환·문자열·필수 사유 오류가 각각 실제 입력 위치를 가리킨다.
#[test]
fn rejected_entries_identify_the_original_input()
{
    let (_folder, project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    for (key, value) in [
        ("humidity", "100.01"), ("humidity", "-0.01"), ("humidity", "1e-400"),
        ("temperature", "-273.151"), ("temperature", "23 °C"), ("temperature", "NaN"),
        ("orientation", "   "), ("name", ""), ("reason", " "),
    ]
    {
        let mut fields = source.fields.clone();
        fields.reason = "실내 습도 원문 대조".to_owned();
        if key == "reason"
        {
            fields.values.insert("humidity", "0".to_owned());
            fields.reason = value.to_owned();
        }
        else
        {
            fields.values.insert(key, value.to_owned());
        }
        let result = source.review(&project, fields);
        assert!(matches!(result, Err(tracewave_core::Error::FieldContext { path, .. }) if path == key), "{key} {value}");
    }
    assert_eq!(project.head(), source.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 최초 오류 순서와 영·미정 구분은 재검사 후에도 유지하고 빈 변경은 게시하지 않는다.
#[test]
fn correcting_one_field_exposes_the_next_without_changing_missing_values()
{
    let (_folder, project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let mut fields = source.fields.clone();
    fields.values.insert("humidity", "100.1".to_owned());
    fields.values.insert("temperature", "-300".to_owned());
    let rejected = |draft: &super::model::Fields|
    {
        match draft.changes(&source)
        {
            Err(tracewave_core::Error::FieldContext { path, .. }) => path,
            _ => panic!("거절한 항목의 위치가 없습니다."),
        }
    };
    assert_eq!(rejected(&fields), "temperature");
    fields.values.insert("temperature", "23.5".to_owned());
    assert_eq!(rejected(&fields), "humidity");
    fields.values.insert("humidity", "0".to_owned());
    assert_eq!(rejected(&fields), "reason");
    fields.reason = "습도 하한 확인".to_owned();
    let review = source.review(&project, fields.clone()).unwrap();
    assert_eq!(review.report["missing_required"], json!([]));
    assert_eq!(fields.changes(&source).unwrap()["humidity"], json!({"number": 0.0, "unit": "%"}));
    fields.values.insert("humidity", String::new());
    let empty = source.review(&project, fields.clone()).unwrap();
    assert_eq!(empty.report["missing_required"], json!(["humidity"]));
    fields.values.insert("temperature", String::new());
    assert!(matches!(fields.changes(&source), Err(tracewave_core::Error::Conflict(_))));
    assert_eq!(project.head(), project.saved_revision());
}

/// @brief 미정값과 범위 오류, 영으로 반올림되는 입력 및 검토 후 변경을 구별한다.
#[test]
fn missing_or_invalid_values_do_not_change_the_revision()
{
    let (_folder, mut project) = project();
    let source = Source::open(&project, None).unwrap();
    assert_eq!(source.scenario, ACTIVE);
    assert_eq!(source.report["missing"].as_array().unwrap().len(), 6);
    assert_eq!(source.report["missing_required"], json!(["temperature", "humidity"]));
    assert!(Source::open(&project, Some(Uuid::new_v4())).is_err());
    let mut fields = source.fields.clone();
    fields.reason = "실장 환경 검토".to_owned();
    assert!(source.review(&project, fields.clone()).is_err());
    for (key, value) in [
        ("humidity", "100.01"), ("humidity", "-0.01"), ("humidity", "1e-400"),
        ("temperature", "-273.151"), ("temperature", "NaN"), ("temperature", "-1e-400"),
        ("temperature", "23.5 °C"), ("orientation", "   "), ("name", ""),
    ]
    {
        let mut invalid = fields.clone();
        invalid.values.insert(key, value.to_owned());
        assert!(source.review(&project, invalid).is_err(), "{key} {value}");
    }
    fields.values.insert("humidity", "0".to_owned());
    fields.values.insert("temperature", "-273.15".to_owned());
    let review = source.review(&project, fields.clone()).unwrap();
    assert_eq!(missing(&review.report, "missing_required"), "없음");
    fields.reason.clear();
    assert!(review.apply(&mut project, &fields).is_err());
    assert!(source.review(&project, fields).is_err());
    assert_eq!(project.head(), source.revision);
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 비활성 환경 변경은 활성 환경과 과거 개정을 보존하고 재전송 시 원래 영수증을 돌려준다.
#[test]
fn review_apply_save_and_replay_target_only_the_selected_scenario()
{
    let (folder, mut project) = project();
    let active = Source::open(&project, None).unwrap();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let before = project.read_revision(source.revision).unwrap();
    let mut fields = source.fields.clone();
    for (key, value) in [
        ("name", "케이스 배치 검토"), ("environment", "실내"), ("orientation", "기판 윗면 +Z"),
        ("temperature", "23.5"), ("fabrication_mounting", "급전 커넥터 수평 실장"),
    ]
    {
        fields.values.insert(key, value.to_owned());
    }
    fields.reason = "시료 설치 기록".to_owned();
    let review = source.review(&project, fields.clone()).unwrap();
    assert_eq!(review.report["missing"], json!(["humidity", "measurement_calibration"]));
    assert_eq!(missing(&review.report, "missing_required"), "습도 (%)");
    assert_eq!(project.head(), source.revision);
    let revision = review.apply(&mut project, &fields).unwrap();
    assert_ne!(revision, source.revision);
    assert_eq!(project.saved_revision(), source.revision);
    assert!(Source::open(&project, Some(OTHER)).is_err());
    project.save(revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&folder.0).unwrap();
    assert_eq!(review.apply(&mut reopened, &fields).unwrap(), revision);
    assert_eq!(reopened.history_status().undo_count, 1);
    assert_eq!(reopened.read_revision(source.revision).unwrap(), before);
    let current = Source::open(&reopened, None).unwrap();
    assert_eq!(current.scenario, ACTIVE);
    assert_eq!(current.report["fields"], active.report["fields"]);
    assert_eq!(current.report["source_refs"], active.report["source_refs"]);
    let saved = Source::open(&reopened, Some(OTHER)).unwrap();
    assert_eq!(saved.fields.values, fields.values);
    assert_eq!(saved.report["fields"], review.report["fields"]);
    assert_eq!(saved.report["source_refs"][0], "도면 B");
    assert!(saved.fields.reason.is_empty());
}

/// @brief 명시적 미정 전환은 사유를 추가하고 건드리지 않은 습도 영과 출처는 보존한다.
#[test]
fn clearing_one_value_keeps_the_other_quantity_and_its_sources()
{
    let (_folder, mut project) = project();
    let source = Source::open(&project, None).unwrap();
    let mut fields = source.fields.clone();
    fields.values.insert("temperature", "25".to_owned());
    fields.values.insert("humidity", "0".to_owned());
    fields.reason = "온습도 원문".to_owned();
    let revision = source.review(&project, fields.clone()).unwrap().apply(&mut project, &fields).unwrap();
    project.save(revision).unwrap();
    let saved = Source::open(&project, None).unwrap();
    let mut clear = saved.fields.clone();
    clear.values.insert("temperature", String::new());
    clear.reason = "온도 조건 철회".to_owned();
    let review = saved.review(&project, clear).unwrap();
    let temperature = field(&review.report, "temperature").unwrap();
    assert!(temperature["value"].is_null());
    assert_eq!(temperature["source_refs"].as_array().unwrap().len(), 2);
    assert_eq!(field(&review.report, "humidity"), field(&saved.report, "humidity"));
    assert_eq!(field(&review.report, "humidity").unwrap()["value"]["number"].as_f64(), Some(0.0));
    assert_eq!(review.report["missing_required"], json!(["temperature"]));
}

/// @brief 표시·출력·해석을 독립적으로 표시하고 지원하지 않는 포함 요청을 실제 해석으로 표시하지 않는다.
#[test]
fn unsupported_external_part_is_not_reported_as_an_em_input()
{
    let part = json!({"id": OTHER, "name": "외부 케이스", "visible": false,
        "include_in_export": true, "include_in_em": true});
    let selected = json!({"em_status": [{"section": "part", "id": OTHER, "reason": "unsupported_in_profile"}]});
    assert_eq!(part_status(&selected, &part), "외부 케이스 · 표시 제외 · STEP 포함 · 해석 제외 (미지원)");
}

/// @brief 취소한 후보 교체 요청과 같은 후보를 재설정하는 새 확인을 서로 바꾸지 않는다.
#[test]
fn cancelled_departure_does_not_consume_a_later_reset()
{
    use super::departure::{Departure, take_pending};
    let previous = Uuid::new_v4();
    let current = Uuid::new_v4();
    let mut pending = Some((Departure::Reset(OTHER), current));
    assert!(take_pending(&mut pending, previous).is_none());
    assert!(take_pending(&mut pending, current) == Some(Departure::Reset(OTHER)));
    assert!(take_pending(&mut pending, current).is_none());
}

/// @brief 같은 입력을 반복 검토하거나 습도를 고쳐 검토하면 각 검토의 명령을 별도로 발급한다.
#[test]
fn reviewing_again_has_a_distinct_command_even_on_the_same_candidate()
{
    let (_folder, project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let mut fields = source.fields.clone();
    fields.reason = "습도 원문 확인".to_owned();
    fields.values.insert("humidity", "0.0000".to_owned());
    let first = source.review(&project, fields.clone()).unwrap();
    let repeated = source.review(&project, fields.clone()).unwrap();
    fields.values.insert("humidity", "37.2500".to_owned());
    let corrected = source.review(&project, fields).unwrap();
    assert_ne!(first.command, repeated.command);
    assert_ne!(first.command, corrected.command);
    assert_eq!(project.head(), source.revision);
}

/// @brief 수치 영과 직접 적은 미정은 모두 미입력과 구별하고 좁은 창의 첫 두 행에서 대조한다.
#[test]
fn compact_review_prioritizes_changed_conditions_in_field_order()
{
    let (_folder, project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let mut fields = source.fields.clone();
    fields.reason = "측정 조건 확인".to_owned();
    fields.values.insert("humidity", "0.0000".to_owned());
    fields.values.insert("measurement_calibration", "미정".to_owned());
    let review = source.review(&project, fields).unwrap();
    assert_eq!(review.comparison_keys(&source, false), super::model::KEYS);
    assert_eq!(&review.comparison_keys(&source, true)[..2], &["humidity", "measurement_calibration"]);
    assert_eq!(review.first_change(&source), Some("humidity"));
}

/// @brief 동명 비활성 대상을 검토할 때 변경값 다음에 사유를 한 번 배치하고 나머지 조건은 유지한다.
#[test]
fn compact_review_groups_the_reason_with_only_actual_changes()
{
    let (_folder, project) = project();
    let source = Source::open(&project, Some(OTHER)).unwrap();
    let mut fields = source.fields.clone();
    fields.reason = "설치 습도 및 측정 교정 상태 문구 확인".to_owned();
    fields.values.insert("measurement_calibration", "미정".to_owned());
    for (humidity, expected) in [("", 1), ("0.0000", 2), ("37.2500", 2)]
    {
        fields.values.insert("humidity", humidity.to_owned());
        let review = source.review(&project, fields.clone()).unwrap();
        let order = review.comparison_keys(&source, true);
        let index = review.reason_position(&source, true);
        assert_eq!(index, expected);
        assert_eq!(order[index - 1], "measurement_calibration");
        assert_eq!(order[index], "name");
        assert_eq!(review.reason_position(&source, false), order.len());
        assert_eq!(review.fields.reason, fields.reason);
        assert_eq!(source.scenario, OTHER);
        assert_eq!(source.selection["active_scenario_id"], json!(ACTIVE));
    }
    assert_eq!(project.head(), source.revision);
}
