//! @brief 도체 출처의 탭과 원문 단추, 채택값 행을 이동할 때 초점이 도크에 가려지지 않도록 한다.

use super::*;

pub(super) struct Navigation
{
    pub(super) copy: FocusTarget,
    pub(super) tabs: [FocusTarget; 3],
    pub(super) members: [FocusTarget; documents::ROLES.len()],
    pub(super) pdf: FocusTarget,
    pub(super) previous: FocusTarget,
    pub(super) next: FocusTarget,
    pub(super) citations: Vec<FocusTarget>,
    pub(super) table: TableFocus,
}

/// @brief 도체에 연결된 어느 파일을 열어도 표보다 인용 줄을 먼저 탐색한다.
fn table_order(record: &Value) -> isize
{
    let citations = rows(&record["evidence"]["members"]).iter()
        .map(|member| rows(&member["spans"]).len()).max().unwrap_or(0);
    FIRST_CITATION + citations as isize
}

impl Navigation
{
    /// @brief 보고서를 처음 열 때 준비한 초점을 같은 도체의 원문 전환과 재대조에 재사용한다.
    pub(super) fn new(record: &Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let order = table_order(record);
        Self
        {
            copy: FocusTarget::new(50, window, cx),
            tabs: std::array::from_fn(|i| FocusTarget::new(51 + i as isize, window, cx)),
            members: std::array::from_fn(|i| FocusTarget::new(54 + i as isize, window, cx)),
            pdf: FocusTarget::new(59, window, cx),
            previous: FocusTarget::new(60, window, cx),
            next: FocusTarget::new(61, window, cx),
            citations: (FIRST_CITATION..order).map(|index| FocusTarget::new(index, window, cx)).collect(),
            table: TableFocus::new(rows(&record["values"]).len(), order, window, cx),
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 빈 출처와 여러 원문을 오갈 때 표의 탭 순번은 가장 긴 인용 목록 뒤에 둔다.
    #[test]
    fn table_follows_all_available_citation_buttons()
    {
        assert_eq!(table_order(&Value::Null), FIRST_CITATION);
        let record = json!({"evidence":{"members":[{"spans":[1,2,3]}, {"spans":[1]}, {}]}});
        assert_eq!(table_order(&record), FIRST_CITATION + 3);
    }
}
