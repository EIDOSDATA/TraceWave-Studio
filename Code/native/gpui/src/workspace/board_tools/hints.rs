//! @brief 실제 도면 명령과 같은 도구 종류를 기준으로 기호와 사용법을 결정한다.

use super::{Action, Tool};
use crate::tool_icons::Icon;

/// @brief 별도 단축키가 없는 도면 단추에는 동작 설명만 제공한다.
pub(super) fn guide(action: Action) -> (Icon, &'static str)
{
    match action
    {
        Action::Select => (Icon::Select, "현재 보이는 도형 중 다음 도형을 선택합니다."),
        Action::Create(Tool::Line) => (Icon::Line, "시작점과 끝점을 차례로 지정해 선을 그립니다."),
        Action::Create(Tool::Arc) => (Icon::Arc, "중심과 시작점을 지정한 뒤 끝 방향을 정합니다."),
        Action::Coordinates => (Icon::Coordinates, "새 점이나 선택한 도체의 좌표 입력란으로 이동합니다. 선이나 원호를 그릴 때는 도면에서 숫자나 부호를 눌러 X 입력을 시작합니다."),
        Action::Fit => (Icon::Fit, "기판 전체를 중앙에 맞춥니다. 도면에서 Home으로 복원하고 방향키나 가운데 단추로 이동합니다."),
        Action::Larger => (Icon::ZoomIn, "1.25배 확대합니다. 휠로 포인터 위치를 기준으로 최대 1600%까지 확대합니다. Tab으로 도면에 진입합니다."),
        Action::Smaller => (Icon::ZoomOut, "현재의 80%로 축소합니다. 휠을 내리면 포인터를 기준으로 최소 25%까지 축소합니다."),
        Action::Snap => (Icon::Snap, "같은 층의 끝점, 원호 중심, 선분 교차점 중 가까운 점에 맞춥니다. 도면에서 Space로 겹친 후보를 바꿉니다. 후보가 없으면 격자를 사용합니다."),
        Action::Unit => (Icon::Unit, "현재 창의 표시 단위를 바꿉니다. 저장한 치수는 유지합니다."),
    }
}

#[cfg(test)]
mod tests
{
    use super::{Action, Icon, Tool, guide};

    /// @brief 실행 조건을 바꾸지 않고 원래 명령마다 맞는 기호와 설명을 제공한다.
    #[test]
    fn drawing_commands_keep_their_meanings()
    {
        for (action, expected, phrase) in [
            (Action::Select, Icon::Select, "다음 도형"),
            (Action::Create(Tool::Line), Icon::Line, "시작점과 끝점"),
            (Action::Create(Tool::Arc), Icon::Arc, "중심과 시작점"),
            (Action::Coordinates, Icon::Coordinates, "좌표 입력란"),
            (Action::Fit, Icon::Fit, "기판 전체"),
            (Action::Larger, Icon::ZoomIn, "1600%"),
            (Action::Smaller, Icon::ZoomOut, "25%"),
            (Action::Snap, Icon::Snap, "끝점"),
            (Action::Unit, Icon::Unit, "표시 단위"),
        ]
        {
            let (icon, detail) = guide(action);
            assert_eq!(icon, expected);
            assert!(detail.contains(phrase));
        }
    }
}
