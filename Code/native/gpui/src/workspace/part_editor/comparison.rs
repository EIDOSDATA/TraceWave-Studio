//! @brief 저장한 외부 물체를 떠나기 전에 적용하지 않은 배치와 실제 이동 대상을 대조한다.

use super::model::{FLAGS, Fields, POSE, Source, rows};
use super::panels::{number, state};
use super::{Departure, PartEditor, label};
use crate::workspace::input_review::{Comparison, comparison_table};
use gpui::{App, Div, div, prelude::*};

/// @brief 숫자를 재해석하지 않고 값을 지운 입력과 미정을 뜻하는 기호를 구분한다.
fn entered(value: &str) -> String
{
    match value
    {
        "" => "미정 (빈칸)".to_owned(),
        "-" => "미정 (-)".to_owned(),
        "미정" => "“미정” (직접 입력)".to_owned(),
        _ => value.to_owned(),
    }
}

impl Source
{
    /// @brief 이름이 같은 물체도 선택한 ID에 따라 이동할 대상을 표시한다.
    pub(super) fn destination(&self, action: Departure) -> String
    {
        match action
        {
            Departure::Select(id) =>
            {
                let target = id.to_string();
                let name = rows(&self.report["records"]["part"]).iter()
                    .find(|record| record["id"] == target)
                    .and_then(|record| record["name"].as_str()).unwrap_or("이름 미정");
                format!("전환할 물체  {name} · {id}")
            }
            Departure::Reset => "현재 물체의 저장값 복원".to_owned(),
            Departure::Design => "설계로 돌아가기".to_owned(),
            Departure::Window => "본창 닫기".to_owned(),
            Departure::CancelImport => "새 STEP 가져오기 취소".to_owned(),
        }
    }

    /// @brief 수량과 포함 여부는 각각 입력창의 순서로 나열하고 변하지 않은 값은 생략한다.
    pub(super) fn comparisons(&self, draft: &Fields) -> Vec<Comparison>
    {
        let mut changes = Vec::new();
        for (index, (key, title)) in POSE.into_iter().enumerate()
        {
            if self.fields.pose[index] != draft.pose[index]
            {
                changes.push((title.to_owned(), number(&self.report, key), entered(&draft.pose[index])));
            }
        }
        for (index, (_, title)) in FLAGS.into_iter().enumerate()
        {
            let before = self.fields.flags[index];
            let after = draft.flags[index];
            if before != after
            {
                changes.push((title.to_owned(), state(before).to_owned(), state(after).to_owned()));
            }
        }
        changes
    }
}

impl PartEditor
{
    /// @brief 등록 중인 새 STEP의 취소 요약과 저장 물체의 배치 변경을 분리한다.
    pub(super) fn pending_placement(&self, action: Departure, cx: &App) -> Div
    {
        let mut pane = div().flex().flex_col().gap_2();
        if let Some(id) = self.source.id
        {
            pane = pane.child(label("part-leave-object", format!("현재 물체  {} · {id}", self.object_name())));
        }
        pane = pane.child(label("part-leave-destination", self.source.destination(action)));
        if let Ok(fields) = self.draft.current(cx)
        {
            let rows = self.source.comparisons(&fields);
            let reason = if fields.reason.is_empty()
            {
                "미입력"
            }
            else
            {
                &fields.reason
            };
            pane = pane.when(!rows.is_empty(), |pane| pane
                .child(comparison_table("part-leave", "외부 물체 배치", "미적용 입력", &rows)))
                .child(label("part-leave-reason", format!("변경 사유  {reason}")));
        }
        pane
    }
}
