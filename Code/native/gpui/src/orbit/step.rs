//! @brief 게시한 STEP의 검증된 표시 메시를 독립된 정투영 시야로 읽는다.

use super::{BTreeSet, CadMesh, Camera, Envelope, Frame, Rc, RefCell, adjacent_body, paint, project};
use gpui::{Div, Pixels, Point, Role, Stateful, canvas, div, prelude::*, px, rgb};
use std::f64::consts::FRAC_PI_2;
use uuid::Uuid;

/// @brief 프로젝트 원점과 단위는 그대로 두고 바라보는 방향만 바꾼다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis
{
    Oblique,
    Top,
    Front,
    Side,
}

impl Axis
{
    /// @brief 동일한 길이 배율로 윗면·정면·옆면·사시도를 투영한다.
    fn camera(self) -> Camera
    {
        let (azimuth, elevation) = match self
        {
            Self::Oblique => (0.30, 0.55),
            Self::Top => (0., FRAC_PI_2),
            Self::Front => (0., 0.),
            Self::Side => (FRAC_PI_2, 0.),
        };
        Camera { azimuth, elevation, ..Camera::default() }
    }

    /// @brief 표시 방향을 접근성 이름에도 제공한다.
    pub(crate) fn title(self) -> &'static str
    {
        match self
        {
            Self::Oblique => "사시도",
            Self::Top => "윗면",
            Self::Front => "정면",
            Self::Side => "옆면",
        }
    }
}

/// @brief 일반 CAD 창의 시야, 선택 및 숨긴 층을 가져오지 않는다.
pub(crate) struct Projection
{
    mesh: Rc<CadMesh>,
    envelope: Envelope,
    frame: Rc<RefCell<Option<Frame>>>,
    axis: Axis,
    selected: Option<usize>,
    selection_id: Uuid,
}

impl Projection
{
    /// @brief 코어에서 봉인과 몸체 대응을 확인한 메시로만 화면을 구성한다.
    pub(crate) fn new(mesh: CadMesh) -> Self
    {
        Self
        {
            envelope: Envelope::from_mesh(&mesh),
            mesh: Rc::new(mesh),
            frame: Rc::default(),
            axis: Axis::Oblique,
            selected: None,
            selection_id: Uuid::new_v4(),
        }
    }

    /// @brief 실제 표시한 원 게시의 실행 식별자다.
    pub(crate) fn run(&self) -> Uuid
    {
        self.mesh.run_id
    }

    /// @brief 몸체 명세와 같은 원본 ID로 선택을 전달한다.
    pub(crate) fn selected(&self) -> Option<Uuid>
    {
        self.mesh.bodies.get(self.selected?).map(|body| body.identity.id)
    }

    /// @brief 보고서의 행 번호 대신 메시에서 같은 식별자를 찾아 현재 몸체로 선택한다.
    pub(crate) fn select_id(&mut self, id: Uuid) -> bool
    {
        let Some(index) = self.mesh.bodies.iter().position(|body| body.identity.id == id) else
        {
            return false;
        };
        self.select_body(Some(index));
        true
    }

    /// @brief 같은 몸체로 돌아온 경우에도 앞선 선택에서 만든 명령과 구분한다.
    pub(crate) fn selection_id(&self) -> Uuid
    {
        self.selection_id
    }

    /// @brief 행, 포인터, 키보드 선택에 같은 기준을 적용한다.
    fn select_body(&mut self, next: Option<usize>)
    {
        if self.selected != next
        {
            self.selected = next;
            self.selection_id = Uuid::new_v4();
        }
    }

    /// @brief 같은 기록의 다른 몸체를 다시 열 때 사용자가 고른 시점을 보존한다.
    pub(crate) fn axis(&self) -> Axis
    {
        self.axis
    }

    /// @brief 선택 이름 옆에는 시점과 실제 메시의 크기를 표시한다.
    pub(crate) fn caption(&self) -> String
    {
        let count: usize = self.mesh.bodies.iter().map(|body| body.triangles.len()).sum();
        format!("{} · 몸체 {}개 · 삼각형 {count}개", self.axis.title(), self.mesh.bodies.len())
    }

