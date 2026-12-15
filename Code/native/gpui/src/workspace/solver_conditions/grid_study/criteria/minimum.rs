//! @brief 실행 전 격자 수준 수와 판정에 필요한 최소 수준을 비교한다.

use super::{PORT, RADIATION, StudyCriteria, Workspace, label};
use super::super::levels;
use gpui::{Context, Div, Stateful, prelude::*, rgb};

#[cfg(test)]
mod tests;

/// @brief 개수 조건을 충족해도 실행 결과의 수렴 여부는 확정하지 않는다.
struct Notice
{
    text: String,
    enough: bool,
}

impl Notice
{
    /// @brief 수치 부족, 허용 범위 초과와 미확정 입력은 글로 구별한다.
    fn attention(text: String) -> Self
    {
        Self { text, enough: false }
    }
}

impl StudyCriteria
{
    /// @brief 편집 영역과 좁은 창의 검토 요약에 같은 수준 수와 판정 근거를 표시한다.
    pub(in super::super) fn minimum_notice(&self, id: &'static str, count: Option<usize>, cx: &Context<Workspace>) -> Stateful<Div>
    {
        let port = self.profiles[0].fields[0].entered(cx).ok();
        let radiation = self.profiles[1].fields[0].entered(cx).ok();
        let notice = minimum(count, port, radiation);
        let (background, foreground) = if notice.enough
        {
            (0xf0f5fc, 0x203f62)
        }
        else
        {
            (0xfff6e6, 0x804800)
        };
        label(id, notice.text)
            .p_2().bg(rgb(background)).text_color(rgb(foreground))
    }
}

/// @brief 코어와 같이 포트와 방사 중 큰 기준을 사용하고 손실 최소 수준이나 서로 다른 격자 수는 더하지 않는다.
fn minimum(count: Option<usize>, port: Option<&str>, radiation: Option<&str>) -> Notice
{
    let Some(count) = count else
    {
        return Notice::attention("격자와 해석 조건에서 격자 값과 순서를 확인하세요.".to_owned());
    };
    let (Some(port), Some(radiation)) = (port, radiation) else
    {
        return Notice::attention("최소 수준 입력을 확정하면 현재 격자 수와 비교합니다.".to_owned());
    };
    let Some(port) = PORT[0].parse(port).ok().and_then(|value| value.as_u64()) else
    {
        return Notice::attention(format!("현재 {count}수준 · 포트 판정 최소 수준을 확인하세요."));
    };
    let Some(radiation) = RADIATION[0].parse(radiation).ok().and_then(|value| value.as_u64()) else
    {
        return Notice::attention(format!("현재 {count}수준 · 방사 판정 최소 수준을 확인하세요."));
    };
    let basis = match port.cmp(&radiation)
    {
        std::cmp::Ordering::Greater => "포트",
        std::cmp::Ordering::Less => "방사",
        std::cmp::Ordering::Equal => "포트와 방사",
    };
    let needed = port.max(radiation);
    let limit = levels::PATHS.len();
    let summary = format!("현재 {count}수준 · {basis} 최소 {needed}수준");
    if needed > limit as u64
    {
        return Notice::attention(format!("{summary} · 연구당 최대 {limit}수준을 넘어 수렴을 판정할 수 없습니다."));
    }
    if count < needed as usize
    {
        let missing = needed as usize - count;
        return Notice::attention(format!("{summary} · {missing}수준 부족 · 격자와 해석 조건에서 수준 구성을 조정하세요."));
    }
    Notice
    {
        text: format!("{summary} · 개수 충족 · 수렴 여부는 해석 후 판정합니다."),
        enough: true,
    }
}
