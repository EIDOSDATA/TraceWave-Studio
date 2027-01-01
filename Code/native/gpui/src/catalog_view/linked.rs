//! @brief 검색한 적층과 같은 자료 개정에 속하는 제조사 원문 표만 후보로 연결한다.

use super::CatalogView;
use gpui::{Context, Window};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};

/// @brief 연결된 표가 하나일 때만 해당 원문을 고른다. 같은 이름이나 검색 순서로 대신하지 않는다.
fn template_for<'a>(source: &Value, page: &'a Value) -> Result<&'a Value>
{
    let stack = &source["item"];
    if source["entity"] != "stackups" || !source["catalog_id"].is_string() ||
        !stack["id"].is_string() || page["catalog_id"] != source["catalog_id"] ||
        page["entity"] != "native_templates"
    {
        return Err(Error::Conflict("자료 개정이 달라졌습니다. 적층을 다시 검색하세요."));
    }
    let records = page["items"].as_array().map(Vec::as_slice).unwrap_or_default();
    let [item] = records else
    {
        return Err(Error::Schema("연결된 제조사 표가 없거나 여러 개입니다. 제조사 표에서 원문을 확인하세요."));
    };
    if page["total_count"] != 1 || !item["id"].is_string() || !item["raw_sha256"].is_string() ||
        item["stackup_id"] != stack["id"] || item["publisher"] != stack["publisher"] ||
        item["layer_count"] != stack["layer_count"]
    {
        return Err(Error::Integrity("선택한 적층과 제조사 표의 연결을 확인할 수 없습니다."));
    }
    Ok(item)
}

impl CatalogView
{
    /// @brief 적층 검색 결과를 유지하면서 원문 표의 ID와 해시를 확인한 뒤 상세만 전환한다.
    fn linked_detail(&self, source: &Value) -> Result<Value>
    {
        let page = self.catalog.search(json!({
            "entity": "native_templates",
            "catalog_id": source["catalog_id"],
            "filters": {"stackup_id": source["item"]["id"]},
            "limit": 2,
            "include_total": true
        }))?;
        let item = template_for(source, &page)?;
        let detail = self.catalog.get(json!({
            "entity": "native_templates", "catalog_id": source["catalog_id"],
            "id": item["id"], "raw_offset": 0, "raw_limit": 1024
        }))?;
        if detail["catalog_id"] != source["catalog_id"] || detail["item"]["id"] != item["id"] ||
            detail["item"]["stackup_id"] != source["item"]["id"] ||
            detail["raw"]["sha256"] != item["raw_sha256"]
        {
            return Err(Error::Integrity("제조사 표의 원문이나 해시가 변경됐습니다. 다시 검색하세요."));
        }
        Ok(detail)
    }

    /// @brief 일치하는 원문을 열어도 적층 초안과 프로젝트 변경은 별도 명령에서만 만든다.
    pub(super) fn open_linked(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.editor.is_some() || self.review.is_some() || !self.committed(window, cx)
        {
            return;
        }
        let Some(stack) = self.source_data().filter(|source| source["entity"] == "stackups") else
        {
            return;
        };
        match self.linked_detail(stack)
        {
            Ok(detail) =>
            {
                self.detail = Some(super::visit::Visit::open(detail));
                self.scroll.set_offset(Default::default());
                self.failure = None;
            }
            Err(error) => self.failure = Some(error.to_string()),
        }
        self.query.read(cx).focus.clone().focus(window, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 같은 업체, 다른 층수나 ID, 교체된 자료 개정과 모호한 연결을 모두 배제한다.
    #[test]
    fn stackup_requires_one_matching_manufacturer_table()
    {
        let source = json!({"entity":"stackups","catalog_id":"db","item":{"id":"a","publisher":"p","layer_count":4}});
        let item = json!({"id":"t","publisher":"p","stackup_id":"a","layer_count":4,"raw_sha256":"hash"});
        let mut page = json!({"entity":"native_templates","catalog_id":"db","total_count":1,"items":[item]});
        assert_eq!(template_for(&source, &page).unwrap()["id"], "t");
        for (key, value) in [("stackup_id", json!("b")), ("publisher", json!("other")), ("layer_count", json!(6))]
        {
            let mut different = page.clone();
            different["items"][0][key] = value;
            assert!(template_for(&source, &different).is_err());
        }
        page["total_count"] = json!(2);
        assert!(template_for(&source, &page).is_err());
        page["total_count"] = json!(1);
        page["catalog_id"] = json!("replaced");
        assert!(template_for(&source, &page).is_err());
    }
}
