//! @brief 설치 비교에서 선택한 두 방사 격자의 수치와 초점을 한 수명으로 관리한다.

use super::{ComparisonView, FocusTarget, Installation, Project, Section, Workspace, control, readings};
use gpui::{Bounds, Context, FocusHandle, Pixels, Window};
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::{RadiationObservable, RadiationPattern};

mod chart;
mod layout;

const METRICS: [(&str, &str, RadiationObservable); 3] = [
    ("installation-directivity", "지향성", RadiationObservable::Directivity),
    ("installation-gain", "이득", RadiationObservable::Gain),
    ("installation-realized", "실현 이득", RadiationObservable::RealizedGain),
];
const PLANES: [(&str, &str, f64); 2] = [
    ("installation-phi-0", "φ 0°", 0.),
    ("installation-phi-90", "φ 90°", 90.),
];

pub(super) struct Cuts
{
    data: Option<Result<[RadiationPattern; 2], String>>,
    metric: usize,
    plane: usize,
    marker: usize,
    metrics: [FocusTarget; 3],
    planes: [FocusTarget; 2],
    chart: FocusTarget,
    retry: FocusTarget,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Cuts
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            data: None,
            metric: 0,
            plane: 0,
            marker: 0,
            metrics: [49, 50, 51].map(|index| FocusTarget::new(index, window, cx)),
            planes: [52, 53].map(|index| FocusTarget::new(index, window, cx)),
            chart: FocusTarget::new(54, window, cx),
            retry: FocusTarget::new(49, window, cx),
            bounds: Rc::new(Cell::new(None)),
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.data = None;
        self.metric = 0;
        self.plane = 0;
        self.marker = 0;
        self.bounds.set(None);
    }
}

/// @brief 두 원본의 방위각 배열이 같음을 검증한 뒤 정확히 기록된 열만 선택한다.
fn columns(phi: &[f64]) -> [Option<usize>; 2]
{
    PLANES.map(|(_, _, angle)| phi.iter().position(|value| *value == angle))
}

impl Installation
{
    /// @brief 화면을 그릴 때 디스크를 읽지 않는다. 조회 실패 시 이전 곡선을 비우고 재시도에 초점을 둔다.
    pub(super) fn refresh_cut(&mut self, project: &Project) -> Option<FocusHandle>
    {
        let cuts = &mut self.cuts;
        cuts.data = None;
        cuts.bounds.set(None);
        let report = self.report.as_ref()?.as_ref().ok()?;
        if self.section != Section::Cuts || report.same_coordinates != Some(true) || report.common.is_empty()
        {
            return None;
        }
        let result = project.installation_patterns(report, self.index, METRICS[cuts.metric].2)
            .map_err(|error| crate::core_display::error(&error));
        if let Ok([first, _]) = &result
        {
            let available = columns(&first.phi_deg);
            if available[cuts.plane].is_none() && available[1 - cuts.plane].is_some()
            {
                cuts.plane = 1 - cuts.plane;
            }
            cuts.marker = cuts.marker.min(first.theta_deg.len().saturating_sub(1));
        }
        let retry = result.is_err().then(|| cuts.retry.handle());
        cuts.data = Some(result);
        retry
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 반대 방향과 근사한 방위각을 실제 단면으로 대신 쓰지 않는다.
    #[test]
    fn requires_exact_recorded_planes()
    {
        assert_eq!(columns(&[0., 39., 90., 180.]), [Some(0), Some(2)]);
        assert_eq!(columns(&[0.001, 89.999, 180., 270., 360.]), [None, None]);
        assert_eq!(columns(&[45., 90.]), [None, Some(1)]);
    }
}
