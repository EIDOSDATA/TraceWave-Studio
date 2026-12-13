//! @brief 검사 당시 목표와 매개변수의 두 식별자를 대조하고 현재 저장 개정에만 이동을 허용한다.

use super::{ParameterField, Uuid, Value, rows, uuid};
use serde_json::json;

/// @brief 화면에서 고른 문제와 지연된 클릭의 개정·목표·변수가 같은지 대조하는 키다.
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub(in crate::workspace::target_band::target_constraints) struct Selection
{
    pub revision: Uuid,
    pub target: Uuid,
    pub parameter: Uuid,
}

impl Selection
{
    /// @brief 저장한 입력과 검사 보고서의 대상을 확인한다. 과거 보고서도 그때의 값으로 읽는다.
    pub(super) fn read(input: &Value, report: &Value) -> Option<Self>
    {
        let target = uuid(&input["target_id"])?;
        if report["scope"]["target_ids"] != json!([target])
        {
            return None;
        }
        Some(Self
        {
            revision: uuid(&report["revision_id"])?,
            target,
            parameter: uuid(&input["selection"]["id"])?,
        })
    }

    /// @brief 미저장 편집과 과거 검사에는 문제에서 바로 편집하거나 현재 도체로 이동하는 동작을 제공하지 않는다.
    pub(super) fn actionable(self, input: &Value, pending: Option<Uuid>) -> bool
    {
        pending.is_none() && uuid(&input["revision_id"]) == Some(self.revision)
    }

    /// @brief 누락된 검사 행은 같은 대상의 문제 행으로 보완하고 다른 목표의 판정은 섞지 않는다.
    pub(super) fn checks(self, report: &Value) -> Vec<(ParameterField, &Value)>
    {
        let pair = json!([self.target, self.parameter]);
        let fields = [ParameterField::Minimum, ParameterField::Maximum, ParameterField::Integer];
        fields.into_iter().filter_map(|field|
        {
            let (name, _) = field.name();
            let row = rows(&report["checks"]).iter().chain(rows(&report["issues"])).find(|row|
            {
                row["rule"] == name && row["object_ids"] == pair
            })?;
            Some((field, row))
        }).collect()
    }
}
