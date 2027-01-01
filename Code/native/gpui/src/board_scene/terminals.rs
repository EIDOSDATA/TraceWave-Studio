//! @brief 단자 편집 동안에만 신호와 반환을 번호로 표시하고 원래 도형 선택과 분리한다.

mod markers;
#[cfg(test)]
mod tests;

use super::{Bounds, Div, Drawing, LayerVisibility, Pixels, Projection, Uuid, Window, div, rgb};
use gpui::{App, Role, Stateful, prelude::*, px};

const ROLES: [&str; 2] = ["1 신호", "2 반환"];
const INK: [u32; 2] = [0x075da9, 0xa4460a];
const WARNING: u32 = 0xa22b24;

/// @brief 도면에 없는 도체도 이름과 ID를 읽을 수 있게 하되 강조 대상으로 보내지 않는다.
struct Terminal
{
    id: Option<Uuid>,
    title: String,
    visible: bool,
}

pub(crate) struct TerminalPreview
{
    sides: [Terminal; 2],
    duplicate: bool,
}

impl Drawing
{
    /// @brief 숨겨진 층을 다시 켜거나 다른 도체로 대체하지 않고 현재 표시 상태를 따른다.
    pub(crate) fn terminal_preview(&self, ids: [Option<Uuid>; 2], visibility: &LayerVisibility) -> TerminalPreview
    {
        let sides = ids.map(|id|
        {
            let Some(key) = id else
            {
                return Terminal { id, title: "미정".to_owned(), visible: false };
            };
            let name = self.name(key).map(str::to_owned).unwrap_or_else(|| key.to_string());
            let status = if !self.has_entity(key)
            {
                " · 도면에 없음"
            }
            else if !self.shows_entity(key, visibility)
            {
                " · 숨김"
            }
            else
            {
                ""
            };
            Terminal { id, title: format!("{name}{status}"), visible: status.is_empty() }
        });
        TerminalPreview { sides, duplicate: ids[0].is_some() && ids[0] == ids[1] }
    }
}

impl TerminalPreview
{
    /// @brief 양단을 같은 도체로 지정하면 두 색이 겹치지 않도록 공통 경고 하나를 표시한다.
    fn status(&self) -> &'static str
    {
        if self.duplicate
        {
            "같은 도체 · 재선택 필요"
        }
        else
        {
            "단자 초안"
        }
    }

    /// @brief 같은 이름이 여럿인 경우에도 보조 기술로 도체를 구분할 수 있게 한다.
    pub(crate) fn accessible_name(&self) -> String
    {
        let mut text = self.status().to_owned();
        for (role, terminal) in ROLES.iter().zip(&self.sides)
        {
            text.push_str(&format!(" · {role} · {}", terminal.title));
            if let Some(id) = terminal.id && !terminal.title.starts_with(&id.to_string())
            {
                text.push_str(&format!(" · {id}"));
            }
        }
        text
    }

    /// @brief 캔버스, 속성 패널과 같은 순번을 사용하고 긴 이름은 범례의 폭 안에서 줄인다.
    pub(crate) fn legend(&self) -> Stateful<Div>
    {
        let id = "board-terminal-draft";
        div().id(id).accessibility_id(id).role(Role::Label).aria_value(self.accessible_name())
            .min_w_0().flex().items_center().gap_2().text_xs().text_color(rgb(0x425970))
            .child(div().flex_none().when(self.duplicate, |text| text.text_color(rgb(WARNING))).child(self.status()))
            .child(div().min_w_0().flex_1().flex().flex_col().gap_1()
                .children(self.sides.iter().enumerate().map(|(index, terminal)|
            {
                let color = if self.duplicate { WARNING } else { INK[index] };
                div().min_w_0().flex().items_center().gap_1()
                    .child(div().flex_none().rounded(px(3.)).px_1().bg(rgb(color)).text_color(rgb(0xffffff))
                        .child(ROLES[index]))
                    .child(div().truncate().min_w_0().child(terminal.title.clone()))
            })))
    }

    /// @brief 실제 도체 윤곽 위에만 표식을 붙이며 전기적 연결이나 급전 좌표를 추정하지 않는다.
    pub(crate) fn paint(&self, drawing: &Drawing, visibility: &LayerVisibility, projection: &Projection, bounds: Bounds<Pixels>,
        window: &mut Window, cx: &mut App)
    {
        let visible = drawing.visible_outlines(visibility);
        for outline in visible.clone()
        {
            let color = if outline.entity.is_some() { 0x7b8fa3 } else { outline.color };
            outline.paint(window, projection, color);
        }
        let mut anchors = [None; 2];
        for (index, terminal) in self.sides.iter().enumerate().rev()
        {
            if !terminal.visible || (self.duplicate && index == 1)
            {
                continue;
            }
            let color = if self.duplicate { WARNING } else { INK[index] };
            for outline in visible.clone().filter(|outline| outline.entity == terminal.id)
            {
                outline.paint(window, projection, color);
                if anchors[index].is_none()
                {
                    anchors[index] = markers::anchor(&outline.vertices, projection, bounds);
                }
            }
        }
        markers::paint(anchors, self.duplicate, bounds, window, cx);
    }
}
