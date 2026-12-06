//! @brief 직접 입력과 판·적용 범위를 가진 원문 프리셋을 새 목표 초안에 연결한다.

use super::{BandDraft, TargetBandView, Workspace, control, label, named_control, rows, section_title};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;

impl TargetBandView
{
    pub(super) fn render_creation_picker(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let presets = div().id("target-creation-presets").accessibility_id("target-creation-presets")
            .role(Role::Group).aria_label("원문 프리셋").flex().flex_col().gap_1()
            .children(rows(&report["band_presets"]).iter().enumerate().filter_map(|(index, preset)| {
                let id = preset["id"].as_str()?.to_owned();
                let name = preset["name"].as_str()?.to_owned();
                let version = preset["version"].as_str()?;
                let scope = preset["scope"].as_str()?;
                let detail = format!("{version} · {scope}");
                Some(div().flex().flex_wrap().gap_2().items_center().p_1().bg(rgb(0xecf2f8))
                    .child(named_control(format!("target-creation-{id}"), name, 111 + index as isize)
                        .aria_description(detail.clone())
                        .on_click(cx.listener(move |view, _, window, cx| view.choose_target_draft(Some(&id), window, cx))))
                    .child(label(format!("target-creation-detail-{index}"), detail)))
            }));
        self.edit_status(div().w_full().flex().flex_col().gap_2()
            .child(section_title("새 목표의 입력 방식"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("target-creation-direct", "직접 입력", 110).track_focus(&self.direct_creation_focus)
                    .on_click(cx.listener(|view, _, window, cx| view.choose_target_draft(None, window, cx))))
                .child(control("target-creation-cancel", "취소", 130)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_target_creation(window, cx)))))
            .child(section_title("원문 프리셋")).child(presets))
    }
}

impl Workspace
{
    pub(super) fn open_target_creation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if self.project.head() == band.revision
            {
                band.creation_picker = true;
                band.edit_error = None;
                self.scroll.set_offset(Default::default());
                band.direct_creation_focus.focus(window, cx);
            }
            else
            {
                band.edit_error = Some("현재 편집 개정이 저장본과 다릅니다. 변경을 저장하거나 복구에서 검토하십시오.".to_owned());
            }
            cx.notify();
        }
    }

    fn choose_target_draft(&mut self, preset: Option<&str>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            match self.project.desktop_target_draft(preset)
            {
                Ok(report) =>
                {
                    band.creation_picker = false;
                    band.edit_error = None;
                    self.scroll.set_offset(Default::default());
                    band.draft = Some(BandDraft::new_target(&report, preset, band.revision,
                        band.creation_focus.clone(), self.scroll.clone(), window, cx));
                }
                Err(error) => band.edit_error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn cancel_target_creation(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            band.creation_picker = false;
            band.edit_error = None;
            self.scroll.set_offset(Default::default());
            band.creation_focus.focus(window, cx);
            cx.notify();
        }
    }
}
