//! @brief 저장된 정합 결과에 다른 표본의 전력이나 미평가 값을 붙이지 않는다.

use super::*;
use serde_json::json;

mod recorded;

/// @brief 페이지의 절대 순번과 상태를 확인하고 합계와 복소 반사율을 각각 대조한다.
#[test]
fn power_uses_the_selected_complex_sample_and_absolute_index() -> Result<()>
{
    let dataset = json!({"frequency_hz":[0, 1e9], "sample_status":[[["valid"]], [["valid"]]],
        "values_ri":[[[[0.0, 0.0]]], [[[0.3, 0.4]]]]});
    let page = json!({"offset":1, "total":2, "diagnostics":[{
        "frequency_hz":1e9, "status":"valid", "power_budget":{
            "status":"valid", "before_load_fraction":0.8, "after_load_fraction":0.5,
            "after_reflected_fraction":0.25, "ideal_circuit_loss_fraction":0.25
        }
    }]});
    check_page(&dataset, &page)?;
    for (path, wrong) in [
        ("/offset", json!(0)), ("/total", json!(3)), ("/diagnostics/0/frequency_hz", json!(1.1e9)),
        ("/diagnostics/0/status", json!("missing")), ("/diagnostics/0/power_budget/after_load_fraction", json!(0.4)),
        ("/diagnostics/0/power_budget/before_load_fraction", json!(1.1)),
    ]
    {
        let mut changed = page.clone();
        *changed.pointer_mut(path).unwrap() = wrong;
        assert!(matches!(check_page(&dataset, &changed), Err(Error::Integrity(_))), "{path}");
    }
    let mut balanced = page;
    balanced["diagnostics"][0]["power_budget"]["after_reflected_fraction"] = json!(0.4);
    balanced["diagnostics"][0]["power_budget"]["ideal_circuit_loss_fraction"] = json!(0.1);
    assert!(matches!(check_page(&dataset, &balanced), Err(Error::Integrity(_))));
    Ok(())
}

/// @brief 부하 미기록과 유효 복소값의 전력 미평가를 별도로 두고 0을 수치로 채우지 않는다.
#[test]
fn missing_sample_and_unresolved_power_never_become_zero() -> Result<()>
{
    let dataset = json!({"frequency_hz":[1.5e9, 2e9], "sample_status":[[["missing"]], [["valid"]]],
        "values_ri":[[[null]], [[[1.04, 0.4]]]]});
    let mut page = json!({"offset":0, "total":2, "diagnostics":[
        {"frequency_hz":1.5e9, "status":"missing"},
        {"frequency_hz":2e9, "status":"valid", "power_budget":{"status":"active_or_unresolved",
            "before_load_fraction":null, "after_load_fraction":null, "after_reflected_fraction":null,
            "ideal_circuit_loss_fraction":null}}
    ]});
    check_page(&dataset, &page)?;
    page["diagnostics"][1]["power_budget"]["after_load_fraction"] = json!(0.0);
    assert!(check_page(&dataset, &page).is_err());
    page["diagnostics"][1]["power_budget"]["after_load_fraction"] = Value::Null;
    page["diagnostics"][0]["power_budget"] = json!({"status":"valid"});
    assert!(check_page(&dataset, &page).is_err());
    Ok(())
}
