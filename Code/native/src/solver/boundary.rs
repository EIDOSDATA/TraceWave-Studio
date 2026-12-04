//! @brief 네이티브 해석의 여섯 경계와 흡수층 안쪽 위치를 확인한다.

use super::contour::TOLERANCE_MM;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub(super) enum Boundary
{
    Mur,
    Pec,
    Pmc,
    #[serde(rename = "PML_8")]
    Pml8,
}

pub(super) const PML_CELLS: usize = 8;

impl Boundary
{
    pub(super) fn name(self) -> &'static str
    {
        match self
        {
            Self::Mur => "MUR",
            Self::Pec => "PEC",
            Self::Pmc => "PMC",
            Self::Pml8 => "PML_8",
        }
    }
}

/** @brief PML이 선택된 각 면의 내부 시작선과 추가 공기 간격을 검사한다. */
pub(super) fn check_clearance(mesh: &[Vec<f64>; 3], faces: [Boundary; 6], bounds: [[f64; 2]; 3])
    -> Result<[Option<f64>; 6]>
{
    let mut interfaces = [None; 6];
    for (face, mode) in faces.into_iter().enumerate()
    {
        if mode != Boundary::Pml8
        {
            continue;
        }
        let axis = face / 2;
        let side = face % 2;
        let lines = &mesh[axis];
        if lines.len() <= PML_CELLS + 1
        {
            return Err(Error::Geometry("PML 8셀과 모델 사이에 적어도 한 개의 공기 격자가 필요합니다."));
        }
        let interface = lines[if side == 0 {PML_CELLS} else {lines.len() - 1 - PML_CELLS}];
        let clearance = if side == 0 {bounds[axis][0] - interface} else {interface - bounds[axis][1]};
        if clearance <= TOLERANCE_MM
        {
            return Err(Error::Geometry("PML 8셀의 안쪽 경계가 모델과 떨어져 있어야 합니다."));
        }
        interfaces[face] = Some(interface);
    }
    Ok(interfaces)
}
