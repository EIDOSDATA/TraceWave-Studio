//! @brief 기판·매개변수와 제조 규칙의 오류 안내와 접근성 이름을 같은 방식으로 표시한다.

use crate::workspace::input_review::input_detail;
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use tracewave_core::Error;

/// @brief 하단의 공통 진단과 구별하고 읽기 도구에 항목명과 단위도 전달한다.
pub(in crate::workspace::target_band) fn alert(prefix: &str, key: &str, title: &str, error: &Error, guidance: Option<&str>) -> Stateful<Div>
{
    let message = crate::core_display::error(error);
    let advice = if let Some(guidance) = guidance
    {
        guidance
    }
    else if key == "reason"
    {
        "변경 사유를 1자 이상 512자 이내로 입력하십시오."
    }
    else
    {
        input_detail(&message)
    };
    let id = format!("{prefix}-warning-{key}");
    let banner = div().id(id.clone()).accessibility_id(id).role(Role::Alert)
        .aria_label(format!("{title} · {advice}")).text_sm().text_color(rgb(0x942b1b))
        .bg(rgb(0xffeeee)).border_l_2().border_color(rgb(0x942b1b)).px_2().py_1()
        .child(advice.to_owned());
    crate::tool_icons::hint(banner, title, &message, None)
}
