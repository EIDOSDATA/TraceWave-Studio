//! @brief 원거리장 표본 하나를 공통 구면 좌표계의 무차원 표시 점으로 바꾼다.

/// @brief 물리 거리와 방향별 절대 dBi를 섞지 않은 3D 방사 표시 점.
#[derive(Clone, Copy, Debug)]
pub struct RadiationSurfacePoint
{
    /// @brief +Z에서 잰 θ와 +X에서 +Y로 잰 φ의 표시 좌표.
    pub xyz: [f64; 3],
    /// @brief 선택한 척도에서 바닥을 적용한 반경.
    pub radius: f64,
    /// @brief 표시 척도를 적용하기 전 총 전계 최대치 기준의 진폭.
    pub amplitude: f64,
    /// @brief 바닥을 적용하기 전의 상대 dB이며 영전계는 None이다.
    pub relative_db: Option<f64>,
    /// @brief 실제 값이 표시 하한보다 작거나 영전계가 dB 바닥에 놓이면 참이다.
    pub clipped: bool,
}

/// @brief 공개 방사 요청과 데스크톱에서 같은 dB 하한을 허용한다.
pub(super) fn supported_floor(floor: &f64) -> bool
{
    (-120. ..= -10.).contains(floor)
}

/// @brief 원래 진폭과 상대 dB를 보존하고 표시 반경에만 하한을 적용한다.
pub(super) fn project(amplitude: f64, theta: f64, phi: f64, floor_db: Option<f64>) -> RadiationSurfacePoint
{
    let relative_db = (amplitude > 0.).then(|| 20. * amplitude.log10());
    let (radius, clipped) = if let Some(floor) = floor_db
    {
        let visible = relative_db.map_or(floor, |value| floor.max(value));
        ((visible - floor) / -floor, relative_db.is_none_or(|value| value < floor))
    }
    else
    {
        (amplitude, false)
    };
    let (t_sin, t_cos) = theta.to_radians().sin_cos();
    let (p_sin, p_cos) = phi.to_radians().sin_cos();
    let xyz = [radius * t_sin * p_cos, radius * t_sin * p_sin, radius * t_cos];
    RadiationSurfacePoint { xyz, radius, amplitude, relative_db, clipped }
}

/// @brief 기존 방사 공개 응답에서 상대 dB와 표시 색의 계약을 유지한다.
pub(super) fn projection(amplitude: f64, theta: f64, phi: f64, db_scale: bool, floor: f64) -> serde_json::Value
{
    let point = project(amplitude, theta, phi, db_scale.then_some(floor));
    let color = if db_scale
    {
        point.relative_db.map_or(floor, |value| floor.max(value))
    }
    else
    {
        amplitude
    };
    let state = if point.relative_db.is_some()
    {
        "finite"
    }
    else
    {
        "negative_infinity"
    };
    serde_json::json!({
        "xyz": point.xyz, "radius": point.radius, "color": color,
        "amplitude": point.amplitude, "db": point.relative_db, "db_state": state, "clipped": point.clipped
    })
}
