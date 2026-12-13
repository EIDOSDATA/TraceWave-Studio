//! @brief 문서 종류에 따라 사용자 작업대의 양쪽 패널 순서와 하단 요약 노출을 기억한다.

use serde::{Deserialize, Serialize};

/// @brief 창이나 모니터 좌표는 저장하지 않고 현재 창에 적용할 배치만 보존한다.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopDocking
{
    /// @brief 공유하는 동안 결과 전용 배치를 삭제하지 않고 설계 배치만 적용한다.
    pub shared: bool,
    pub design_reversed: bool,
    pub design_summary_hidden: bool,
    pub results_reversed: bool,
    pub results_summary_hidden: bool,
}

impl DesktopDocking
{
    /// @brief 기본 배치에는 새 필드를 기록하지 않아 기존 표시 설정 형식을 유지한다.
    pub(super) fn is_default(&self) -> bool
    {
        self == &Self::default()
    }

    /// @brief 결과 전용 배치를 다시 사용할 때 숨겨 두었던 선택값을 돌려준다.
    pub fn reverse_results(self) -> bool
    {
        if self.shared
        {
            self.design_reversed
        }
        else
        {
            self.results_reversed
        }
    }

    /// @brief 요약을 접어도 하단 탭과 펼치기 명령은 유지한다.
    pub fn hide_results_summary(self) -> bool
    {
        if self.shared
        {
            self.design_summary_hidden
        }
        else
        {
            self.results_summary_hidden
        }
    }
}
