//! @brief 출처를 확인할 때 도체의 직접 편집과 문헌에서 채택한 매개변수를 구분한다.

use super::super::Stage;
use super::{Div, div, label, rgb};
use crate::workspace::input_review::{Comparison, DesignDraft};
use gpui::prelude::*;

/// @brief 이탈 검토와 같은 비교값만 읽는다. 복사와 저장이 사용하는 출처 보고서에는 넣지 않는다.
pub(super) struct Edits
{
    stage: Stage,
    fields: Vec<Comparison>,
}

impl Edits
{
    /// @brief 현재 도체의 입력 순서와 공백, 소수 자릿수 및 단위를 그대로 보관한다.
    pub(super) fn from_draft(stage: Stage, draft: DesignDraft) -> Self
    {
        Self { stage, fields: draft.comparisons }
    }

    /// @brief 실제로 적용한 뒤 저장만 실패한 상태에서는 현재 값을 미적용 입력으로 안내하지 않는다.
    fn status(&self) -> String
    {
        let state = self.stage.status();
        format!("도체 속성 · {state} {}건", self.fields.len())
    }

    /// @brief 출처 상세의 복사 범위를 밝히고 바뀐 속성만 한 줄씩 비교한다.
    pub(super) fn render(&self) -> Div
    {
        div().min_w_0().flex().flex_col().gap_1().px_2().py_1().bg(rgb(0xfff5df))
            .border_l_2().border_color(rgb(0xb26b12))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(label("geometry-source-edit-status", self.status()).text_color(rgb(0x773f05)))
                .child(label("geometry-source-edit-scope", "출처 상세 복사에서 제외".to_owned())))
            .children(self.fields.iter().enumerate().map(|(index, field)|
            {
                label(format!("geometry-source-edit-{index}"), comparison(field, self.stage.applied()))
                    .min_w_0().text_color(rgb(0x27394d))
            }))
    }
}

/// @brief 빈 입력과 공백만 있는 입력의 차이를 보이고 따옴표 안에 사용자가 입력한 원문을 남긴다.
fn quoted(value: &str) -> String
{
    if value.is_empty()
    {
        return "빈 값".to_owned();
    }
    format!("「{value}」")
}

/// @brief 도체 자체의 변경 전후를 템플릿 표의 원문과 채택 당시 값에서 분리한다.
fn comparison((title, before, after): &Comparison, applied: bool) -> String
{
    let (left, right) = if applied
    {
        ("적용 전", "현재")
    }
    else
    {
        ("현재", "입력")
    };
    format!("{title} · {left} {} · {right} {}", quoted(before), quoted(after))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 미적용 수량은 원래 표시 단위와 사용자 표기를 보존한다.
    #[test]
    fn quantity_preserves_units_and_typed_precision()
    {
        let field = ("폭 (mm)".to_owned(), "1.0".to_owned(), " 1.2500 ".to_owned());
        assert_eq!(comparison(&field, false), "폭 (mm) · 현재 「1.0」 · 입력 「 1.2500 」");
        assert_eq!(comparison(&field, true), "폭 (mm) · 적용 전 「1.0」 · 현재 「 1.2500 」");
    }

    /// @brief 이름이 없는 도체에 공백이나 새 이름을 입력해도 적용 전후의 안내를 구분한다.
    #[test]
    fn saved_name_and_pending_name_remain_distinct()
    {
        let field = ("이름".to_owned(), String::new(), "  ".to_owned());
        let mut edits = Edits { stage: Stage::Editing, fields: vec![field] };
        assert_eq!(edits.status(), "도체 속성 · 미적용 1건");
        assert_eq!(comparison(&edits.fields[0], false), "이름 · 현재 빈 값 · 입력 「  」");
        edits.stage = Stage::Save;
        assert_eq!(edits.status(), "도체 속성 · 적용됨 · 저장 필요 1건");
        edits.stage = Stage::Refresh;
        assert_eq!(edits.status(), "도체 속성 · 저장됨 · 화면 갱신 필요 1건");
    }
}
