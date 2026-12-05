//! @brief 같은 순서의 기존 적층에 원문 두께와 상대 높이를 보존한다.

use super::*;

const WRONG_ORDER: Error = Error::Schema("원문과 현재 적층의 아래에서 위로 나열한 도체 및 유전체 순서가 다릅니다.");
const UNRESOLVED_STACK: Error = Error::Schema("명시된 아래 기준면과 연속된 기존 층 위치가 있어야 두께를 반영할 수 있습니다.");
const JOIN_TOLERANCE_MM: f64 = 2e-6;
const CHANGE_TOLERANCE_MM: f64 = 1e-9;

/// @brief 아래 기준면, 기존 층 ID와 재료를 유지하면서 선언 두께를 채택한다.
pub(super) fn adopt(store: &mut Store<'_>, mapping: &Mapping<'_>, source_rows: &[Value]) -> Result<()>
{
    let original = rows(&store.document["stackup"])?;
    let mut order = (0..original.len()).collect::<Vec<_>>();
    order.sort_by_key(|&index| original[index]["order"].as_u64());
    let pairs: Vec<_> = order.iter().copied().zip(source_rows.iter().rev()).collect();
    if source_rows.is_empty() || source_rows.len() != original.len()
        || pairs.iter().any(|(index,source)| original[*index]["role"] != source["role"])
    {
        return Err(WRONG_ORDER);
    }
    let levels = order.iter().map(|&index| {
        let row = &original[index];
        let scalar = |key| stored_quantity(store.document,&row[key],"length","mm").map_err(|_| UNRESOLVED_STACK);
        Ok((scalar("z_min")?,scalar("thickness")?))
    }).collect::<Result<Vec<_>>>()?;
    if levels.windows(2).any(|pair| (pair[1].0-pair[0].0-pair[0].1).abs() > JOIN_TOLERANCE_MM)
    {
        return Err(UNRESOLVED_STACK);
    }
    let mut lower = levels[0].0;
    for ((index,source),(current,thickness)) in pairs.into_iter().zip(levels)
    {
        let name = field(&source["layer"])?;
        let origin = format!("stack:{name}");
        let reference = model::reference(store.upload,&origin);
        let row = &mut store.document["stackup"][index];
        let id = identity(&row["id"])?;
        if mapping.layers.get(name).is_some_and(|target| *target != row["id"].as_str())
        {
            return Err(Error::Conflict("적층 순서의 도체층과 지정한 원문 대응이 다릅니다."));
        }
        let width = model::number(&source["thickness_mm"])?;
        if width <= 0.0
        {
            return Err(WRONG_ORDER);
        }
        if (current-lower).abs() > CHANGE_TOLERANCE_MM
        {
            row["z_min"] = model::length(lower,&reference);
        }
        if (thickness-width).abs() > CHANGE_TOLERANCE_MM
        {
            row["thickness"] = model::length(width,&reference);
        }
        lower += width;
        store.bind(&origin,"stackup",id);
    }
    Ok(())
}
