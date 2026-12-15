//! @brief 실제 패널 배치와 작업 도크 노출이 초안의 설명과 함께 바뀌는지 확인한다.

use super::{DesktopDocking, LayoutRow, preview::scope};

/// @brief 화면과 보조 기술에서 같은 순서를 사용하는지 확인한다.
fn preview(layout: DesktopDocking, results: bool) -> String
{
    LayoutRow::new(layout, results).description()
}

/// @brief 공유 중에도 사용자의 결과 전용 위치와 하단 선택을 보존한다.
#[test]
fn shared_preview_retains_hidden_result_preferences()
{
    let mut layout = DesktopDocking
    {
        design_reversed: true,
        results_summary_hidden: true,
        ..DesktopDocking::default()
    };
    assert_eq!(preview(layout, false), "설계   속성 · 도면 · 탐색   ·   하단 요약 표시");
    let results = preview(layout, true);
    assert_eq!(results, "결과   원본 · 결과 · 속성   ·   하단 탭만");
    layout.shared = true;
    assert_eq!(preview(layout, true), "결과   속성 · 결과 · 원본   ·   하단 요약 표시");
    layout.shared = false;
    assert_eq!(preview(layout, true), results);
}

/// @brief 기본 배치 복원은 두 화면 모두 탐색 또는 원본이 왼쪽이며 하단 요약을 보여 준다.
#[test]
fn restored_layout_uses_both_side_panels_and_the_bottom_summary()
{
    let layout = DesktopDocking::default();
    assert_eq!(preview(layout, false), "설계   탐색 · 도면 · 속성   ·   하단 요약 표시");
    assert_eq!(preview(layout, true), "결과   원본 · 결과 · 속성   ·   하단 요약 표시");
}

/// @brief 좌우 위치와 요약 접힘의 모든 조합에서 공유 해제 후 개별 값이 돌아온다.
#[test]
fn sharing_restores_individual_layouts_for_every_option_combination()
{
    for flags in 0..16
    {
        let mut layout = DesktopDocking
        {
            design_reversed: flags & 1 != 0,
            results_reversed: flags & 2 != 0,
            design_summary_hidden: flags & 4 != 0,
            results_summary_hidden: flags & 8 != 0,
            shared: false,
        };
        let saved = layout;
        let personal = preview(layout, true);
        assert!(scope(layout).contains("개별"));
        layout.shared = true;
        assert!(scope(layout).contains("유지"));
        let result = preview(layout, true);
        assert_eq!(result.contains("속성 · 결과 · 원본"), saved.design_reversed);
        assert_eq!(result.contains("하단 탭만"), saved.design_summary_hidden);
        layout.shared = false;
        assert_eq!(preview(layout, true), personal);
        assert!(layout == saved);
    }
}

/// @brief 적용 전에는 바꾼 키부터 두 값을 함께 표시하고 저장 후에는 원래 순서를 되찾는다.
#[test]
fn changed_key_leads_with_both_bindings()
{
    let mut applied = tracewave_core::DesktopShortcuts::default();
    applied.rename = 4;
    let mut draft = applied;
    draft.rename = 5;
    let changed = super::preview::bindings(applied, draft);
    assert_eq!(changed[0].0, "preferences-display-rename");
    assert_eq!(changed[0].2, "적용 F4 · 초안 F5");
    assert_eq!(changed[1].0, "preferences-display-palette");
    let saved = super::preview::bindings(draft, draft);
    assert_eq!(saved[2].2, "F5");
    assert!(!saved.iter().any(|row| row.3));
}

/// @brief 여러 키를 동시에 바꿔도 바뀐 행 안에서 순서를 유지하고 고정 키에는 강조를 붙이지 않는다.
#[test]
fn preview_highlights_only_the_changed_bindings_in_command_order()
{
    let applied = tracewave_core::DesktopShortcuts { palette: 8, region: 7, rename: 4 };
    let draft = tracewave_core::DesktopShortcuts { palette: 9, region: 7, rename: 5 };
    let rows = super::preview::bindings(applied, draft);
    assert_eq!(rows.map(|(_, _, key, changed)| (key, changed)), [
        ("적용 F8 · 초안 F9".to_owned(), true),
        ("적용 F4 · 초안 F5".to_owned(), true),
        ("F7".to_owned(), false),
        ("Esc".to_owned(), false),
    ]);
}
