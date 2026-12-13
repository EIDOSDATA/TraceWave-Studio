//! @brief 실제 패널 배치와 작업 도크 노출이 초안의 설명과 함께 바뀌는지 확인한다.

use super::{DesktopDocking, preview};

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
