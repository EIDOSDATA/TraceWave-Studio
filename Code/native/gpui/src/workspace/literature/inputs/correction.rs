//! @brief 목표로 계산하는 치수의 진단과 입력 수정 시 실제로 조작할 수 있는 항목을 연결한다.

use super::{LiteratureView, Value, rows, target_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace::literature) enum Correction
{
    /// @brief 원래 목표 배열의 순번이며 연결 안 함 단추는 포함하지 않는다.
    Target(usize),
    /// @brief 목표로 계산한 원호 반지름 대신 전개각을 수정한다.
    Sweep,
}

impl Correction
{
    /// @brief 선택이나 수치를 자동으로 변경하지 않고 입력 수정으로 돌아갈 위치를 안내한다.
    pub(in crate::workspace::literature) fn hint(self) -> &'static str
    {
        match self
        {
            Self::Target(_) => "입력 수정에서 연결할 목표를 확인하세요. 목표에 초점을 두고 Enter로 선택할 수 있습니다.",
            Self::Sweep => "반지름은 목표와 전개각으로 계산했습니다. 입력 수정에서 전개각을 조정하거나 치수 직접 입력으로 전환하세요.",
        }
    }
}

/// @brief 선택한 목표가 있으면 그 항목을 유지하고 누락 시 첫 저장 목표에 초점만 보낸다.
pub(super) fn correction(
    card: &Value, calculated: bool, selected: Option<usize>, count: usize, path: &str,
) -> Option<Correction>
{
    match path
    {
        "target_refs" if count > 0 =>
        {
            let index = selected.filter(|&index| index < count).unwrap_or(0);
            Some(Correction::Target(index))
        }
        "explicit_inputs.radius" if calculated && target_key(card) == Some("radius") =>
        {
            Some(Correction::Sweep)
        }
        _ => None,
    }
}

impl LiteratureView
{
    /// @brief 검토 화면의 첫 진단과 입력 화면에 돌아왔을 때의 초점은 같은 요청을 기준으로 한다.
    pub(in crate::workspace::literature) fn input_correction(&self, report: &Value) -> Option<Correction>
    {
        let draft = &self.drafts[self.selected];
        let path = report["issues"][0]["details"]["field_path"].as_str()?;
        correction(self.card(), draft.target_size, draft.target, rows(&self.context["targets"]).len(), path)
    }
}
