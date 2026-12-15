//! @brief 복소 자료의 내보내기는 비교 목록에서 고정한 채널을 기준으로 원본 전체를 연다.

use super::{COLORS, ComparisonView, Curve, OverlayLine, same_result};
use crate::result_view::{ResultView, Tab, network::overlay_plot, rf::Origins, source_conditions, status, workbench::command};
use crate::workspace::{Workspace, named_control};
use gpui::{Context, Div, FocusHandle, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;

/// @brief 예비 선택과 마커, 비교 쌍에 손대지 않고 실제로 연 원본만 보관한다.
pub(in crate::result_view) struct Visit
{
    slot: usize,
    curve: Curve,
    origins: Origins,
}

impl Visit
{
    /// @brief 다른 개정의 동명 자료나 바뀐 파일은 표시하기 전에 차단한다.
    fn read(project: &Project, slot: usize, pinned: &Curve) -> Result<Box<Self>, String>
    {
        let source = &pinned.detail["source"];
        let mut origins = Origins::default();
        origins.select(project, source).map_err(|error| error.to_string())?;
        let detail = project.describe_result(source).map_err(|error| error.to_string())?;
        if !same_result(&pinned.detail, &detail)
        {
            return Err("고정 당시와 원본이 다릅니다. 개정과 자료 지문을 확인하세요.".to_owned());
        }
        let mut curve = Curve
        {
            detail,
            channel: pinned.channel,
            axis: pinned.axis,
            points: Vec::new(),
            marker: None,
            visible: false,
        };
        curve.reload(project)?;
        Ok(Box::new(Self { slot, curve, origins }))
    }

    pub(in crate::result_view) fn properties(&self, identity: Div) -> Div
    {
        div().child(source_conditions("network", &self.curve.detail, identity, self.curve.plane()))
    }
}

impl ComparisonView
{
    /// @brief 목록을 접었거나 선택한 선을 숨긴 상태에서도 번호와 채널로 열 대상을 밝힌다.
    pub(super) fn open_curve(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let slot = self.curves.library.selected?;
        let curve = self.curves.library.slots[slot].as_ref()?;
        let title = format!("{}번 {} 원본 열기", slot + 1, curve.channel_name());
        let button = named_control("comparison-curve-open", title, 46);
        let generation = self.curves.generation;
        Some(self.curves.open.track_section(self.page_command(button, cx, move |view, project|
        {
            let curves = &mut view.comparison.curves;
            if curves.generation != generation || curves.library.selected != Some(slot)
            {
                return None;
            }
            curves.change();
            match Visit::read(project, slot, curves.library.slots[slot].as_ref()?)
            {
                Ok(visit) =>
                {
                    view.export.reset();
                    view.visit = Some(visit);
                    view.tab = Tab::Network;
                    Some(curves.back.handle())
                }
                Err(error) => Some(curves.failure(format!("{}번 원본을 열 수 없습니다. {error}", slot + 1))),
            }
        })))
    }
}

impl ResultView
{
    /// @brief 화면의 속성, 원본 목록과 내보내기는 항상 같은 자료를 참조한다.
    pub(in crate::result_view) fn displayed_detail(&self) -> &Value
    {
        self.visit.as_ref().map_or(&self.detail, |visit| &visit.curve.detail)
    }

    pub(in crate::result_view) fn displayed_origins(&self) -> &Origins
    {
        self.visit.as_ref().map_or(&self.origins, |visit| &visit.origins)
    }

    /// @brief 기존 곡선 목록과 접힘을 보존하고 이번에 사용한 원본 열기 단추로 돌아간다.
    pub(in crate::result_view) fn leave_curve(&mut self) -> Option<FocusHandle>
    {
        self.visit.take()?;
        self.export.reset();
        Some(self.comparison.curves.open.handle())
    }

    /// @brief 한 채널의 그래프와 전체 자료를 게시하는 파일 단위를 구별한다.
    pub(in crate::result_view) fn visit_panel(&self, visit: &Visit, cx: &mut Context<Workspace>) -> Div
    {
        let curves = &self.comparison.curves;
        let generation = curves.generation;
        let back = named_control("comparison-curve-back", "비교로 돌아가기", 42);
        let back = curves.back.track_section(command(back, cx, move |view, _|
        {
            if view.tab != Tab::Network || generation != view.comparison.curves.generation
            {
                return None;
            }
            let focus = view.leave_curve()?;
            view.tab = Tab::Compare;
            Some(focus)
        }));
        let curve = &visit.curve;
        let number = visit.slot + 1;
        let (kind, unit) = curve.axis.labels();
        let line = OverlayLine { number, color: COLORS[visit.slot], points: curve.points.clone() };
        let label = format!("{number}번 · {} · {}점 · {}", curve.channel_name(), curve.points.len(), curve.name());
        div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(div().flex().items_center().min_w_0().gap_2().child(back.flex_none())
                .child(status("comparison-curve-original", label).flex_1().min_w_0().truncate().text_color(rgb(0x20344c))))
            .child(status("comparison-curve-scope", "모든 채널과 당시 조건을 함께 저장합니다.".to_owned()))
            .child(self.export.render(self, cx))
            .child(overlay_plot(vec![line], kind, unit, None))
    }
}
