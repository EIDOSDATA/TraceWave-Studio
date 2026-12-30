//! @brief 화면에 출처 원문과 사용자 변경 사유를 보존하고 저장한 HTTPS 주소만 연다.

use super::{Evidence, TargetBandView, Workspace, control, field, focus::command, named_control, rows};
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeSet;

/// @brief 같은 원문을 한 번만 연결하며 로컬 경로, 자격 정보와 제어 문자를 거부한다.
pub(super) fn links(fields: &Value) -> Vec<(&str, &str)>
{
    let mut seen = BTreeSet::new();
    rows(field(fields, "source_refs")).iter().filter_map(Value::as_str).filter_map(|url|
    {
        let authority = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
        let allowed = !authority.is_empty()
            && authority.bytes().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'-'))
            && !url.chars().any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\');
        (allowed && seen.insert(url)).then_some((url, authority))
    }).collect()
}

impl TargetBandView
{
    /// @brief 원문 링크에 도달할 때 작업대의 가려진 부분을 자동으로 스크롤한다.
    pub(super) fn source_panel(&self, view: &Evidence, fields: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let title = match self.sources
        {
            true => "출처 상세 닫기",
            false => "출처 상세 보기",
        };
        let toggle = control("target-history-source-details", title, 111).aria_expanded(self.sources);
        let mut panel = div().min_w_0().flex().flex_col().gap_1().child(
            view.focus.sources.track(command(toggle, view, cx, |workspace, _, _|
            {
                let band = workspace.target_band.as_mut()?;
                band.sources = !band.sources;
                let view = band.evidence.as_mut()?;
                view.generation = super::Uuid::new_v4();
                Some(view.focus.sources.handle())
            })));
        if self.sources
        {
            let mut original = div().id("target-history-sources").accessibility_id("target-history-sources")
                .role(Role::Group).aria_label("저장 목표 원문과 출처").bg(rgb(0xf6f9fd)).p_2().min_w_0().flex().flex_col().gap_1();
            for (index, (url, authority)) in links(fields).into_iter().enumerate()
            {
                let url = url.to_owned();
                let link = named_control(format!("target-history-open-source-{index}"), format!("원문 열기 · {authority}"),
                    112 + index as isize).role(Role::Link).aria_description(url.clone());
                original = original.child(view.focus.links[index].track(command(link, view, cx, move |workspace, _, cx|
                {
                    let band = workspace.target_band.as_ref()?;
                    if !band.sources
                    {
                        return None;
                    }
                    cx.open_url(&url);
                    Some(band.evidence.as_ref()?.focus.links[index].handle())
                })));
            }
            panel = panel.child(original.child(self.render_sources(fields)));
        }
        panel
    }
}
