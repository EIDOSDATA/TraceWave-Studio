//! @brief 현재 경로의 작업자 응답이 후보나 이전 설치 결과와 섞이지 않는지 확인한다.

use super::{Applied, DesktopRuntimeCheck, DesktopRuntimePaths, Outcome, components::{self, status}};

/// @brief 파일이나 실행 환경을 건드리지 않고 서로 다른 경로 조합을 만든다.
fn paths(name: &str) -> DesktopRuntimePaths
{
    DesktopRuntimePaths { cad: Some(name.into()), openems: Some("해석 작업자".into()) }
}

/// @brief 작업자별 실패와 응답을 별도의 검사 시각으로 구분한다.
fn result(time: &str, cad: Result<&str, &str>) -> DesktopRuntimeCheck
{
    DesktopRuntimeCheck
    {
        checked_at: time.to_owned(),
        cad: cad.map(str::to_owned).map_err(str::to_owned),
        openems: Ok("해석 응답".to_owned()),
    }
}

/// @brief 검사 전과 성공 후에도 프로그램 응답만으로 해석이나 물리 정확도를 보장하지 않는다.
#[test]
fn local_executable_probe_is_separate_from_measurement_and_simulation()
{
    let before = components::guidance(false, None);
    let success = result("응답", Ok("형상 유효"));
    let after = components::guidance(false, Some(&success));
    for message in [&before, &after]
    {
        assert!(message.contains("이 PC에서 CAD와 openEMS 실행 파일의 경로와 응답"));
        assert!(message.contains("계측기는 필요 없습니다"));
    }
    assert!(before.contains(super::Scope::Active.caption()));
    assert!(!before.contains("응답했습니다"));
    assert!(after.contains("응답했습니다"));
    assert!(after.contains("실제 설계 검증은 프로젝트에서"));
    for limit in ["응답과 버전 확인", "FDTD 해석 미수행", "물리 정확도 미평가", "자동 설치 없음"]
    {
        assert!(components::SCOPE.contains(limit));
    }
}

/// @brief 파일 없음만 요약하고 접근 거절 등 원인이 다른 오류의 안내를 보존한다.
#[test]
fn missing_file_summary_preserves_other_failures()
{
    let missing = "실행 파일을 찾을 수 없습니다. 지정된 파일을 찾을 수 없습니다. (os error 2)";
    let denied = "실행 파일을 찾을 수 없습니다. 액세스가 거부되었습니다. (os error 5)";
    assert_eq!(components::error_summary(missing), "실행 파일을 찾을 수 없습니다.");
    assert_eq!(components::error_summary(denied), denied);
    assert_eq!(components::error_summary("다른 경로 (os error 2)"), "다른 경로 (os error 2)");
}

/// @brief 한 작업자의 실패를 다른 작업자의 성공으로 가리지 않고 같은 경로에서 재검사한다.
#[test]
fn retry_replaces_only_the_previous_applied_response()
{
    let mut applied = Applied::default();
    let paths = paths("실제 작업자");
    assert_eq!(status(applied.response(&paths)), "적용 경로 · 연결 검사 대기");
    applied.record(&paths, &result("첫 검사", Err("경로 오류")), &Outcome::Active);
    let first = applied.response(&paths).unwrap();
    assert!(status(Some(first)).contains("확인이 필요한"));
    assert_eq!(first.openems.as_deref().unwrap(), "해석 응답");
    applied.record(&paths, &result("재검사", Ok("형상 유효")), &Outcome::Active);
    let next = applied.response(&paths).unwrap();
    assert_eq!(next.checked_at, "재검사");
    assert!(status(Some(next)).contains("두 작업자 응답 확인"));
}

/// @brief 미적용 후보가 적용 경로와 같아도 기존 실패와 원래 검사 시각을 유지한다.
#[test]
fn candidate_and_failed_save_cannot_replace_applied_status()
{
    let mut applied = Applied::default();
    let active = paths("작업자");
    applied.record(&active, &result("첫 검사", Err("경로 오류")), &Outcome::Active);
    applied.record(&active, &result("후보", Ok("후보 응답")), &Outcome::Candidate);
    applied.record(&active, &result("저장 충돌", Ok("저장 전 응답")), &Outcome::Rejected("저장 충돌".to_owned()));
    let checked = applied.response(&active).unwrap();
    assert_eq!(checked.checked_at, "첫 검사");
    assert_eq!(checked.cad.as_deref().unwrap_err(), "경로 오류");
}

/// @brief 다른 경로는 저장이 끝나고 그 경로가 적용된 때에만 실제 응답을 노출한다.
#[test]
fn saved_check_requires_the_same_applied_paths()
{
    let mut applied = Applied::default();
    let original = paths("이전 작업자");
    let changed = paths("새 작업자");
    applied.record(&original, &result("원래 검사", Ok("원래 응답")), &Outcome::Active);
    applied.record(&changed, &result("후보 검사", Ok("후보 응답")), &Outcome::Candidate);
    assert!(applied.response(&changed).is_none());
    assert_eq!(applied.response(&original).unwrap().checked_at, "원래 검사");
    applied.record(&changed, &result("저장 전 재검사", Ok("새 응답")), &Outcome::Saved);
    assert!(applied.response(&original).is_none());
    assert_eq!(applied.response(&changed).unwrap().cad.as_deref().unwrap(), "새 응답");
}

/// @brief 두 종류의 경로에서 확인해야 할 작업자와 아직 실행하지 않은 검사를 구분한다.
#[test]
fn worker_failure_is_named_for_both_probe_targets()
{
    let mut check = result("후보", Err("응답 없음"));
    assert!(components::candidate_status(None).contains("대기"));
    for (cad_ok, engine_ok, worker) in [(false, true, "CAD"), (true, false, "openEMS"), (false, false, "CAD와 openEMS")]
    {
        check.cad = cad_ok.then(String::new).ok_or_else(String::new);
        check.openems = engine_ok.then(String::new).ok_or_else(String::new);
        let note = components::guidance(false, Some(&check));
        assert!(note.contains("경로와 연결"));
        assert!(note.contains("설계 편집과 저장 결과 조회"));
        assert!(!note.contains("응답했습니다"));
        let active = status(Some(&check));
        let draft = components::candidate_status(Some(&check));
        assert!(active.starts_with("적용 경로") && active.ends_with(worker));
        assert!(draft.starts_with("미적용 후보 경로") && draft.ends_with(worker));
    }
}

/// @brief 자동 탐색 위치가 돌아와도 원래 검사 시각을 현재 결과로 되살리지 않는다.
#[test]
fn changed_lookup_waits_for_a_fresh_applied_probe()
{
    let mut applied = Applied::default();
    let original = paths("설치 위치");
    let other = paths("같은 폴더");
    applied.record(&original, &result("첫 검사", Ok("설치")), &Outcome::Active);
    applied.expire();
    applied.record(&other, &result("후보 검사", Ok("후보")), &Outcome::Candidate);
    assert!(applied.changed);
    assert!(applied.response(&original).is_none());
    assert!(applied.response(&other).is_none());
    let note = components::guidance(applied.changed, applied.response(&original));
    assert!(note.contains("적용 경로 검사를 다시 실행"));
    assert!(!note.contains("응답했습니다"));
    applied.record(&original, &result("복구 검사", Ok("설치")), &Outcome::Active);
    assert!(!applied.changed);
    assert_eq!(applied.response(&original).unwrap().checked_at, "복구 검사");
}
