//! @brief 미적용 목표를 검토할 때 삭제 대상과 편집을 이어갈 주파수를 결정한다.

use super::{BandDraft, BandFields, Context, FocusHandle, QuantityDraft, Uuid, Workspace};
use crate::workspace::input_review::Comparison;
use serde_json::Value;

impl BandDraft
{
    /// @brief 단위만 바꿔도 입력란에서 확인한 환산값을 비교표에 쓴다. 저장 요청에는 넣지 않는다.
    pub(in crate::workspace::target_band) fn review_frequencies(&self, cx: &Context<Workspace>) -> Vec<Comparison>
    {
        let frequencies = match &self.fields
        {
            BandFields::Frequencies(rows) | BandFields::NewTarget { frequencies: rows, .. } => rows,
            _ => return Vec::new(),
        };
        let mut rows = Vec::new();
        for ((_, title), draft) in super::FREQUENCIES.iter().zip(frequencies)
        {
            let entered = draft.input.read(cx).value();
            if entered.trim() == draft.unchanged_value && draft.unit == draft.original_unit
            {
                continue;
            }
            let before = shown_quantity(&draft.initial, &draft.original_unit);
            let after = shown_quantity(entered, &draft.unit);
            rows.push(((*title).to_owned(), before, after));
        }
        rows
    }

    /// @brief 검증에 실패한 빈 이름과 사유도 비교표에서 원래 입력 그대로 읽을 수 있게 한다.
    pub(in crate::workspace::target_band) fn incomplete_fields(&self, saved: &Value, cx: &Context<Workspace>) -> Vec<Comparison>
    {
        let mut rows = Vec::new();
        if let BandFields::Rename(name) | BandFields::NewTarget { name, .. } = &self.fields
        {
            let previous = super::field(saved, "name").as_str().unwrap_or_default();
            rows.push(("목표 이름".to_owned(), previous.to_owned(), name.read(cx).value().to_owned()));
        }
        let reason = self.reason.read(cx).value();
        if !reason.is_empty()
        {
            rows.push(("변경 사유".to_owned(), "—".to_owned(), reason.to_owned()));
        }
        rows
    }
}

/// @brief 빈 주파수는 수치 0으로 바꾸지 않고 선택한 단위와 함께 미정으로 읽는다.
fn shown_quantity(value: &str, unit: &str) -> String
{
    if value.trim().is_empty()
    {
        return format!("미정 ({unit})");
    }
    format!("{value} {unit}")
}

/// @brief 삭제할 목표가 같은 이름으로 여러 개여도 전체 식별자로 구별한다.
pub(super) fn removal_label(fields: &BandFields, target: Option<Uuid>) -> Option<String>
{
    match (fields, target)
    {
        (BandFields::Remove(name), Some(id)) => Some(format!("{name} · ID {id}")),
        _ => None,
    }
}

/// @brief 조합 중인 입력과 직접 바꾼 수치를 단위만 환산한 행보다 먼저 찾는다.
fn frequency_index(rows: [(Option<&str>, &str, bool); 3]) -> Option<usize>
{
    rows.iter().position(|(entered, _, _)| entered.is_none())
        .or_else(|| rows.iter().position(|(entered, unchanged, _)|
        {
            entered.is_some_and(|value| value.trim() != *unchanged)
        }))
        .or_else(|| rows.iter().position(|(_, _, unit_changed)| *unit_changed))
}

/// @brief 표시 단위 변환 직후의 수치를 기준으로 비교해 실제로 편집한 입력란에 초점을 돌린다.
pub(super) fn frequency_focus(rows: &[QuantityDraft; 3], cx: &Context<Workspace>) -> Option<FocusHandle>
{
    let changes = rows.each_ref().map(|row|
    {
        (row.input.read(cx).committed_value(), row.unchanged_value.as_str(), row.unit != row.original_unit)
    });
    let index = frequency_index(changes)?;
    Some(rows[index].input.read(cx).focus.clone())
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 보관한 목표의 한글과 공백을 유지하고 식별자가 없으면 삭제 대상을 임의로 만들지 않는다.
    #[test]
    fn removal_keeps_the_saved_name_and_full_id()
    {
        let fields = BandFields::Remove("대역  A".to_owned());
        let id = Uuid::from_u128(60);
        assert_eq!(removal_label(&fields, Some(id)).as_deref(),
            Some("대역  A · ID 00000000-0000-0000-0000-00000000003c"));
        assert_eq!(removal_label(&fields, None), None);
    }

    /// @brief 시작의 단위만 바꾸고 기준을 교정할 때 입력한 끝자리와 교정 위치를 함께 유지한다.
    #[test]
    fn frequency_review_preserves_precision_and_correction_target()
    {
        for reference in ["4321.5000", "2400.2500"]
        {
            let rows = [(Some("2"), "2", true), (Some("4000000000.0"), "4000000000.0", false),
                (Some(reference), "2500", true)];
            assert_eq!(frequency_index(rows), Some(2));
            assert_eq!(shown_quantity(reference, "MHz"), format!("{reference} MHz"));
            assert_eq!(shown_quantity("2", "GHz"), "2 GHz");
        }
    }

    /// @brief 종료값 삭제와 기준값 수정, 단위만 변경한 행, 조합 중인 입력을 구분한다.
    #[test]
    fn review_returns_to_the_edited_frequency()
    {
        let mut rows = [(Some("1"), "1", false), (Some(" 3 "), "3", false), (Some("2"), "2", false)];
        assert_eq!(frequency_index(rows), None);
        rows[0] = (Some("1000"), "1000", true);
        assert_eq!(frequency_index(rows), Some(0));
        rows[2].0 = Some("2.2");
        assert_eq!(frequency_index(rows), Some(2));
        rows[1].0 = Some("");
        assert_eq!(frequency_index(rows), Some(1));
        rows[2].0 = None;
        assert_eq!(frequency_index(rows), Some(2));
    }
}
