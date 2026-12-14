//! @brief 탭과 작업자 선택의 왕복에서 이전 명령이 다른 연결 검사를 시작하지 못하게 한다.

use super::{DesktopRuntimePaths, Probe, Scope};

/// @brief 실제 작업자를 호출하지 않고 두 명시 경로를 만든다.
fn paths(name: &str) -> DesktopRuntimePaths
{
    DesktopRuntimePaths { cad: Some(name.into()), openems: Some("openEMS".into()) }
}

/// @brief 같은 파일에 대한 후보와 적용 검사를 구별하고 변경한 후보의 실행을 막는다.
#[test]
fn request_requires_the_original_selection_and_effective_paths()
{
    let mut probe = Probe::new();
    let first = paths("OCCT");
    let next = paths("다른 작업자");
    let active = probe.request(&first, None);
    let candidate = probe.request(&first, Some(&first));
    assert_eq!(active.effective.cad, candidate.effective.cad);
    assert!(!probe.begin(&active, &candidate));
    assert!(!probe.begin(&candidate, &active));
    assert!(!probe.begin(&active, &probe.request(&next, None)));
    assert!(!probe.begin(&candidate, &probe.request(&first, Some(&next))));
    assert!(probe.running.is_none());
}

/// @brief 후보가 같은 값으로 돌아와도 이전 단추는 다시 사용하지 않는다.
#[test]
fn returning_to_the_same_candidate_requires_a_new_command()
{
    let mut probe = Probe::new();
    let active = paths("적용");
    let draft = paths("후보");
    let old = probe.request(&active, Some(&draft));
    probe.invalidate();
    probe.invalidate();
    let current = probe.request(&active, Some(&draft));
    assert!(!probe.begin(&old, &current));
    assert!(probe.begin(&current, &probe.request(&active, Some(&draft))));
}

/// @brief 진행 중 탭 전환이나 완료 직후 재전송으로 대상과 검사 횟수가 바뀌지 않는다.
#[test]
fn active_tab_does_not_redirect_an_inflight_candidate()
{
    let mut probe = Probe::new();
    let active = paths("적용");
    let draft = paths("후보");
    let candidate = probe.request(&active, Some(&draft));
    assert!(probe.begin(&candidate, &candidate));
    probe.invalidate();
    let during = probe.request(&active, None);
    assert!(!probe.begin(&during, &during));
    assert!(matches!(probe.running, Some(Scope::Candidate)));
    probe.finish();
    let after = probe.request(&active, None);
    assert!(!probe.begin(&during, &after));
    assert!(!probe.begin(&candidate, &after));
    assert!(probe.begin(&after, &after));
    assert!(matches!(probe.running, Some(Scope::Active)));
    probe.finish();
    assert!(!probe.begin(&after, &after));
}

/// @brief 저장 전 재검사와 탭 왕복 중에는 표시했던 편집 명령이나 검사 요청이 다시 유효해지지 않는다.
#[test]
fn save_invalidates_path_actions_and_keeps_its_scope_across_tabs()
{
    let mut probe = Probe::new();
    let active = paths("적용");
    let draft = paths("후보");
    let old = probe.generation();
    let candidate = probe.request(&active, Some(&draft));
    probe.begin_save();
    assert_ne!(probe.generation(), old);
    probe.invalidate();
    assert!(matches!(probe.running, Some(Scope::Save)));
    let during = probe.request(&active, None);
    assert!(!probe.begin(&during, &during));
    probe.finish();
    assert_ne!(probe.generation(), during.generation);
    assert!(!probe.begin(&candidate, &candidate));
    assert!(probe.running.is_none());
}
