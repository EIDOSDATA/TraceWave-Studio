//! @brief 원래 격자와 표시 반경을 바꾸지 않고 정투영 시점과 화면 배율만 조절한다.

/// @brief 같은 회전·배율 조작을 키보드, 접근성 명령, 버튼 및 휠에 연결한다.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Motion
{
    Left,
    Right,
    Up,
    Down,
    ZoomIn,
    ZoomOut,
    Reset,
}

impl Motion
{
    /// @brief 3D 그림에 초점이 있을 때만 처리하는 키를 구분한다.
    pub(super) fn from_key(key: &str) -> Option<Self>
    {
        match key
        {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "pageup" => Some(Self::ZoomIn),
            "pagedown" => Some(Self::ZoomOut),
            "home" => Some(Self::Reset),
            _ => None,
        }
    }
}

/// @brief 원래 보기의 방위각과 고도는 도 단위, 화면 배율은 백분율로 저장한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Camera
{
    pub(super) yaw: i32,
    pub(super) pitch: i32,
    pub(super) percent: i32,
}

impl Default for Camera
{
    /// @brief 최초 표시와 보기 초기화에 같은 정투영 조건을 사용한다.
    fn default() -> Self
    {
        Self { yaw:35, pitch:24, percent:100 }
    }
}

impl Camera
{
    /// @brief 방위각은 순환시키고 고도와 배율은 조작 범위 안에서 유지한다.
    pub(super) fn apply(&mut self, motion: Motion)
    {
        match motion
        {
            Motion::Left => self.yaw = (self.yaw - 15).rem_euclid(360),
            Motion::Right => self.yaw = (self.yaw + 15).rem_euclid(360),
            Motion::Up => self.pitch = (self.pitch + 15).min(90),
            Motion::Down => self.pitch = (self.pitch - 15).max(-90),
            Motion::ZoomIn => self.percent = (self.percent + 25).min(300),
            Motion::ZoomOut => self.percent = (self.percent - 25).max(50),
            Motion::Reset => *self = Self::default(),
        }
    }

    /// @brief 확대 시 선택한 기록 방향을 화면에 고정하고 축 표시는 확대하지 않는다.
    pub(super) fn projection(self, selected: [f64; 3]) -> Projection
    {
        let (sin_yaw, cos_yaw) = f64::from(self.yaw).to_radians().sin_cos();
        let (sin_pitch, cos_pitch) = f64::from(self.pitch).to_radians().sin_cos();
        let axes = [
            [-sin_yaw, cos_yaw, 0.],
            [sin_pitch * cos_yaw, sin_pitch * sin_yaw, -cos_pitch],
            [cos_pitch * cos_yaw, cos_pitch * sin_yaw, sin_pitch],
        ];
        let zoom = f64::from(self.percent) / 100.;
        let anchor = axes.map(|axis| dot(selected, axis) * (1. - zoom).min(0.));
        Projection { axes, zoom, anchor }
    }
}

/// @brief 장면 전체와 마커가 공유하는 화면 축과 확대 중심을 보관한다.
pub(super) struct Projection
{
    axes: [[f64; 3]; 3],
    zoom: f64,
    anchor: [f64; 3],
}

impl Projection
{
    /// @brief 축 범례에는 원래 정투영 방향과 고정된 표시 크기를 사용한다.
    pub(super) fn direction(&self, xyz: [f64; 3]) -> [f64; 3]
    {
        self.axes.map(|axis| dot(xyz, axis))
    }

    /// @brief 격자 좌표의 화면 위치와 앞뒤 순서를 함께 계산한다.
    pub(super) fn project(&self, xyz: [f64; 3]) -> [f64; 3]
    {
        let [x, y, depth] = self.direction(xyz);
        [x * self.zoom + self.anchor[0], y * self.zoom + self.anchor[1], depth]
    }
}

/// @brief 구면 좌표와 화면 기저의 내적으로 각 축의 성분을 구한다.
fn dot([x, y, z]: [f64; 3], [a, b, c]: [f64; 3]) -> f64
{
    x * a + y * b + z * c
}
