//! @brief 좁은 작업대에서는 가로로 잘리는 열을 다음 줄로 넘긴다.

use gpui::prelude::*;
use super::{Div, Role, div, px, rgb};

/// @brief 가운데 본문 셀에 종전 읽기 전용 항목의 식별자를 유지한다.
#[derive(Clone)]
pub(super) struct Row<const N: usize>
{
    pub(super) id: String,
    pub(super) fields: [String; N],
    pub(super) warning: bool,
}

/// @brief 원문을 단어 사이에서만 나누고 인치와 괄호 안의 환산값도 같은 수량으로 묶는다.
pub(super) fn word_groups(value: &str) -> Vec<&str>
{
    let mut groups = Vec::new();
    let mut start = 0;
    for (space, _) in value.match_indices(' ')
    {
        let rest = &value[space + 1..];
        if value[..space].ends_with(|ch: char| ch.is_ascii_digit())
            && ["mm", "inch", "mil", "GHz", "nH", "pF"].iter().any(|unit| rest.starts_with(*unit))
        {
            continue;
        }
        groups.push(&value[start..space]);
        start = space + 1;
    }
    groups.push(&value[start..]);
    groups
}

/// @brief 행과 각 셀의 접근성 이름을 시각적 줄바꿈에 관계없이 원문 그대로 둔다.
pub(super) fn render<const N: usize>(
    id: &'static str, caption: &'static str, columns: [&'static str; N], data: Vec<Row<N>>,
) -> Div
{
    let mut table = div().id(id).accessibility_id(id).role(Role::Table).aria_label(caption)
        .aria_row_count(data.len() + 1).aria_column_count(N)
        .w_full().min_w_0().flex().flex_col().border_1().border_color(rgb(0xd5deea))
        .child(line(format!("{id}-columns"), 0, columns.map(str::to_owned), false));
    for (index, row) in data.into_iter().enumerate()
    {
        table = table.child(line(row.id, index + 1, row.fields, row.warning));
    }
    div().w_full().min_w_0().child(table)
}

/// @brief 세 열 표는 가운데 본문에, 두 열 표는 첫 번째 생략 사유에 여유 너비를 준다.
fn line<const N: usize>(key: String, index: usize, fields: [String; N], warning: bool) -> gpui::Stateful<Div>
{
    let row_id = format!("{key}-row");
    // 원문 조건과 확인 상태만 단어별로 배치하고 사용자 입력의 공백과 줄바꿈은 그대로 둔다.
    let wrap = key.strip_prefix("geometry-source-").and_then(|item| item.split_once('-'))
        .is_some_and(|(kind, _)| matches!(kind, "reported" | "conflict" | "omitted" | "unknown"));
    let main = if N == 3 { 1 } else { 0 };
    let role = if index == 0 { Role::ColumnHeader } else { Role::Cell };
    let status_width = match N
    {
        2 => 268.,
        _ => 174.,
    };
    let background = match (index, warning)
    {
        (0, _) => 0xf1f5fb,
        (_, true) => 0xfff6e4,
        (_, false) if index % 2 == 0 => 0xf8fafd,
        _ => 0xffffff,
    };
    div().id(row_id.clone()).accessibility_id(row_id).role(Role::Row)
        .aria_row_index(index).aria_label(fields.join(" · ")).min_w_0().flex().flex_wrap().bg(rgb(background))
        .when(index > 0, |line| line.border_t_1().border_color(rgb(0xd5deea)))
        .children(fields.into_iter().enumerate().map(move |(column, value)|
        {
            let id = if column == main { key.clone() } else { format!("{key}-cell-{column}") };
            let cell = div().id(id.clone()).accessibility_id(id).role(role).aria_column_index(column)
                .aria_label(value.clone()).min_w_0().px_2().py_1()
                .when(column == main, |cell| cell.flex_1().min_w(px(158.)))
                .when(column < main, |cell| cell.w(px(124.)))
                .when(column > main, |cell| cell.w(px(status_width)).max_w_full());
            if wrap
            {
                cell.flex().flex_wrap().gap_x_1().children(word_groups(&value).into_iter().map(|part|
                    div().flex_none().max_w_full().child(part.to_owned())))
            }
            else
            {
                cell.child(value)
            }
        }))
}
