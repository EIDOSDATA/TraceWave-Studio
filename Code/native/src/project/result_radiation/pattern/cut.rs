//! @brief 방사 절단면 두 개의 양쪽을 원래 방위각 격자에서 각각 찾는다.

use super::RadiationPattern;

#[cfg(test)]
mod tests;

impl RadiationPattern
{
    /// @brief 선택한 φ와 그 방향에서 90°, 180°, 270° 회전한 순서로 기록 열을 반환한다.
    /// @param selected 원본 φ 축에서 선택한 열 번호.
    /// @return 선택 열이 없으면 전체가 None이고, 빠진 방향은 해당 칸만 None이다.
    pub fn cut_phi_indices(&self, selected: usize) -> Option<[Option<usize>; 4]>
    {
        let phi = *self.phi_deg.get(selected)?;
        let recorded = |offset: f64|
        {
            let target = (phi + offset).rem_euclid(360.);
            self.phi_deg.iter().position(|&angle| angle == target)
        };
        Some([Some(selected), recorded(90.), recorded(180.), recorded(270.)])
    }
}
