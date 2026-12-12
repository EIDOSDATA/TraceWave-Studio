//! @brief 기록한 구면 격자의 각도와 표본을 바꾸지 않고 표시 점과 선분을 제공한다.

use super::RadiationPattern;
use super::super::projection::{RadiationSurfacePoint, project, supported_floor};

#[cfg(test)]
mod tests;

impl RadiationPattern
{
    /// @brief 선택한 θ 행과 φ 열에 실제로 기록한 방향만 표시한다.
    /// @param floor_db 선형 진폭은 None, dB 진폭은 −120부터 −10까지의 상대 하한.
    /// @return 표본이 없거나 하한이 범위를 벗어나면 None이다.
    pub fn surface_point(&self, theta: usize, phi: usize, floor_db: Option<f64>) -> Option<RadiationSurfacePoint>
    {
        if floor_db.as_ref().is_some_and(|floor| !supported_floor(floor))
        {
            return None;
        }
        let sample = self.sample(theta, phi)?;
        let mut point = project(sample.normalized_amplitude, self.theta_deg[theta], self.phi_deg[phi], floor_db);
        if point.radius > 1.
        {
            point.xyz = point.xyz.map(|coordinate| coordinate / point.radius);
            point.radius = 1.;
        }
        Some(point)
    }

    /// @brief θ 행 우선 순서로 편 표본 번호 두 개씩을 인접 선분으로 한 번씩 반환한다.
    /// @return 모든 φ 간격과 마지막 이음 간격이 같을 때만 그 행의 끝과 처음을 잇는다.
    pub fn surface_edges(&self) -> impl Iterator<Item = [usize; 2]>
    {
        let width = self.phi_deg.len();
        let count = self.theta_deg.len() * width;
        let close = closes_azimuth(&self.phi_deg);
        (0..count).flat_map(move |index|
        {
            let next_row = (index + width < count).then_some([index, index + width]);
            let next_column = if !(index + 1).is_multiple_of(width)
            {
                Some([index, index + 1])
            }
            else if close
            {
                Some([index, index + 1 - width])
            }
            else
            {
                None
            };
            [next_row, next_column].into_iter().flatten()
        })
    }
}

/// @brief 부분 격자나 중간에 빠진 열을 완전한 주기로 오인하지 않도록 모든 간격을 확인한다.
fn closes_azimuth(phi: &[f64]) -> bool
{
    if phi.len() < 3
    {
        return false;
    }
    let step = 360. / phi.len() as f64;
    let interval = |left: f64, right: f64| (right - left - step).abs() < 1e-9;
    interval(phi[phi.len() - 1], phi[0] + 360.)
        && phi.windows(2).all(|pair| interval(pair[0], pair[1]))
}
