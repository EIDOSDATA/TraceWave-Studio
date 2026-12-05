//! @brief 독립 적분과 도체 극한을 사용해 기준식의 수치 및 상태를 검증한다.

use super::*;

/// @brief 반파장 도선의 축과 대칭 및 구면 Simpson 적분으로 기준 지향성을 확인한다.
#[test]
fn integrated_dipole_directivity()
{
    let angles: Vec<_> = (0..=360).map(|i| f64::from(i) / 2.0).collect();
    let pattern = halfwave_power_pattern(&json!(angles)).unwrap();
    assert_eq!(pattern[0], 0.0);
    assert!((pattern[180] - 1.0).abs() < 2e-15);
    assert_eq!(pattern[360], 0.0);
    for (first, second) in pattern.iter().zip(pattern.iter().rev())
    {
        assert!((first - second).abs() < 1e-14);
    }
    let signed_sum: f64 = pattern.iter().zip(&angles).enumerate().map(|(index, (power, angle))|
    {
        let weight = match index
        {
            0 | 360 => 1.0,
            index if index % 2 == 0 => 2.0,
            _ => 4.0,
        };
        weight * power * angle.to_radians().sin()
    }).sum();
    let directivity = 2.0 / (0.5_f64.to_radians() / 3.0 * signed_sum);
    assert!((directivity - 1.64092237698).abs() < 1e-8);
    assert_eq!(halfwave_power_pattern(&json!([5e-324])).unwrap(), vec![0.0]);
}

/// @brief 첫 방위각 판정의 통과와 나머지 각도의 관찰 및 물리 검증 권한을 확인한다.
#[test]
fn dipole_preserves_scope_and_validation_boundaries()
{
    let theta = json!([0, 90, 180]);
    let power = json!([[0, 0.3], [1, 1], [0, 0]]);
    let metrics = json!({"directivity_linear": DIPOLE_DIRECTIVITY, "radiation_efficiency": 1});
    let result = assess_dipole(&theta, &power, &metrics).unwrap();
    assert_eq!(result["status"], "passed");
    assert_eq!(result["maximum_pattern_error"], 0.0);
    assert_eq!(result["maximum_pattern_error_all_phi"], 0.3);
    assert_eq!(result["formal_convergence"], "not_established");
    assert_eq!(result["physics_validated"], false);
    assert_eq!(result["measurement_validated"], false);

    let metrics = json!({"directivity_linear": 2, "radiation_efficiency": 1.3});
    let result = assess_dipole(&theta, &power, &metrics).unwrap();
    assert_eq!(result["status"], "requires_review");
    assert_eq!(result["passed"], false);
    assert!(matches!(assess_dipole(&theta, &json!([[0], [1, 0], [0]]), &metrics), Err(Error::Schema(_))));
    assert!(matches!(assess_dipole(&theta, &json!([[0], [1.1], [0]]), &metrics), Err(Error::Schema(_))));
    assert!(matches!(assess_dipole(&theta, &power, &Value::Null), Err(Error::Schema(_))));
    assert!(matches!(halfwave_power_pattern(&json!([true])), Err(Error::Schema(_))));
    assert!(matches!(halfwave_power_pattern(&json!(vec![0; 362])), Err(Error::Schema(_))));
}

/// @brief 얇은 도체의 직류 저항·내부 인덕턴스와 두꺼운 도체의 반공간 병렬 극한을 확인한다.
#[test]
fn symmetric_sheet_dc_and_thick_limits()
{
    let conductivity = 5.8e7;
    let permeability = 4e-7 * PI;
    let (_, thin) = symmetric_sheet_impedance(1.0, conductivity, 1e-6, permeability).unwrap();
    assert!((thin.re * conductivity * 1e-6 - 1.0).abs() < 1e-12);
    assert!((thin.im / (2.0 * PI * permeability * 1e-6 / 12.0) - 1.0).abs() < 1e-10);
    let (depth, thick) = symmetric_sheet_impedance(2.4e9, conductivity, 1e-3, permeability).unwrap();
    let parallel = (PI * 2.4e9 * permeability / conductivity).sqrt() / 2.0;
    assert!((thick.re / parallel - 1.0).abs() < 1e-13);
    assert!((thick.im / parallel - 1.0).abs() < 1e-13);
    assert!((depth * 1e6 - 1.348964479).abs() < 1e-8);
    assert!(matches!(symmetric_sheet_impedance(f64::MAX, conductivity, 1e-6, permeability),
        Err(Error::Resource(_))));
    assert!(matches!(sheet_reference(&json!({"frequency_hz": false})), Err(Error::Schema(_))));
}
