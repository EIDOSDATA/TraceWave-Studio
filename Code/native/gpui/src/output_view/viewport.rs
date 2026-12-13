//! @brief 화면에서 종이를 확대하고 옮기는 상태만 유지한다. 실제 도면 축척과 배치는 바꾸지 않는다.

const ZOOM: [u16; 8] = [100, 125, 150, 200, 300, 400, 600, 800];
const MAX_SHIFT: i8 = 4;

/// @brief 표시 비율과 가로·세로 이동 비율을 화면에만 적용한다.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Viewport
{
    level: usize,
    shift: [i8; 2],
}

/// @brief 같은 시야 명령을 단추와 키보드에서 사용한다.
#[derive(Clone, Copy)]
pub(super) enum Move
{
    In,
    Out,
    Fit,
    Left,
    Right,
    Up,
    Down,
}

impl Move
{
    /// @brief 도면에 초점이 있을 때의 표시 전용 단축키다.
    pub(super) fn key(key: &str) -> Option<Self>
    {
        match key
        {
            "+" | "=" | "add" => Some(Self::In),
            "-" | "subtract" => Some(Self::Out),
            "home" | "0" => Some(Self::Fit),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            _ => None,
        }
    }
}

impl Viewport
{
    /// @brief 표시만 바꾸고 전체 맞춤에서는 이전 이동 위치를 버린다.
    pub(super) fn apply(&mut self, action: Move)
    {
        match action
        {
            Move::In => self.level = (self.level + 1).min(ZOOM.len() - 1),
            Move::Out => self.level = self.level.saturating_sub(1),
            Move::Fit => self.level = 0,
            Move::Left => self.shift[0] -= 1,
            Move::Right => self.shift[0] += 1,
            Move::Up => self.shift[1] -= 1,
            Move::Down => self.shift[1] += 1,
        }
        if self.level == 0
        {
            self.shift = [0; 2];
        }
        self.shift = self.shift.map(|value| value.clamp(-MAX_SHIFT, MAX_SHIFT));
    }

    /// @brief 화면 낭독기가 확대와 이동 상태를 출력 축척과 구분할 수 있게 한다.
    pub(super) fn label(self) -> String
    {
        if self.level == 0
        {
            return "화면 100% · 전체 맞춤 · 출력 축척 유지".to_owned();
        }
        let [x, y] = self.shift;
        format!("화면 {}% · 가로 {x:+} · 세로 {y:+} · 출력 축척 유지", ZOOM[self.level])
    }

    /// @brief 종이가 화면보다 큰 방향에서만 가장자리가 닿는 위치까지 옮긴다.
    pub(super) fn transform(self, size: [f64; 2], sheet: [f64; 2]) -> Option<(f64, [f64; 2])>
    {
        if size.iter().chain(&sheet).any(|value| !value.is_finite() || *value <= 0.)
        {
            return None;
        }
        let fit = (size[0] / sheet[0]).min(size[1] / sheet[1]);
        let scale = fit * f64::from(ZOOM[self.level]) / 100.;
        let origin = std::array::from_fn(|index|
        {
            let available = (size[index] - sheet[index] * scale) / 2.;
            available + available.min(0.) * f64::from(self.shift[index]) / f64::from(MAX_SHIFT)
        });
        Some((scale, origin))
    }
}
