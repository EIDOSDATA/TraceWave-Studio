//! @brief Windows 색상, 앱 배율과 색상 외의 상태 단서를 미리 본다.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px, rgb};
use tracewave_core::DesktopPreferences;

use super::{PreferencesView, label, section_title, toggle};
use crate::workspace::{control_frame_base, named_control_frame};

/// @brief Windows 대비 테마의 창과 선택에 사용하는 색상 쌍이다.
#[derive(Clone, Copy)]
pub(crate) struct SystemColors
{
    pub(crate) background: u32,
    pub(crate) foreground: u32,
    pub(crate) selection: u32,
    pub(crate) selection_text: u32,
}

/// @brief 적용 정책이 Windows 대비 테마일 때만 네이티브 색상 쌍을 반환한다.
pub(crate) fn system_colors(preferences: DesktopPreferences) -> Option<SystemColors>
{
    if preferences.use_studio_colors
    {
        return None;
    }
    active_windows_contrast()
}

#[cfg(not(target_os = "windows"))]
fn active_windows_contrast() -> Option<SystemColors>
{
    None
}

#[cfg(target_os = "windows")]
fn active_windows_contrast() -> Option<SystemColors>
{
    use windows::UI::ViewManagement::AccessibilitySettings;
    use windows::Win32::Graphics::Gdi::{
        COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    };

    if !AccessibilitySettings::new().ok()?.HighContrast().ok()?
    {
        return None;
    }
    let color = |index| {
        // @brief 시스템이 관리하는 색상 인덱스에서 COLORREF 값을 읽는다.
        let bgr = unsafe { GetSysColor(index) };
        ((bgr & 0xff) << 16) | (bgr & 0xff00) | ((bgr >> 16) & 0xff)
    };
    Some(SystemColors {
        background: color(COLOR_WINDOW),
        foreground: color(COLOR_WINDOWTEXT),
        selection: color(COLOR_HIGHLIGHT),
        selection_text: color(COLOR_HIGHLIGHTTEXT),
    })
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
        named_control_frame(id, title, order)
    }
}

pub(super) fn system_control(
    id: &'static str, title: &'static str, order: isize, colors: Option<SystemColors>, selected: bool,
) -> Stateful<Div>
{
    system_frame(id, title, order, colors, selected).child(title)
}

pub(super) fn system_label(id: &'static str, text: String, colors: Option<SystemColors>) -> Stateful<Div>
{
    label(id, text).when_some(colors, |text, colors| text.text_color(rgb(colors.foreground)))
}

impl PreferencesView
{
    pub(super) fn accessibility_content(&self, contents: Div, scale_factor: f32, applied: Option<SystemColors>, cx: &mut Context<Self>) -> Div
    {
        let preview = system_colors(self.draft);
        let description = if self.draft.use_studio_colors
        {
            "미리보기 · Studio 색상"
        }
        else if preview.is_some()
        {
            "미리보기 · Windows 대비 테마"
        }
        else if cfg!(windows)
        {
            "미리보기 · Windows 대비 테마 꺼짐"
        }
        else
        {
            "미리보기 · Studio 색상"
        };
        contents.child(section_title("색상과 접근성"))
            .when(cfg!(windows), |content| content.child(toggle(
                "preferences-windows-contrast", "Windows 고대비 설정 따르기", !self.draft.use_studio_colors, 10, applied,
            ).on_click(cx.listener(|view, _, _, cx| {
                view.edit(|draft| draft.use_studio_colors = !draft.use_studio_colors, cx);
            }))))
            .child(system_label("preferences-accessibility-dpi",
                format!("현재 디스플레이 배율 {:.0}%", 100. * scale_factor), applied))
            .child(toggle("preferences-accessibility-scale", "앱 글자와 컨트롤 125%", self.draft.larger_controls, 11, applied).on_click(cx.listener(|view, _, _, cx| {
                    view.edit(|draft| draft.larger_controls = !draft.larger_controls, cx);
                })))
            .child(toggle("preferences-status-symbols", "작업 상태 이름과 기호 함께 표시", !self.draft.hide_status_symbols, 12, applied).on_click(cx.listener(|view, _, _, cx| {
                    view.edit(|draft| draft.hide_status_symbols = !draft.hide_status_symbols, cx);
                })))
            .child(toggle("preferences-focus", "텍스트 입력의 초점 테두리 강조", self.draft.strong_input_focus, 13, applied).on_click(cx.listener(|view, _, _, cx| {
                    view.edit(|draft| draft.strong_input_focus = !draft.strong_input_focus, cx);
                })))
            .child(div().id("preferences-accessibility-preview").accessibility_id("preferences-accessibility-preview")
                .role(Role::Group).aria_label("표시 미리보기").flex().flex_col().gap_2().p_2()
                .border_1().border_color(rgb(preview.map_or(0x8298aa, |colors| colors.foreground)))
                .bg(rgb(preview.map_or(0xf8fafc, |colors| colors.background)))
                .text_color(rgb(preview.map_or(0x152c40, |colors| colors.foreground)))
                .child(section_title(description))
                .child(sample("preferences-preview-completed", "✓", "완료 · 선택한 작업을 마쳤습니다", (0x134b37, 0xe6f4eb), preview, self.draft.hide_status_symbols))
                .child(sample("preferences-preview-warning", "!", "주의 · 입력 확인이 필요합니다", (0x653705, 0xfff2db), preview, self.draft.hide_status_symbols))
                .child(sample("preferences-preview-unknown", "○", "미정 · 아직 자료가 없습니다", (0x153a5e, 0xe9f0f9), preview, self.draft.hide_status_symbols))
                .child(div().id("preferences-preview-focus").accessibility_id("preferences-preview-focus").role(Role::Label)
                    .aria_value("키보드 초점 테두리 미리보기").px_2().py_1().rounded(px(4.))
                    .when(self.draft.strong_input_focus, |box_| box_.border_4())
                    .when(!self.draft.strong_input_focus, |box_| box_.border_2())
                    .border_color(rgb(preview.map_or(0x172e4a, |colors| colors.foreground)))
                    .child("키보드 초점 테두리"))
                .child(system_label("preferences-preview-trace",
                    "비교 결과의 범례 · 첫 원본은 실선, 둘째 원본은 파선".to_owned(), preview)))
    }
}

/// @brief 같은 상태 이름을 화면과 UI Automation에 유지한다.
fn sample(
    id: &'static str, symbol: &'static str, caption: &'static str, regular: (u32, u32),
    colors: Option<SystemColors>, hide_symbol: bool,
) -> Stateful<Div>
{
    let (foreground, background) = colors.map_or(regular, |colors| (colors.foreground, colors.background));
    div().id(id).accessibility_id(id).role(Role::Label).aria_value(caption)
        .flex().gap_2().px_2().py_1().border_1().border_color(rgb(foreground))
        .text_color(rgb(foreground)).bg(rgb(background))
        .when(!hide_symbol, |row| row.child(symbol))
        .child(caption)
}
