//! @brief 메시의 좌표와 단위를 유지한 채 정투영 시점과 전체·선택 보기만 바꾼다.

use super::*;

/// @brief 포인터와 키보드가 같은 카메라 규칙을 사용한다.
#[derive(Clone, Copy)]
pub(super) enum Action
{
    Fit,
    Selection,
    Turn(f64),
    Tilt(f64),
    Scale(f64),
}

impl Default for Camera
{
    fn default() -> Self
    {
        Self { azimuth: 0., elevation: 0.42, zoom: 1., offset: [0.; 2] }
    }
}

impl Camera
{
    /// @brief 회전과 맞춤을 반영한 경계로 메시 단위당 화면 길이를 계산한다.
    pub(super) fn scale(self, bounds: Bounds<Pixels>, envelope: Envelope) -> f64
    {
        f64::from(bounds.size.width.min(bounds.size.height)) * 0.86 * self.zoom / envelope.diameter
    }

    /// @brief 3D와 STEP의 화면 투영식에서 깊이와 화면 좌표를 같은 회전으로 계산한다.
    pub(super) fn projector(
        self, bounds: Bounds<Pixels>, envelope: Envelope,
    ) -> impl Fn(&[f64; 3]) -> Vertex + Copy
    {
        let (sin, cos) = self.azimuth.sin_cos();
        let (lift, inclination) = self.elevation.sin_cos();
        let scale = self.scale(bounds, envelope);
        let anchor = bounds.center();
        move |vertex: &[f64; 3]|
        {
            let [x, y, z] = std::array::from_fn(|i| vertex[i] - envelope.center[i]);
            let horizontal = cos * x - sin * y;
            let longitudinal = sin * x + cos * y;
            Vertex
            {
                x: f64::from(anchor.x) + (horizontal + self.offset[0]) * scale,
                y: f64::from(anchor.y) + (self.offset[1] - (lift * longitudinal + inclination * z)) * scale,
                depth: -longitudinal * inclination + z * lift,
            }
        }
    }

    /// @brief 길쭉한 기판도 화면 폭을 활용하도록 회전한 경계의 가로와 세로 중 더 엄격한 배율을 쓴다.
    pub(super) fn fit(self, mut envelope: Envelope, bounds: Bounds<Pixels>) -> Envelope
    {
        let w = f64::from(bounds.size.width).max(1.);
        let h = f64::from(bounds.size.height).max(1.);
        let [x, y, z] = std::array::from_fn(|i| envelope.high[i] - envelope.low[i]);
        let (sin, cos) = self.azimuth.sin_cos();
        let (lift, inclination) = self.elevation.sin_cos();
        let width = cos.abs() * x + sin.abs() * y;
        let height = lift.abs() * (sin.abs() * x + cos.abs() * y) + inclination.abs() * z;
        envelope.diameter = (width / w).max(height / h).max(1e-9) * w.min(h);
        envelope
    }

    /// @brief 대상 경계가 바뀌면 회전각은 그대로 두고 새 경계를 중앙에 맞춘다.
    fn recenter(&mut self)
    {
        self.zoom = 1.;
        self.offset = [0.; 2];
    }

    /// @brief 맞춤은 이동량도 초기화하고 일반 확대·축소는 현재 화면 중심을 유지한다.
    pub(super) fn change(&mut self, action: Action)
    {
        match action
        {
            Action::Fit => *self = Self::default(),
            Action::Selection => self.recenter(),
            Action::Turn(by) => self.azimuth = (self.azimuth + by) % std::f64::consts::TAU,
            Action::Tilt(by) => self.elevation = (self.elevation + by).clamp(-1.5, 1.5),
            Action::Scale(by) => self.zoom = (self.zoom * by).clamp(0.25, 16.),
        }
    }
}

impl OrbitView
{
    /// @brief 원본을 선택한 상태에서도 전체 보기와 선택 보기의 경계는 별개로 계산한다.
    pub(super) fn envelope_in_view(&self) -> Envelope
    {
        if self.fitted && let Some(index) = self.chosen
        {
            return Envelope::from_vertices(self.mesh.bodies[index].vertices.iter());
        }
        self.envelope
    }

    /// @brief 다른 몸체를 선택했을 때 직전 몸체를 확대한 위치와 투영 캐시를 다시 쓰지 않는다.
    pub(super) fn select(&mut self, body: Option<usize>)
    {
        self.pan = None;
        if self.chosen != body && self.fitted
        {
            self.fitted = false;
            self.camera.recenter();
            *self.frame.borrow_mut() = None;
        }
        if self.chosen != body
        {
            self.source_error = None;
        }
        self.chosen = body;
    }

    /// @brief 단면으로 잘린 뒤 점이나 모서리만 남는 몸체는 순회 및 표시 개수에서 제외한다.
    pub(super) fn visible_indices(&self) -> Vec<usize>
    {
        let plane = self.section.as_ref().and_then(SectionView::plane);
        self.mesh.bodies.iter().enumerate().filter_map(|(index, body)|
        {
            if self.hidden_layers.contains(&body.identity.layer_id)
            {
                return None;
            }
            let kept = plane.is_none_or(|cut| body.triangles.iter().any(|face|
            {
                cut.retains(face.map(|id| body.vertices[id]))
            }));
            kept.then_some(index)
        }).collect()
    }

    pub(super) fn move_camera(&mut self, action: Action)
    {
        match action
        {
            Action::Fit => self.fitted = false,
            Action::Selection if self.chosen.is_none() => return,
            Action::Selection => self.fitted = true,
            _ => {}
        }
        self.pan = None;
        self.camera.change(action);
        *self.frame.borrow_mut() = None;
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use gpui::size;

    /// @brief 전체 맞춤은 창의 종횡비와 기판 회전이 달라도 여덟 꼭짓점을 모두 담는다.
    #[test]
    fn fit_uses_the_projected_extents_in_both_orientations()
    {
        let corners = (0usize..8).map(|index|
        {
            [[0., 30.][index & 1], [0., 10.][(index >> 1) & 1], [-0.035, 1.035][index >> 2]]
        }).collect::<Vec<_>>();
        let envelope = Envelope::from_vertices(corners.iter());
        for (width, height) in [(250., 620.), (1010., 400.)]
        {
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(width), px(height)));
            let mut camera = Camera::default();
            for _ in 0..20
            {
                let project = camera.projector(bounds, camera.fit(envelope, bounds));
                for vertex in &corners
                {
                    let v = project(vertex);
                    assert!((0.0..=f64::from(width)).contains(&v.x));
                    assert!((0.0..=f64::from(height)).contains(&v.y));
                }
                camera.change(Action::Turn(0.3));
            }
        }
    }
}
