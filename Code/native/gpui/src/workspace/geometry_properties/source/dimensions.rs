//! @brief 보존한 템플릿 수치의 원문과 채택 당시 값, 현재 편집 개정을 행 단위로 비교한다.

use super::*;
use super::layout::{ACCENT, EDGE};
use gpui::{Stateful, relative};

const HEADERS: [&str; 5] = ["템플릿 항목", "원문", "채택 당시", "현재 매개변수", "상태"];
const WIDTHS: [f32; 5] = [0.16, 0.23, 0.23, 0.23, 0.15];

/// @brief 머리글과 본문에 동일한 열 너비를 적용하며 수치와 단위에는 같은 공간을 배정한다.
fn column(index: usize) -> Div
{
    div().min_w_0().w(relative(WIDTHS[index])).px_1().py_1()
}

/// @brief 항목과 상태는 단어 사이에서 줄을 넘기고, 좌표의 축은 바로 앞 단어에 붙인다.
fn label_parts(value: &str) -> Vec<&str>
{
    if let Some((name, "X" | "Y")) = value.rsplit_once(' ')
    {
        let start = name.rfind(' ').map_or(0, |space| space + 1);
        return value[..start].split_terminator(' ').chain(std::iter::once(&value[start..])).collect();
    }
    value.split(' ').collect()
}

/// @brief 행 이름과 개별 셀에 동일한 정밀도를 전달하고, 초점 테두리가 바뀌어도 열은 움직이지 않는다.
fn data_row(index: usize, row: &Value) -> Stateful<Div>
{
    let amounts = [&row["original"], &row["adopted"], &row["current"]];
    let [original, adopted, current] = amounts.map(quantity);
    let data = [text(&row["label"]).to_owned(), original, adopted, current, text(&row["status"]).to_owned()];
    let name = format!("{} · 원문 {} · 채택 당시 {} · 현재 매개변수 {} · {}", data[0], data[1], data[2], data[3], data[4]);
    let key = format!("geometry-source-value-{index}");
    let background = if index % 2 == 1
    {
        0xf4f7fb
    }
    else
    {
        0xffffff
    };
    div().id(key.clone()).accessibility_id(key.clone()).role(Role::Row).aria_row_index(index + 1)
        .aria_label(name).flex().min_w_0().items_center().border_1().border_color(rgb(background)).bg(rgb(background))
        .focus(|line| line.border_color(rgb(ACCENT)).bg(rgb(0xeaf3ff)))
        .children(data.into_iter().enumerate().map(|(i, value)|
        {
            let id = format!("{key}-{i}");
            column(i).id(id.clone()).accessibility_id(id).role(Role::Cell).aria_column_index(i)
                .aria_label(value.clone())
                .when(i == 4 && value == "채택 이후 변경", |cell| cell.text_color(rgb(ACCENT)))
                .child(match i
                {
                    1..=3 => quantity::cell(amounts[i - 1]),
                    _ => div().min_w_0().flex().flex_wrap().gap_x_1()
                        .children(label_parts(&value).into_iter().map(|part|
                            div().flex_none().max_w_full().child(part.to_owned()))),
                })
        }))
}

impl SourceView
{
    /// @brief 같은 도체와 개정의 채택값 탭을 보고 있을 때만 행을 이동한다.
    pub(super) fn dimensions(&self, record: &Value, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let values = rows(&record["values"]);
        let frame = self.frame;
        div().id("geometry-source-table").accessibility_id("geometry-source-table").role(Role::Table)
            .aria_label("템플릿 매개변수 · 원문과 채택 당시 및 현재 편집 개정")
            .aria_row_count(values.len() + 1).aria_column_count(HEADERS.len())
            .min_w_0().flex().flex_col().border_1().border_color(rgb(EDGE)).line_height(gpui::rems(19. / 16.))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if frame.accepts(workspace)
                    && let Some(view) = workspace.geometry_properties.as_ref().and_then(|editor| editor.source.as_ref())
                    && view.page == Page::Values
                {
                    view.navigation.table.navigate(event, window, cx);
                }
            }))
            .child(div().id("geometry-source-columns").role(Role::Row).aria_row_index(0)
                .flex().px(px(1.)).bg(rgb(0xe9eef5)).children(HEADERS.into_iter().enumerate().map(|(i, name)|
                {
                    column(i).id(format!("source-field-{i}"))
                        .role(Role::ColumnHeader).aria_column_index(i).aria_label(name).child(name)
                })))
            .children(values.iter().enumerate().map(|(i, row)| self.navigation.table.track(i, data_row(i, row))))
    }
}

#[cfg(test)]
mod tests
{
    use super::label_parts;

    /// @brief 작은 창에서 한 글자만 다음 줄로 밀린 상태와 항목, 축 표기를 단어별로 대조한다.
    #[test]
    fn adoption_labels_wrap_at_words_and_keep_the_axis_with_its_quantity()
    {
        assert_eq!(label_parts("채택 값 유지"), ["채택", "값", "유지"]);
        assert_eq!(label_parts("중심선 반지름"), ["중심선", "반지름"]);
        assert_eq!(label_parts("원문 원호 중심 X"), ["원문", "원호", "중심 X"]);
        assert_eq!(label_parts("stub 끝 Y"), ["stub", "끝 Y"]);
        assert_eq!(label_parts("위치 X"), ["위치 X"]);
        for value in ["선폭", "채택 이후 변경", "현재 개정에 없음", "CCW 전개각", "배치 이동 X"]
        {
            assert_eq!(label_parts(value).join(" "), value);
        }
    }
}