    /// @brief 그림에 직접 초점을 옮겨도 정투영을 식별하도록 전체 이름을 제공한다.
    pub(crate) fn title(&self) -> String
    {
        format!("STEP 정투영 · {}", self.caption())
    }

    /// @brief 선택한 몸체는 그대로 두고 화면의 시점만 변경한다.
    pub(crate) fn orient(&mut self, axis: Axis)
    {
        self.axis = axis;
        self.frame.borrow_mut().take();
    }

    /// @brief 클릭한 지점의 깊이가 가장 가까운 몸체를 고른다.
    pub(crate) fn pick(&mut self, position: Point<Pixels>)
    {
        let next = self.frame.borrow().as_ref().and_then(|frame| frame.surface.hit(position));
        self.select_body(next);
    }

    /// @brief 키보드 순회에는 표시 중인 원본 몸체의 순번을 사용한다.
    pub(crate) fn select(&mut self, previous: Option<bool>)
    {
        let ordered = (0..self.mesh.bodies.len()).collect::<Vec<_>>();
        self.select_body(previous.and_then(|back| adjacent_body(&ordered, self.selected, back)));
    }

    /// @brief 화면 크기나 정투영 방향이 바뀔 때만 화면 삼각형을 다시 계산한다.
    pub(crate) fn render(&self) -> Stateful<Div>
    {
        let layout = self.frame.clone();
        let draw = self.frame.clone();
        let mesh = self.mesh.clone();
        let visible = self.mesh.clone();
        let envelope = self.envelope;
        let camera = self.axis.camera();
        let selected = self.selected;
        div().id("output-step-projection").accessibility_id("output-step-projection")
            .role(Role::Image).aria_label(self.title()).w_full().h(px(320.)).overflow_hidden()
            .border_1().border_color(rgb(0xd5deea)).bg(rgb(0xf4f7fb))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .child(canvas(move |bounds, window, _|
            {
                let mut frame = layout.borrow_mut();
                let scale = window.scale_factor();
                if !frame.as_ref().is_some_and(|frame| frame.bounds == bounds
                    && frame.camera == camera && frame.surface.scale == scale)
                {
                    *frame = Some(project(&mesh, bounds, envelope, camera, &BTreeSet::new(), None, scale));
                }
            }, move |_, _, window, _|
            {
                if let Some(frame) = draw.borrow().as_ref()
                {
                    paint(window, &visible, frame, selected);
                }
            }).size_full())
    }
}

#[cfg(test)]
mod tests
{
    use super::Axis;

    /// @brief 윗면은 2D 설계처럼 오른쪽이 X, 위가 Y이고 정면에서는 위가 Z다.
    #[test]
    fn drawing_orientation_and_near_side_agree()
    {
        let bounds = gpui::Bounds::from_corners(gpui::point(gpui::px(0.), gpui::px(0.)),
            gpui::point(gpui::px(300.), gpui::px(200.)));
        let axes = [[0.; 3], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let extent = super::Envelope::from_vertices(axes.iter());
        for direction in [Axis::Top, Axis::Front]
        {
            let project = direction.camera().projector(bounds, extent);
            let [origin, x, y, z] = axes.map(|vertex| project(&vertex));
            assert!(x.x > origin.x);
            if direction == Axis::Top
            {
                assert!(y.y < origin.y && z.depth > origin.depth);
            }
            else
            {
                assert!(z.y < origin.y && y.depth < origin.depth);
            }
        }
    }

    /// @brief 정투영의 세 주축은 일정한 화면 배율에 서로 수직인 방향이다.
    #[test]
    fn orthographic_axes_are_perpendicular_and_unscaled()
    {
        let directions = [Axis::Top, Axis::Front, Axis::Side].map(|axis|
        {
            let camera = axis.camera();
            assert_eq!(camera.zoom, 1.);
            let (sin, cos) = camera.azimuth.sin_cos();
            let (lift, inclination) = camera.elevation.sin_cos();
            [-sin * inclination, -cos * inclination, lift]
        });
        for (index, a) in directions.iter().enumerate()
        {
            for b in &directions[index + 1..]
            {
                let dot: f64 = a.iter().zip(b).map(|(a, b)| a * b).sum();
                assert!(dot.abs() < 1e-12);
            }
        }
    }
}
