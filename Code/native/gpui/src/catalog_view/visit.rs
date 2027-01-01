//! @brief 원문을 열 때마다 제조사 표·초안·원문 조각의 접근성 명령을 함께 갱신한다.

use super::CatalogView;
use crate::workspace::named_control;
use gpui::{Context, Div, Stateful, Window, prelude::*};
use serde_json::Value;
use uuid::Uuid;

/// @brief 자료의 영구 ID와 이번에 연 원문의 조작 범위를 구별한다.
pub(super) struct Visit
{
    pub(super) data: Value,
    id: Uuid,
}

impl Visit
{
    /// @brief 조회에 성공한 원문만 새로 열고 실패 시 기존 초안과 단추를 유지한다.
    pub(super) fn open(data: Value) -> Self
    {
        Self { data, id: Uuid::new_v4() }
    }

    fn element_id(&self, name: &str) -> String
    {
        format!("{name}-{}", self.id)
    }

    fn current(open: Option<&Self>, id: Uuid) -> bool
    {
        open.is_some_and(|source| source.id == id)
    }

    /// @brief 외부 자동화 이름을 유지하면서 이전 원문의 초점과 실행 요청을 모두 거절한다.
    pub(super) fn control(
        &self, name: &'static str, title: &'static str, order: isize, cx: &mut Context<CatalogView>,
        run: impl Fn(&mut CatalogView, &mut Window, &mut Context<CatalogView>) + 'static,
    ) -> Stateful<Div>
    {
        let id = self.id;
        named_control(self.element_id(name), title, order).accessibility_id(name)
            .on_click(cx.listener(move |view, _, window, cx|
            {
                if Self::current(view.detail.as_ref(), id) && view.decision.is_none() && !view.connection.editing
                {
                    run(view, window, cx);
                }
            }))
    }
}

impl CatalogView
{
    /// @brief 목록 선택과 후보 입력에는 원래 자료만 넘기고 임시 단추 ID를 저장하지 않는다.
    pub(super) fn source_data(&self) -> Option<&Value>
    {
        self.detail.as_ref().map(|source| &source.data)
    }
}

#[cfg(test)]
mod tests
{
    use super::Visit;
    use serde_json::json;

    /// @brief 목록 초점 이동과 다시 그리기는 현재 단추를 유지하되 다른 원문을 열면 이전 단추를 만료한다.
    #[test]
    fn manufacturer_link_belongs_to_the_open_stack()
    {
        let first = Visit::open(json!({"item":{"id":"first"}}));
        let name = "catalog-linked-template";
        let element = first.element_id(name);
        assert!(Visit::current(Some(&first), first.id));
        assert_eq!(first.element_id(name), element);
        let eighth = Visit::open(json!({"item":{"id":"eighth"}}));
        assert!(!Visit::current(Some(&eighth), first.id));
        assert_ne!(eighth.element_id(name), element);
    }

    /// @brief 재검색으로 상세가 사라지고 같은 제조사 표를 다시 열어도 지난 초안 명령은 살아나지 않는다.
    #[test]
    fn reopening_the_same_table_expires_the_previous_draft()
    {
        let first = Visit::open(json!({"entity":"native_templates","item":{"id":"table"}}));
        assert!(!Visit::current(None, first.id));
        let reopened = Visit::open(first.data.clone());
        assert!(!Visit::current(Some(&reopened), first.id));
        assert!(Visit::current(Some(&reopened), reopened.id));
        for name in ["catalog-open-draft", "catalog-back-to-stack", "catalog-next-fragment"]
        {
            assert_ne!(first.element_id(name), reopened.element_id(name));
        }
    }
}
