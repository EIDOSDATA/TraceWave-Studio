//! @brief 사용자가 선택한 색상과 시스템의 실제 대비 상태를 구별해 화면 설정과 미리보기를 제공한다.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px, rgb};
use tracewave_core::DesktopPreferences;

use super::{PreferencesView, Section, label, section_title, toggle};
use crate::workspace::{control_frame_base, named_control_frame};

mod contrast;
mod contrast_panel;
mod controls;
mod input_frame;
mod preview;

pub(crate) use contrast::SystemColors;
pub(crate) use input_frame::InputFrame;

/// @brief 초점 안팎에서 경계를 읽을 수 있도록 본문 색상 쌍과 밑줄을 함께 사용한다.
#[derive(Clone, Copy)]
pub(crate) struct CommandFocus
{
    fill: u32,
    text: u32,
    edge: u32,
}

impl CommandFocus
{
    pub(crate) fn new(colors: Option<SystemColors>) -> Self
    {
        Self
        {
            fill: colors.map_or(0xdceaf8, |colors| colors.background),
            text: colors.map_or(0x0b2545, |colors| colors.foreground),
            edge: colors.map_or(0x102f52, SystemColors::focus_border),
        }
    }

    pub(crate) fn apply(self, style: gpui::StyleRefinement) -> gpui::StyleRefinement
    {
        style.bg(rgb(self.fill)).text_color(rgb(self.text)).border_color(rgb(self.edge)).underline()
    }
}

#[cfg(test)]
#[test]
fn command_focus_clears_both_sides_of_the_border()
{
    let focus = CommandFocus::new(None);
    assert!(contrast::ratio(focus.text, focus.fill) >= 4.5);
    for adjacent in [focus.fill, 0xffffff, 0xf1f4f8, 0xf8fafc]
    {
        assert!(contrast::ratio(focus.edge, adjacent) >= 3.);
    }
    let colors = SystemColors { background: 0, foreground: 0xffff00, selection: 0x111111, selection_text: 0xffffff };
    let system = CommandFocus::new(Some(colors));
    assert_eq!((system.fill, system.text, system.edge), (colors.background, colors.foreground, colors.foreground));
}

/// @brief 적용 정책이 Windows 대비 테마일 때만 네이티브 색상 쌍을 반환한다.
pub(crate) fn system_colors(preferences: DesktopPreferences) -> Option<SystemColors>
{
    if preferences.use_studio_colors
    {
        return None;
    }
    active_windows_contrast().ok().flatten()
}

#[cfg(not(target_os = "windows"))]
fn active_windows_contrast() -> Result<Option<SystemColors>, ()>
{
    Ok(None)
}

/// @brief 조회 실패를 사용자의 대비 테마 해제로 단정하지 않는다.
#[cfg(target_os = "windows")]
fn active_windows_contrast() -> Result<Option<SystemColors>, ()>
{
    use windows::UI::ViewManagement::AccessibilitySettings;
    use windows::Win32::Graphics::Gdi::{
        COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };

    if !AccessibilitySettings::new().and_then(|settings| settings.HighContrast()).map_err(|_| ())?
    {
        return Ok(None);
    }
    let color = |index|
    {
        // @brief Windows COLORREF의 파랑과 빨강 순서를 바꿔 화면 RGB로 읽는다.
        let bgr = unsafe { GetSysColor(index) };
        ((bgr & 0xff) << 16) | (bgr & 0xff00) | ((bgr >> 16) & 0xff)
    };
    Ok(Some(SystemColors
    {
        background: color(COLOR_WINDOW),
        foreground: color(COLOR_WINDOWTEXT),
        selection: color(COLOR_HIGHLIGHT),
        selection_text: color(COLOR_HIGHLIGHTTEXT),
    }))
}

/// @brief 대비 테마에서 본문·선택 색상 쌍을 함께 적용하고 두꺼운 초점 선을 유지한다.
pub(super) fn system_frame(
    id: impl Into<SharedString>, title: impl Into<SharedString>, order: isize,
    colors: Option<SystemColors>, selected: bool,
) -> Stateful<Div>
{
    if let Some(colors) = colors
    {
        let button = control_frame_base(id, title, order);
        let (background, foreground) = if selected
        {
            (colors.selection, colors.selection_text)
        }
        else
        {
            (colors.background, colors.foreground)
        };
        button.bg(rgb(background)).text_color(rgb(foreground)).border_2().border_color(rgb(colors.foreground))
            .hover(move |style| style.bg(rgb(colors.selection)).text_color(rgb(colors.selection_text)))
            .focus(move |style| style.underline())
    }
    else
    {
        named_control_frame(id, title, order).focus(|style| CommandFocus::new(None).apply(style))
    }
}

pub(super) fn system_label(id: &'static str, text: String, colors: Option<SystemColors>) -> Stateful<Div>
{
    label(id, text).when_some(colors, |text, colors| text.text_color(rgb(colors.foreground)))
}

impl PreferencesView
{
    /// @brief 왼쪽은 저장된 팔레트를 유지하고 오른쪽만 초안의 배율·기호와 선택 색상을 미리 보여 준다.
    pub(super) fn accessibility_content(
        &self, contents: Div, scale_factor: f32, applied: Option<SystemColors>, cx: &mut Context<Self>,
    ) -> Div
    {
        let (description, preview) = if self.draft.use_studio_colors || !cfg!(windows)
        {
            ("미리보기 · Studio 색상", None)
        }
        else
        {
            match active_windows_contrast()
            {
                Ok(Some(colors)) => ("미리보기 · Windows 대비 테마", Some(colors)),
                Ok(None) => ("미리보기 · Windows 대비 테마 꺼짐", None),
                Err(()) => ("대비 상태 미확인 · Studio 색상으로 표시", None),
            }
        };
        contents.text_sm().gap_2()
            .child(div().w_full().min_w_0().flex().flex_wrap().gap_3()
                .child(self.accessibility_options(scale_factor, applied, cx))
                .child(self.accessibility_preview(description, preview)))
            .child(system_label("preferences-accessibility-scope",
                "본창과 분리 메모에 적용합니다. Windows 설정은 유지합니다.".to_owned(), applied))
    }
}
