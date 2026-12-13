//! @brief 준비 단계에서 각 여기의 CSXCAD 입력을 다시 읽어 고정한 직교 격자와 여섯 경계를 대조한다.

use crate::solver::boundary::Boundary;
use crate::{Error, Result};
use roxmltree::{Document, Node};

#[cfg(test)]
mod tests;

/// @brief 같은 이름의 다른 계층을 대신 고르거나 중복 항목 중 하나만 사용하지 않는다.
fn child<'a, 'input>(parent: Node<'a, 'input>, tag: &str) -> Result<Node<'a, 'input>>
{
    let mut matching = parent.children().filter(|item| item.has_tag_name(tag));
    let item = matching.next().ok_or(Error::Integrity("CSXCAD 입력에 필요한 격자 또는 경계 항목이 없습니다."))?;
    if matching.next().is_some()
    {
        return Err(Error::Integrity("CSXCAD 입력에서 격자 또는 경계 항목이 중복됩니다."));
    }
    Ok(item)
}

/// @brief 직접 생성한 XML의 좌표는 원래 f64가 보존되므로 근사치나 누락된 축을 인정하지 않는다.
fn check_axis(node: Node<'_, '_>, expected: &[f64]) -> Result<()>
{
    let count = node.attribute("Qty").and_then(|value| value.parse::<usize>().ok());
    if count != Some(expected.len()) || expected.len() < 2 || node.children().count() != 1
    {
        return Err(Error::Integrity("CSXCAD 축의 격자선 개수 또는 형식이 다릅니다."));
    }
    let mut actual = node.text().unwrap_or_default().split(',');
    for coordinate in expected
    {
        if !coordinate.is_finite() || actual.next().and_then(|value| value.parse::<f64>().ok()) != Some(*coordinate)
        {
            return Err(Error::Integrity("CSXCAD 격자선 좌표가 준비한 격자와 다릅니다."));
        }
    }
    if actual.next().is_some()
    {
        return Err(Error::Integrity("CSXCAD 축에 준비한 격자에 없는 좌표가 있습니다."));
    }
    Ok(())
}

/// @brief 모형 단위와 좌표계, 축 순서 및 경계면 위치를 확인한 입력만 준비 보고서에 넘긴다.
pub(super) fn verify(xml: &str, lines: &[Vec<f64>; 3], faces: [Boundary; 6]) -> Result<()>
{
    let doc = Document::parse(xml).map_err(|_| Error::Integrity("생성된 CSXCAD 입력을 읽을 수 없습니다."))?;
    let root = child(doc.root(), "openEMS")?;
    let boundary = child(child(root, "FDTD")?, "BoundaryCond")?;
    for (side, mode) in ["xmin", "xmax", "ymin", "ymax", "zmin", "zmax"].into_iter().zip(faces)
    {
        if boundary.attribute(side) != Some(mode.name())
        {
            return Err(Error::Integrity("CSXCAD 입력의 여섯 면 경계가 해석 조건과 다릅니다."));
        }
    }
    let structure = child(root, "ContinuousStructure")?;
    let grid = child(structure, "RectilinearGrid")?;
    if structure.attribute("CoordSystem") != Some("0") || grid.attribute("CoordSystem") != Some("0")
        || grid.attribute("DeltaUnit").and_then(|unit| unit.parse::<f64>().ok()) != Some(0.001)
        || grid.children().filter(Node::is_element).count() != 3
    {
        return Err(Error::Integrity("CSXCAD 입력에 밀리미터 단위의 직교 격자 세 축이 필요합니다."));
    }
    for (tag, axis) in ["XLines", "YLines", "ZLines"].into_iter().zip(lines)
    {
        check_axis(child(grid, tag)?, axis)?;
    }
    Ok(())
}
