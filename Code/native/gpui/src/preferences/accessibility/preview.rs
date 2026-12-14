//! @brief 상태 이름, 기호, 선택 색과 초점, 범례를 미리 보고 실제 팔레트의 색상 대비를 읽는다.

use super::*;
use contrast_panel::ContrastReport;

const SAMPLES: [(&str, &str, &str, u32, u32); 3] = [
    ("preferences-preview-completed", "✓", "완료 · 선택한 작업을 마쳤습니다", 0x134b37, 0xe6f4eb),
    ("preferences-preview-warning", "!", "주의 · 입력 확인이 필요합니다", 0x653705, 0xfff2db),
    ("preferences-preview-unknown", "○", "미정 · 아직 자료가 없습니다", 0x153a5e, 0xe9f0f9),
];

/// @brief 시스템 테마에서는 상태 세 종류 모두 Windows의 창과 글자색을 사용한다.
fn palette(colors: Option<SystemColors>) -> [(u32, u32); 3]
{
    SAMPLES.map(|(_, _, _, text, fill)| colors.map_or((text, fill), |value| (value.foreground, value.background)))
}

impl PreferencesView
{
    /// @brief 초안에만 적용한 배율을 본문 예시에 사용하고 실제 앱 배율은 적용 시점에 갱신한다.
    pub(super) fn accessibility_preview(&self, description: &'static str, colors: Option<SystemColors>) -> Stateful<Div>
    {
        let (text, fill) = colors.map_or((0x20344c, 0xffffff), |colors| (colors.foreground, colors.background));
        let selection = colors.map_or((0x20344c, 0xc3ddf5), |colors| (colors.selection_text, colors.selection));
        let edge = colors.map_or(0xd5deea, |colors| colors.foreground);
        let samples = palette(colors);
        let details = div().min_w_0().flex().flex_col().gap(px(3.)).line_height(gpui::rems(19. / 16.))
            .child(ContrastReport::new(samples, selection).draw(colors))
            .child(trace_sample(text));
        let size = if self.draft.larger_controls
        {
            17.5
        }
        else
        {
            14.
        };
        let heading = description.replace("Windows 대비 테마", "대비 테마");
        let title = div().id("preferences-preview-title").accessibility_id("preferences-preview-title")
            .role(Role::Group).aria_label(description).px_1().border_1().border_color(rgb(edge))
            .focus(move |title| title.border_color(rgb(text)).underline())
            .child(section_title(heading).text_sm());
        div().id("preferences-accessibility-preview").accessibility_id("preferences-accessibility-preview")
            .role(Role::Group).aria_label("표시 미리보기").flex_1().min_w(px(282.)).flex().flex_col().gap(px(3.)).p_1()
            .border_1().border_color(rgb(edge)).bg(rgb(fill)).text_color(rgb(text))
            .child(self.controls.track(4, title))
            .children(SAMPLES.iter().zip(samples).map(|(&(id, symbol, caption, _, _), (foreground, background))|
            {
                let visible = if self.draft.hide_status_symbols
                {
                    caption.to_owned()
                }
                else
                {
                    format!("{symbol}  {caption}")
                };
                div().id(id).accessibility_id(id).role(Role::Label).aria_label(caption).aria_value(caption)
                    .text_size(px(size)).px_1().py(px(2.)).border_1().border_color(rgb(foreground))
                    .text_color(rgb(foreground)).bg(rgb(background))
                    .child(visible)
            }))
            .child(self.controls.track_preview(5, focus_sample(self.draft, colors, selection), details))
    }
}

/// @brief 창의 실제 메모 입력처럼 Windows 대비 테마일 때는 초점 강조가 항상 켜진다.
fn focus_sample(draft: DesktopPreferences, colors: Option<SystemColors>, selection: (u32, u32)) -> Stateful<Div>
{
    let (border, caption) = if let Some(palette) = colors
    {
        (palette.focus_border(), "Windows 대비 강조")
    }
    else if draft.strong_input_focus
    {
        (0x172e4a, "강조")
    }
    else
    {
        (0x1464ce, "기본")
    };
    let strong = colors.is_some() || draft.strong_input_focus;
    let title = format!("키보드 초점 테두리 미리보기 · {caption}");
    div().id("preferences-preview-focus").accessibility_id("preferences-preview-focus").role(Role::Group)
        .aria_label(title).aria_value("키보드 초점 테두리 미리보기")
        .px_2().py(px(2.)).rounded(px(4.)).border_color(rgb(border))
        .when(strong, |input| input.border_4())
        .when(!strong, |input| input.border_1())
        .focus(|input| input.underline())
        .child(div().flex().flex_wrap().gap_1()
            .child(div().bg(rgb(selection.1)).text_color(rgb(selection.0)).child("선택"))
            .child(format!("키보드 초점 · {caption}")))
}

/// @brief 색이 같아도 선 모양과 이름으로 두 원본을 식별한다.
fn trace_sample(text: u32) -> Stateful<Div>
{
    let line = || div().flex_none().w(px(6.)).h(px(2.)).bg(rgb(text));
    let sample = |stroke: Div, caption: &'static str|
    {
        div().flex().items_center().gap_1().child(stroke).child(caption)
    };
    let dashed = div().flex_none().flex().gap(px(4.)).children((0..4).map(|_| line()));
    let title = "비교 결과의 범례 · 첫 원본은 실선, 둘째 원본은 파선";
    div().id("preferences-preview-trace").accessibility_id("preferences-preview-trace")
        .role(Role::Label).aria_label(title).aria_value(title)
        .flex().flex_wrap().justify_between().gap_2().px_1()
        .child(sample(line().w(px(36.)), "첫 원본"))
        .child(sample(dashed, "둘째 원본"))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 세 이름과 독립적인 스튜디오 팔레트 및 시스템 대비 테마의 실제 비율을 확인한다.
    #[test]
    fn preview_contrast_follows_the_draft_palette()
    {
        for (text, fill) in palette(None)
        {
            assert!(contrast::ratio(text, fill) > 4.5);
        }
        let system = SystemColors
        {
            foreground: 0xffffff, background: 0, selection: 0x777777, selection_text: 0xffffff,
        };
        let colors = palette(Some(system));
        assert_eq!(colors, [(0xffffff, 0); 3]);
        let label = ContrastReport::new(colors, (system.selection_text, system.selection)).description();
        assert!(label.contains("선택 미달 · 기준 4.5대 1"));
        assert!(label.contains("완료 21.00 · 주의 21.00 · 미정 21.00 · 선택 4.48"));
    }
}
