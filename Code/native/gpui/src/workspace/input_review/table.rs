//! @brief 서로 다른 편집기에서 같은 순서로 항목과 기존 값, 미적용 입력을 읽는다.

use super::Comparison;
use crate::workspace::label;
use gpui::{Div, Role, Stateful, div, prelude::*, rgb};

/// @brief 화면별 식별자와 단위가 포함된 행 이름을 유지하며 행·열의 읽기 위치를 알린다.
pub(in crate::workspace) fn comparison_table(prefix: &str, title: &str,
    after: &'static str, comparisons: &[Comparison]) -> Stateful<Div>
{
    let headers = [("field", "항목"), ("before", "기존 값"), ("after", after)];
    let header = div().id(format!("{prefix}-header")).role(Role::Row).aria_row_index(0)
        .w_full().grid().grid_cols(3).gap_2().p_2().bg(rgb(0xe8eff7))
        .children(headers.into_iter().enumerate().map(|(index, (id, title))|
        {
            let id = format!("{prefix}-{id}");
            div().id(id.clone()).accessibility_id(id).role(Role::ColumnHeader).aria_column_index(index)
                .aria_label(title).child(title)
        }));
    let id = format!("{prefix}-comparison");
    div().id(id.clone()).accessibility_id(id).role(Role::Table)
        .aria_label(format!("{title} · 기존 값과 {after}"))
        .aria_row_count(comparisons.len() + 1).aria_column_count(3)
        .flex_none().flex().flex_col().gap_1().child(header)
        .children(comparisons.iter().enumerate().map(|(index, (name, previous, current))|
        {
            let id = format!("{prefix}-row-{index}");
            let before = visible(previous);
            let draft = visible(current);
            let cells = [("label", name.as_str()), ("before", before), ("after", draft)];
            div().id(id.clone()).accessibility_id(id).role(Role::Row).aria_row_index(index + 1)
                .aria_label(format!("{name} · 기존 값 {before} · {after} {draft}"))
                .p_2().flex_none().w_full().min_w_0().grid().grid_cols(3).gap_2().border_b_1().border_color(rgb(0xd5deea))
                .children(cells.into_iter().enumerate().map(|(column, (key, text))|
                {
                    let id = format!("{name}-{key}");
                    let cell = if column == 2 && name == "변경 사유" && let Some(words) = reason_words(text)
                    {
                        div().id(id.clone()).accessibility_id(id).aria_value(text.to_owned())
                            .text_sm().text_color(rgb(0x425970)).flex().flex_wrap().gap_x_1()
                            .children(words.into_iter().map(|word| div().max_w_full().flex_none().child(word.to_owned())))
                    }
                    else
                    {
                        label(id, text.to_owned())
                    };
                    cell.role(Role::Cell).aria_column_index(column).aria_label(text.to_owned()).min_w_0()
                }))
        }))
}

/// @brief 빈 입력을 사용자가 실제로 입력한 공백이나 미정 선택과 구분한다.
fn visible(value: &str) -> &str
{
    if value.is_empty()
    {
        "빈 입력"
    }
    else
    {
        value
    }
}

/// @brief 일반 문장만 어절 사이에서 줄을 바꾼다. 입력자가 둔 공백과 개행은 원문 그대로 표시한다.
fn reason_words(text: &str) -> Option<Vec<&str>>
{
    let words = text.split_whitespace().collect::<Vec<_>>();
    (words.len() > 1 && words.join(" ") == text).then_some(words)
}

/// @brief 저장 재시도 사유를 어절 안에서 자르지 않고 공백과 개행이 있는 입력을 축약하지 않는다.
#[test]
fn review_reason_preserves_words_and_literal_spacing()
{
    let reason = "시작 단위만 변경 · 기준 주파수 정밀도와 저장 재시도 검수";
    let words = reason_words(reason).unwrap();
    assert!(words.contains(&"재시도"));
    assert_eq!(words.join(" "), reason);
    for raw in [" 검토", "변경  사유", "직접\n입력", "두\t칸", "유지 "]
    {
        assert!(reason_words(raw).is_none());
    }
}
