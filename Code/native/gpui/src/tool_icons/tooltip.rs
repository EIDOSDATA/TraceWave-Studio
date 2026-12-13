//! @brief 기존 단추에 실제 기능의 설명과 등록된 키가 있을 때만 키 안내를 연결한다.

use gpui::{Context, Div, FontWeight, Role, SharedString, Stateful, Window, div, prelude::*, px, rems, rgb};

use crate::preferences;

/// @brief 동작과 별도인 설명 창에는 초점 정지점이나 자체 명령을 두지 않는다.
#[derive(Clone)]
struct Guide
{
    title: SharedString,
    detail: SharedString,
    shortcut: Option<SharedString>,
}

impl Guide
{
    /// @brief 공백만 넘어온 경우에도 빈 단축키 칸이나 접근성 키를 만들지 않는다.
    fn new(title: &str, detail: &str, shortcut: Option<String>) -> Self
    {
        Self
        {
            title: title.to_owned().into(),
            detail: detail.to_owned().into(),
            shortcut: shortcut.filter(|key| !key.trim().is_empty()).map(SharedString::from),
        }
    }
}

impl Render for Guide
{
    /// @brief 작은 창에서는 설명을 줄바꿈하고 Windows 대비 테마에서 전경과 배경을 함께 따른다.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        let colors = preferences::system_colors(preferences::current(cx));
        let foreground = colors.map_or(0x20344c, |theme| theme.foreground);
        let background = colors.map_or(0xffffff, |theme| theme.background);
        let edge = colors.map_or(0x91a8c2, |theme| theme.foreground);
        let key_fill = colors.map_or(0xeaf2ff, |theme| theme.selection);
        let key_color = colors.map_or(0x104e9c, |theme| theme.selection_text);
        let width = (window.viewport_size().width - px(36.)).max(px(1.));
        div().id("tool-guide").role(Role::Tooltip).aria_label(self.title.clone()).aria_description(self.detail.clone())
            .flex().flex_col().gap(px(4.)).w(rems(17.)).max_w(width).px(px(10.)).py(px(8.))
            .rounded(px(5.)).border_1().border_color(rgb(edge)).bg(rgb(background)).text_color(rgb(foreground))
            .text_size(rems(13. / 16.)).line_height(rems(19. / 16.))
            .child(div().flex().items_center().flex_wrap().gap(px(6.)).font_weight(FontWeight::SEMIBOLD)
                .child(self.title.clone())
                .when_some(self.shortcut.clone(), |heading, key|
                {
                    heading.child(div().flex_none().ml_auto().px(px(5.)).rounded(px(3.))
                        .bg(rgb(key_fill)).text_color(rgb(key_color)).child(key))
                }))
            .child(self.detail.clone())
    }
}

/// @brief 접근성 이름과 실행·선택·초점 경로를 유지하고 단추에 보조 설명과 도구 설명만 추가한다.
/// @param shortcut 현재 화면에서 실제 처리하는 단축키를 전달한다. 전용 키가 없으면 None이다.
pub(crate) fn hint(button: Stateful<Div>, title: &str, detail: &str, shortcut: Option<String>) -> Stateful<Div>
{
    let guide = Guide::new(title, detail, shortcut);
    button.aria_description(guide.detail.clone())
        .when_some(guide.shortcut.clone(), |button, key| button.aria_keyshortcuts(key))
        .tooltip(move |_, cx| cx.new(|_| guide.clone()).into())
}

#[cfg(test)]
mod tests
{
    use super::Guide;
    use crate::preferences::ShortcutCommand;
    use tracewave_core::DesktopShortcuts;

    /// @brief 확대에 임의의 키를 만들지 않고 실제 단축키가 있는 기능만 현재 지정값을 읽는다.
    #[test]
    fn shortcuts_follow_the_current_binding()
    {
        for value in [None, Some(String::new()), Some("  ".to_owned())]
        {
            let guide = Guide::new("확대", "도면 배율을 높입니다.", value);
            assert!(guide.shortcut.is_none());
        }
        let keys = DesktopShortcuts { palette: 7, ..DesktopShortcuts::default() };
        let key = ShortcutCommand::Palette.shortcut(keys);
        let guide = Guide::new("명령 찾기", "이름으로 명령을 검색합니다.", Some(key));
        assert_eq!(guide.shortcut.as_deref(), Some("F7"));
    }
}
