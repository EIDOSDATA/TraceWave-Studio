//! @brief 급전을 떠나기 전에 직접 입력한 각 축과 선택한 극성을 같은 순서로 확인한다.

use super::{Context, ExcitationDraft, POLARITIES, Window, Workspace};
use super::super::edit::departure::{Field, review};
use crate::workspace::input_review::{DesignDraft, Editor, Owner};
use tracewave_core::Error;
use uuid::Uuid;

/// @brief 급전 정의의 부호를 유지하고 값이 없을 때 임의로 선택하지 않는다.
fn polarity(value: Option<i8>) -> &'static str
{
    POLARITIES.iter().find(|(key, _)| Some(*key) == value).map_or("미정", |(_, title)| title)
}

impl ExcitationDraft
{
    /// @brief 거절된 방향이 바뀌면 직전 오류를 숨기고 새로 변경한 항목에 초점을 돌려준다.
    pub(super) fn current_diagnostic(&self, cx: &Context<Workspace>) -> bool
    {
        self.rejected_direction.as_ref().is_none_or(|before|
        {
            self.direction.iter().zip(before).all(|(input, value)|
                input.committed(cx).is_ok_and(|current| current == value))
        })
    }

    /// @brief 입력한 각 축의 원문과 변경한 극성만 표시하고 선택한 포트와 개정에 결정을 연결한다.
    pub(in crate::workspace::port_view) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let directions = self.direction.iter().map(|input| Some(input.review_field(cx)));
        let selected = self.polarity_focus[self.polarity_index()].handle();
        let sign = Field::choice("극성", polarity(self.initial_polarity), polarity(self.polarity), &selected);
        let issue = self.feedback.issue().filter(|_| self.current_diagnostic(cx));
        let (comparisons, focus, composing) = review(directions.chain([Some(sign)]), issue)?;
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::PortExcitation,
                object: self.id,
                command: self.command,
                revision: self.revision,
            },
            title: format!("여기 방향과 극성 · {} · {}", self.name, self.id),
            comparisons,
            focus: focus.clone(),
            composing,
            applied: false,
        })
    }

    /// @brief 단위 벡터 전체가 거절되면 처음 변경한 축으로 돌아간다.
    pub(in crate::workspace::port_view) fn reject(
        &mut self, id: Uuid, error: &Error, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> String
    {
        if self.id != id
        {
            return error.to_string();
        }
        self.renew_controls();
        let first = self.direction.iter().position(|input| !matches!(input.changed(cx), Ok(None)));
        let message = self.feedback.reject_direction(id, error, first, window, cx);
        self.rejected_direction = self.feedback.issue().map(|_|
            self.direction.each_ref().map(|input| input.committed(cx).unwrap_or_default().to_owned()));
        message
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 부호를 바꾼 경우에만 한 행을 표시하고 선택한 부호로 돌아간다.
    #[test]
    fn polarity_alone_reopens_the_selected_sign()
    {
        let sign = |before, after| Some(Field::choice("극성", polarity(before), polarity(after), 3));
        let (rows, focus, composing) = review([sign(Some(-1), Some(1))], None).unwrap();
        assert_eq!(rows, [("극성".to_owned(), "-1".to_owned(), "+1".to_owned())]);
        assert_eq!(focus, 3);
        assert!(!composing);
        assert!(review([sign(Some(-1), Some(-1))], None).is_none());
        assert_eq!(polarity(None), "미정");
    }

    /// @brief 수치의 자릿수와 빈칸을 보존하고 진단이 가리킨 축을 먼저 선택한다.
    #[test]
    fn direction_rows_keep_raw_text_before_the_sign()
    {
        let fields = [
            Some(Field::choice("여기 방향 X", "0.6", "0.600", 0)),
            Some(Field::choice("여기 방향 Y", "0.8", "", 1)),
            Some(Field::choice("여기 방향 Z", "0.0", "0.0", 2)),
            Some(Field::choice("극성", "-1", "+1", 3)),
        ];
        let (rows, focus, _) = review(fields, Some(1)).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].2, "0.600");
        assert_eq!(rows[1].2, "");
        assert_eq!(rows[2].0, "극성");
        assert_eq!(focus, 1);
    }
}
