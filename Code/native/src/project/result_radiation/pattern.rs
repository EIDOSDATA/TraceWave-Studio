//! @brief 해석 결과의 직접 방사 표본을 GUI 그래프의 기록 각도 격자로 투영한다.

mod cut;
mod surface;

use crate::solver::RadiationObservations;
use crate::{Error, Result};

use super::metric_number;
use super::polarization::{circular_components, norm};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RadiationObservable
{
    Total,
    Theta,
    Phi,
    RightCircular,
    LeftCircular,
    Directivity,
    Gain,
    RealizedGain,
}

pub struct RadiationPattern
{
    pub theta_deg: Vec<f64>,
    pub phi_deg: Vec<f64>,
    pub peak_dbi: Option<f64>,
    samples: Vec<RadiationSample>,
}

#[derive(Clone, Copy)]
pub struct RadiationSample
{
    pub normalized_amplitude: f64,
    pub decibels: Option<f64>,
}

impl RadiationPattern
{
    /// @brief θ와 φ의 기록 순서에 해당하는 표본만 반환한다.
    pub fn sample(&self, theta: usize, phi: usize) -> Option<RadiationSample>
    {
        if theta >= self.theta_deg.len() || phi >= self.phi_deg.len()
        {
            return None;
        }
        self.samples.get(theta * self.phi_deg.len() + phi).copied()
    }
}

/// @brief 고정한 주파수에서 시각화가 쓰는 진폭과 원래 dB 수치를 준비한다.
pub(in crate::project) fn from_observations(
    data: RadiationObservations, frequency: usize, quantity: RadiationObservable,
) -> Result<RadiationPattern>
{
    let frame = data.frames.get(frequency).ok_or(Error::Resource("기록하지 않은 방사 주파수입니다."))?;
    let excitation_peak = frame.power_norm.iter().copied().fold(0., f64::max).sqrt();
    let metric = match quantity
    {
        RadiationObservable::Directivity => Some(("directivity_linear", "directivity_dbi")),
        RadiationObservable::Gain => Some(("gain_linear", "gain_dbi")),
        RadiationObservable::RealizedGain => Some(("realized_gain_linear", "realized_gain_dbi")),
        _ => None,
    };
    let peak = metric.map(|(linear, db)| -> Result<_> {
        Ok((metric_number(&frame.metrics, linear)?, metric_number(&frame.metrics, db)?))
    }).transpose()?;
    let samples = frame.power_norm.iter().enumerate().map(|(index, total)| {
        let theta = frame.electric[0][index];
        let phi = frame.electric[1][index];
        let amplitude = match quantity
        {
            RadiationObservable::Theta => norm(theta),
            RadiationObservable::Phi => norm(phi),
            RadiationObservable::RightCircular | RadiationObservable::LeftCircular =>
            {
                let angle = data.phi_deg[index % data.phi_deg.len()];
                let [right, left] = circular_components(theta, phi, angle);
                norm(if quantity == RadiationObservable::RightCircular { right } else { left })
            }
            _ => total.sqrt(),
        } / excitation_peak;
        let decibels = if let Some((linear, _)) = peak
        {
            let value = frame.normalized[index] * linear;
            (value > 0.).then(|| 10. * value.log10())
        }
        else
        {
            (amplitude > 0.).then(|| 20. * amplitude.log10())
        };
        RadiationSample { normalized_amplitude: amplitude, decibels }
    }).collect();
    Ok(RadiationPattern { theta_deg: data.theta_deg, phi_deg: data.phi_deg,
        peak_dbi: peak.map(|(_, db)| db), samples })
}
