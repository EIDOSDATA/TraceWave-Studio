//! @brief 급전별 접면 차단을 끝점에 연결한다. 높이나 진단 순서로 도체를 추정하지 않는다.

use serde_json::Value;
use uuid::Uuid;

/// @brief 코어가 특정 끝점을 차단한 경우에만 해당 Z 입력을 수정 대상으로 삼는다.
pub(super) fn endpoint(issue: &Value) -> Option<(Uuid, usize)>
{
    if issue["code"] != "port_not_on_selected_layer" || issue["severity"] != "blocker"
    {
        return None;
    }
    let port = Uuid::parse_str(issue["object_id"].as_str()?).ok()?;
    let index = match issue["endpoint"].as_str()?
    {
        "start" => 0,
        "stop" => 1,
        _ => return None,
    };
    Some((port, index))
}

/// @brief 표시용 수치의 이진 연산 잔차를 접면 허용차보다 작은 범위에서만 줄인다.
fn millimeters(value: f64) -> String
{
    let rounded = (value * 1e10).round() / 1e10;
    if rounded != 0. && (value - rounded).abs() < 1e-12
    {
        return rounded.to_string();
    }
    value.to_string()
}

/// @brief 현재 후보에 대한 진단과 코어가 확인한 접면만 보관한다.
#[derive(Default)]
pub(super) struct Conflicts
{
    blocked: [bool; 2],
    surfaces: [Option<f64>; 2],
}

impl Conflicts
{
    /// @brief 다른 포트의 차단과 접면 미확인 경고는 이 포트의 입력 위치에 영향을 주지 않는다.
    pub(super) fn new(port: Uuid, issues: &Value, surfaces: [Option<f64>; 2]) -> Self
    {
        let mut blocked = [false; 2];
        for (id, index) in issues.as_array().into_iter().flatten().filter_map(endpoint)
        {
            if id == port
            {
                blocked[index] = true;
            }
        }
        Self { blocked, surfaces }
    }

    /// @brief 두 곳이면 시작 Z부터, 차단이 없으면 기존 순서대로 시작 X부터 편집한다.
    pub(super) fn first(&self) -> (usize, usize)
    {
        self.blocked.iter().position(|blocked| *blocked).map_or((0, 0), |index| (index, 2))
    }

    /// @brief 입력 중인 값과 구별하여 검토 당시의 접면 기준을 읽는다.
    pub(super) fn detail(&self, index: usize) -> Option<String>
    {
        if !self.blocked[index]
        {
            return None;
        }
        let axis = ["시작 Z", "끝 Z"][index];
        Some(match self.surfaces[index].filter(|value| value.is_finite())
        {
            Some(value) => format!("{axis} 접면 {} mm", millimeters(value)),
            None => format!("{axis} 접면 확인 필요"),
        })
    }

    /// @brief 접면 문제를 한 번씩만 시작점과 끝점 순으로 보여 준다.
    pub(super) fn summary(&self) -> Option<String>
    {
        let details: Vec<_> = (0..2).filter_map(|index| self.detail(index)).collect();
        (!details.is_empty()).then(|| details.join(" · "))
    }
}
