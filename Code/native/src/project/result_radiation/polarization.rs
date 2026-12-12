//! @brief 원래 복소 전계의 정확한 행렬식으로 편파 상태를 계산한다.

use crate::{Error, Result};
use num_rational::BigRational;
use num_traits::{Signed, ToPrimitive, Zero};
use serde_json::{Value, json};

#[cfg(test)]
mod circular_tests;

pub(super) type Complex = [f64; 2];

pub(super) struct Polarization
{
    pub right: Complex,
    pub left: Complex,
    pub report: Value,
}

pub(super) fn convention() -> Value
{
    json!({"profile":"rfad.polarization.openems/0.1","phasor":"exp(+j*omega*t)",
        "spherical_basis":"right_handed_e_theta_e_phi_e_r","propagation":"outward_e_r",
        "circular_basis":"openEMS_0.37.0_E_cprh_E_cplh","rh_formula":"exp(+j*phi)*(Etheta+j*Ephi)/sqrt(2)",
        "lh_formula":"exp(-j*phi)*(Etheta-j*Ephi)/sqrt(2)","definition_source":"https://docs.openems.de/en/latest/python/openEMS/nf2ff.html",
        "inspected_source_sha256":"f9efb634b16439e92ec398df8e92571374fc28ad0cc65237d10bd461255142e2",
        "angle_policy":"original_requested_degrees_double_precision",
        "native_angle_precision":"HDF5_phi_and_native_sin_cos_float32_roundoff_is_preserved_in_original","physics_validated":false})
}

/// @brief 작은 전계에서도 원형 성분, 상대 위상과 정확한 선편파 상태를 구분한다.
pub(super) fn analyze(theta: Complex, phi: Complex, azimuth: f64) -> Result<Polarization>
{
    let [tr,ti] = theta;
    let [pr,pi] = phi;
    let [right, left] = circular_components(theta, phi, azimuth);
    let theta_length = norm(theta);
    let phi_length = norm(phi);
    let relative = if theta_length > 0. && phi_length > 0.
    {
        let [re,im] = product(phi.map(|v| v/phi_length),[tr/theta_length,-ti/theta_length]);
        Some(im.atan2(re).to_degrees())
    }
    else
    {
        None
    };
    let mut report = json!({"rhcp_ri":right,"lhcp_ri":left,"relative_phase_deg":relative,
        "relative_phase_state":if relative.is_some() {"defined"} else {"undefined_zero_component"},
        "axial_ratio":null,"axial_ratio_db":null,"axial_ratio_state":"undefined_zero_field"});
    let scale = theta_length.max(phi_length);
    if scale > 0.
    {
        let exact = (rational(tr)?*rational(pi)?-rational(ti)?*rational(pr)?).abs();
        if exact.is_zero()
        {
            report["axial_ratio_state"] = json!("infinite_linear");
        }
        else if scale.is_finite() && is_circular(theta, phi)
        {
            report["axial_ratio"] = json!(1.0);
            report["axial_ratio_db"] = json!(0.0);
            report["axial_ratio_state"] = json!("circular");
        }
        else
        {
            let t = theta.map(|v| v/scale);
            let p = phi.map(|v| v/scale);
            let t2 = norm(t).powi(2);
            let p2 = norm(p).powi(2);
            let cross = t[0]*p[0]+t[1]*p[1];
            let major_squared = (t2+p2+(t2-p2).hypot(2.*cross))/2.;
            let magnitude = rational(scale)?;
            let ratio = (rational(major_squared)?*&magnitude*&magnitude/exact).to_f64().unwrap_or(f64::INFINITY);
            if ratio.is_finite()
            {
                let ratio = ratio.max(1.0);
                report["axial_ratio"] = json!(ratio);
                report["axial_ratio_db"] = json!(20.0 * ratio.log10());
                report["axial_ratio_state"] = json!("elliptical");
            }
            else
            {
                report["axial_ratio_state"] = json!("overflow");
            }
        }
    }
    Ok(Polarization {right,left,report})
}

/// @brief 정규화로 서로 다른 성분이 같아지기 전에 원래 두 복소 전계가 정확히 ±90도 회전 관계인지 판정한다.
fn is_circular([tr, ti]: Complex, [pr, pi]: Complex) -> bool
{
    (tr == pi && ti == -pr) || (tr == -pi && ti == pr)
}

/// @brief 같은 개방 경계 규약으로 우원편파와 좌원편파 복소 성분을 반환한다.
pub(super) fn circular_components([tr,ti]: Complex, [pr,pi]: Complex, azimuth: f64) -> [Complex; 2]
{
    let divisor = 2_f64.sqrt();
    let (sin,cos) = azimuth.to_radians().sin_cos();
    [product([cos,sin],[tr/divisor-pi/divisor,ti/divisor+pr/divisor]),
        product([cos,-sin],[tr/divisor+pi/divisor,ti/divisor-pr/divisor])]
}

pub(super) fn norm([re,im]: Complex) -> f64
{
    re.hypot(im)
}

fn product([ar,ai]: Complex,[br,bi]: Complex) -> Complex
{
    [ar*br-ai*bi,ar*bi+ai*br]
}

fn rational(value: f64) -> Result<BigRational>
{
    BigRational::from_float(value).ok_or(Error::Integrity("편파의 원래 복소 성분은 유한해야 합니다."))
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn exact_determinant_preserves_a_nearly_linear_polarization()
    {
        let eps = f64::EPSILON;
        let theta = [1.,1.+eps];
        let phi = [1.+eps,1.+2.*eps];
        assert_eq!(theta[0]*phi[1],theta[1]*phi[0]);
        let value = analyze(theta,phi,0.).unwrap();
        assert_eq!(value.report["axial_ratio_state"],"elliptical");
        let ratio = value.report["axial_ratio"].as_f64().unwrap();
        assert!((ratio * eps.powi(2) / 4. - 1.).abs() < 1e-14);
    }

    #[test]
    fn zero_linear_circular_and_overflow_remain_distinct()
    {
        for (theta,phi,status) in [([0.,0.],[0.,0.],"undefined_zero_field"),
            ([1.,0.],[2.,0.],"infinite_linear"),([1e-300,0.],[0.,1e-300],"circular"),
            ([1.,0.],[1.,f64::from_bits(1)],"overflow")]
        {
            let value = analyze(theta,phi,0.).unwrap();
            assert_eq!(value.report["axial_ratio_state"],status);
            assert_eq!(value.report["axial_ratio"].is_number(),status == "circular");
        }
    }
}
