//! @brief 고정한 회로망 곡선을 A·B의 정확 주파수 비교와 독립적으로 관리한다.

use super::{ComparisonView, controls::channel_name, same_result, summary::reference};
use crate::result_view::network::OverlayLine;
use serde_json::Value;
use tracewave_core::Project;

mod controls;
mod layout;
mod marker;
mod readout;
mod visit;

pub(in crate::result_view) use visit::Visit;

#[cfg(test)]
mod tests;

pub(super) use controls::Curves;

const LIMIT: usize = 8;
const COLORS: [u32; LIMIT] = [0x1164bf, 0xb45309, 0x007763, 0x8149ad, 0xb6295e, 0x00718b, 0x756318, 0x415575];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Axis
{
    Scattering,
    Impedance,
    Admittance,
}

impl Axis
{
    const ALL: [Self; 3] = [Self::Scattering, Self::Impedance, Self::Admittance];

    /// @brief 기호와 저장 단위를 함께 검사해 크기의 표시 축을 고정한다.
    fn read(detail: &Value) -> Result<Self, String>
    {
        let info = &detail["descriptor"];
        match (info["parameter_kind"].as_str(), info["unit"].as_str())
        {
            (Some("S"), Some("1")) => Ok(Self::Scattering),
            (Some("Z"), Some("ohm")) => Ok(Self::Impedance),
            (Some("Y"), Some("S")) => Ok(Self::Admittance),
            _ => Err("자료의 종류와 단위를 확인한 뒤 다시 선택하세요.".to_owned()),
        }
    }

    fn labels(self) -> (&'static str, &'static str)
    {
        match self
        {
            Self::Scattering => ("S", "dB"),
            Self::Impedance => ("Z", "Ω"),
            Self::Admittance => ("Y", "S"),
        }
    }
}

struct Curve
{
    detail: Value,
    channel: [usize; 2],
    axis: Axis,
    points: Vec<(f64, Option<f64>)>,
    marker: Option<usize>,
    visible: bool,
}

impl Curve
{
    fn name(&self) -> &str
    {
        self.detail["label"].as_str().unwrap_or("결과")
    }

    fn channel_name(&self) -> String
    {
        channel_name(self.axis.labels().0, self.channel)
    }

    fn plane(&self) -> String
    {
        reference(&self.detail["descriptor"], self.channel)
    }

    /// @brief 숨긴 자료를 다시 켤 때도 처음 고정한 원본을 검증한다.
    fn reload(&mut self, project: &Project) -> Result<(), String>
    {
        self.points = project.pinned_magnitude_curve(&self.detail["source"], &self.detail["pin"], self.channel)
            .map_err(|error| error.to_string())?;
        self.visible = true;
        Ok(())
    }
}

#[derive(Default)]
struct Library
{
    slots: [Option<Curve>; LIMIT],
    selected: Option<usize>,
}

impl Library
{
    /// @brief 같은 이름의 다른 개정은 허용하고 같은 원본은 숨겨진 상태에서도 중복 등록하지 않는다.
    fn available(&self, detail: &Value) -> Result<usize, String>
    {
        if let Some(slot) = self.slots.iter().position(|entry|
            entry.as_ref().is_some_and(|curve| same_result(&curve.detail, detail)))
        {
            return Err(format!("이미 {}번 곡선에 고정한 원본입니다. 다른 채널은 이 곡선을 빼고 추가하세요.", slot + 1));
        }
        self.slots.iter().position(Option::is_none)
            .ok_or_else(|| "곡선은 최대 8개입니다. 숨긴 자료도 포함하므로 목록에서 하나를 뺀 뒤 추가하세요.".to_owned())
    }

    /// @brief 조회가 끝난 자료만 목록에 반영한다. 다른 곡선의 번호와 색은 이동하지 않는다.
    fn add(&mut self, project: &Project, detail: &Value, channel: [usize; 2]) -> Result<usize, String>
    {
        let slot = self.available(detail)?;
        let axis = Axis::read(detail)?;
        let mut curve = Curve { detail: detail.clone(), axis, channel, points: Vec::new(), marker: None, visible: false };
        curve.reload(project)?;
        self.slots[slot] = Some(curve);
        self.selected = Some(slot);
        Ok(slot)
    }

    /// @brief 제거한 위치 다음 곡선, 없으면 바로 앞 곡선으로 돌아간다.
    fn remove(&mut self, slot: usize)
    {
        self.slots[slot] = None;
        self.selected = (slot + 1..LIMIT).chain((0..slot).rev()).find(|&index| self.slots[index].is_some());
    }

    fn visible(&self) -> usize
    {
        self.slots.iter().flatten().filter(|entry| entry.visible).count()
    }

    /// @brief 같은 단위의 선끼리만 모으고 선택한 곡선을 마지막에 그린다.
    fn lines(&self, axis: Axis) -> Vec<OverlayLine>
    {
        let mut lines = self.slots.iter().enumerate().filter_map(|(slot, entry)|
        {
            let curve = entry.as_ref()?;
            if curve.axis != axis || !curve.visible
            {
                return None;
            }
            Some(OverlayLine { number: slot + 1, color: COLORS[slot], points: curve.points.clone() })
        }).collect::<Vec<_>>();
        lines.sort_by_key(|line| Some(line.number - 1) == self.selected);
        lines
    }
}

impl ComparisonView
{
    /// @brief 현재 B를 추가할 때만 승인한 포트 순열을 적용한다. 이미 그린 곡선은 채널을 고정한다.
    fn curve_channel(&self, detail: &Value) -> [usize; 2]
    {
        if !same_result(&self.original[0], detail) && same_result(&self.original[1], detail) && !self.order.is_empty()
        {
            return self.channel.map(|port| self.order[port]);
        }
        self.channel
    }
}
