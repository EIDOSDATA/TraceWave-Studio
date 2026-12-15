//! @brief 고정 원본의 실제 주파수에서만 다른 곡선의 기록 번호와 크기를 읽는다.

use super::{Axis, Curve, Library};
use crate::result_view::status;
use gpui::{Div, div, prelude::*, rgb};

pub(super) struct Readout
{
    pub(super) index: usize,
    pub(super) hz: f64,
    pub(super) label: String,
    pub(super) peers: Vec<(usize, String)>,
}

impl Curve
{
    /// @brief 유효하지 않은 크기나 로그로 표시할 수 없는 영점을 미기록 주파수와 구별한다.
    fn sample_text(&self, slot: usize, index: Option<usize>) -> String
    {
        let name = format!("{}번 {} ", slot + 1, self.channel_name());
        let Some(index) = index else
        {
            return format!("{name}· 주파수 미기록");
        };
        let unit = self.axis.labels().1;
        let magnitude = match self.points[index].1.filter(|value| value.is_finite())
        {
            Some(value) if value.abs() >= 1e8 || (value != 0. && value.abs() < 1e-8) => format!("{value:.8e} {unit}"),
            Some(value) => format!("{value:.8} {unit}"),
            None => "크기 미표시".to_owned(),
        };
        format!("{name}· 표본 {} · {magnitude}", index + 1)
    }
}

impl Library
{
    /// @brief 선택한 선이 숨겨졌거나 다른 축에 있으면 해당 축에서 가장 앞선 번호를 조작 대상으로 삼는다.
    pub(super) fn target(&self, axis: Axis) -> Option<usize>
    {
        self.selected.into_iter().chain(0..self.slots.len()).find(|&slot|
        {
            self.slots[slot].as_ref().is_some_and(|line| line.visible && line.axis == axis && !line.points.is_empty())
        })
    }

    /// @brief 표시용 반올림과 무관하게 원본 Hz가 일치하는 표본만 나란히 표시한다.
    pub(super) fn readout(&self, axis: Axis) -> Option<Readout>
    {
        let slot = self.selected?;
        let line = self.slots[slot].as_ref().filter(|line| line.visible && line.axis == axis)?;
        let index = line.marker?;
        let hz = line.points.get(index)?.0;
        let label = format!("{:.9} GHz · {}", hz / 1e9, line.sample_text(slot, Some(index)));
        let peers = self.slots.iter().enumerate().filter_map(|(other, entry)|
        {
            let peer = entry.as_ref()?;
            if slot == other || !peer.visible || peer.axis != axis
            {
                return None;
            }
            let found = peer.points.iter().position(|point| point.0 == hz);
            Some((other + 1, peer.sample_text(other, found)))
        }).collect();
        Some(Readout { index, hz, label, peers })
    }
}

impl Readout
{
    /// @brief 그래프에 초점을 둔 채로 원래 정밀도의 주파수와 각 선의 기록 유무를 읽는다.
    pub(super) fn caption(&self) -> String
    {
        let mut text = format!("{} · 원본 {} Hz", self.label, self.hz);
        for (_, peer) in &self.peers
        {
            text.push_str(" · ");
            text.push_str(peer);
        }
        text
    }

    /// @brief 번호와 채널을 함께 표시해 색을 구별하지 않아도 원본을 찾을 수 있게 한다.
    pub(super) fn render(self, kind: &str) -> Div
    {
        let id = format!("comparison-curves-{kind}");
        div().flex().flex_col().min_w_0().px_2().py_1().border_l_2().border_color(rgb(0x654698)).bg(rgb(0xf2f5fa))
            .child(status(format!("{id}-marker"), self.label).text_color(rgb(0x183f6e)))
            .child(div().flex().flex_wrap().gap_x_3().children(self.peers.into_iter().map(|(number, text)|
            {
                status(format!("{id}-match-{number}"), text).text_xs()
            })))
    }
}
