//! @brief 표시 경로가 같아도 미확인 선택을 저장하지 않고, 자동 복원과 명시 선택을 구별한다.

use super::{Checked, DesktopRuntimeCheck, DesktopRuntimePaths};

/// @brief 실제 작업자를 실행하지 않고 확인 시각과 응답만 구별하는 입력이다.
fn inspected(cad: Option<&str>, openems: Option<&str>) -> DesktopRuntimeCheck
{
    DesktopRuntimeCheck
    {
        cad: cad.map(str::to_owned).ok_or_else(|| "CAD 응답 없음".to_owned()),
        openems: openems.map(str::to_owned).ok_or_else(|| "해석 응답 없음".to_owned()),
        checked_at: "검수 시각".to_owned(),
    }
}

/// @brief 명시 선택과 자동 선택이 같은 파일로 해석되어도 검사는 공유하지 않는다.
#[test]
fn same_location_is_not_the_same_selection()
{
    let automatic = DesktopRuntimePaths::default();
    let explicit = DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: None };
    let review = Checked
    {
        selection: explicit.clone(),
        effective: explicit.clone(),
        response: inspected(Some("OCCT"), None),
    };
    assert!(review.matches(&explicit, &explicit));
    assert!(!review.matches(&automatic, &explicit));
    assert!(!review.matches(&explicit, &automatic));
    assert!(review.acceptable(&automatic, &review.response));
    assert!(!review.acceptable(&explicit, &review.response));
}

/// @brief 두 파일을 바꿀 때 한쪽 실패 또는 검사 사이 버전 변경으로 설정이 저장되지 않는다.
#[test]
fn changed_workers_need_the_same_successful_response_before_save()
{
    let previous = DesktopRuntimePaths::default();
    let draft = DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: Some("openEMS.exe".into()) };
    let review = Checked
    {
        selection: draft.clone(),
        effective: draft,
        response: inspected(Some("OCCT 7.9.3"), Some("openEMS 0.37.0")),
    };
    assert!(review.acceptable(&previous, &review.response));
    assert!(!review.acceptable(&previous, &inspected(None, Some("openEMS 0.37.0"))));
    assert!(!review.acceptable(&previous, &inspected(Some("OCCT 7.9.3"), None)));
    assert!(!review.acceptable(&previous, &inspected(Some("OCCT 7.9.4"), Some("openEMS 0.37.0"))));
}

/// @brief 사용할 수 없어진 경로의 자동 검색 복원은 명시 파일의 연결 성공을 꾸며내지 않는다.
#[test]
fn restoring_automatic_lookup_never_marks_a_worker_ready()
{
    let saved = DesktopRuntimePaths { cad: Some("이전.exe".into()), openems: None };
    let automatic = Checked
    {
        selection: DesktopRuntimePaths::default(),
        effective: DesktopRuntimePaths::default(),
        response: inspected(None, None),
    };
    assert!(automatic.acceptable(&saved, &automatic.response));
    assert!(automatic.response.cad.is_err());
}

/// @brief 자동 검색 위치 변경과 새 파일의 응답 변경을 작업자별로 정확히 안내한다.
#[test]
fn save_review_names_the_workers_that_changed()
{
    let previous = DesktopRuntimePaths::default();
    let review = Checked
    {
        selection: DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: None },
        effective: DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: Some("기본.exe".into()) },
        response: inspected(Some("OCCT"), Some("openEMS")),
    };
    let changed = DesktopRuntimePaths { cad: Some("cad.exe".into()), openems: Some("다른.exe".into()) };
    let failed = inspected(None, Some("openEMS"));
    assert_eq!(review.changed_workers(&previous, &review.effective, &failed), Some("CAD"));
    assert_eq!(review.changed_workers(&previous, &changed, &review.response), Some("openEMS"));
    assert_eq!(review.changed_workers(&previous, &changed, &failed), Some("CAD와 openEMS"));
    assert_eq!(review.changed_workers(&previous, &review.effective, &review.response), None);
}
