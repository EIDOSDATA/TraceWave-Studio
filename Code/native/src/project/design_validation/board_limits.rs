//! @brief 설계 규칙과 수치 연구에서 같은 기판 제약 순서와 mm 단위를 사용한다.

use super::{rows, scalar};
use crate::{Result, physical_setup};
use serde_json::Value;

pub(in crate::project) use crate::project::design_edit::target::BOARD_LIMITS;

/// @brief 표시 단위에 관계없이 길이를 SI 원본에서 읽고 기하 검사의 범위를 유지한다.
fn length(document: &Value, value: &Value) -> Option<f64>
{
    scalar(document, value, "length").ok().flatten().filter(|v| v.abs() <= 1000.0)
}

/// @brief 표면층이 있으면 해당 층과 간격까지 포함한다. 미정인 두께는 계산하지 않는다.
fn thickness(document: &Value) -> Result<Option<f64>>
{
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let layers = rows(&document["stackup"]);
    if layers.is_empty()
    {
        return Ok(None);
    }
    for layer in layers
    {
        let Some((z, depth)) = length(document, &layer["z_min"]).zip(length(document, &layer["thickness"])) else
        {
            return Ok(None);
        };
        low = low.min(z);
        high = high.max(z + depth);
    }
    let setup = physical_setup::model(document)?;
    if rows(&setup["surfaces"]).is_empty()
    {
        return Ok(Some(high - low));
    }
    Ok(physical_setup::stack_review(document, &setup)?["full_extent_si"].as_f64())
}

/// @brief 기판 X·Y 크기, 원형 지름, 적층 전체 두께의 SI 수량을 마지막에 한 번만 mm로 환산한다.
pub(in crate::project) fn board_sizes(document: &Value) -> Result<[Option<f64>; 4]>
{
    let outline = &document["board"]["outline"];
    let [width, height, diameter] = if outline["kind"] == "circle"
    {
        [length(document, &outline["radius"]).map(|radius| 2.0 * radius); 3]
    }
    else
    {
        [length(document, &outline["width"]), length(document, &outline["height"]), None]
    };
    let sizes = [width, height, diameter, thickness(document)?];
    Ok(sizes.map(|size| size.map(|meters| meters * 1000.0).filter(|n| n.is_finite())))
}
