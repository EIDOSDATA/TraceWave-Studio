//! @brief 현재 개정의 고정 양쪽 치구와 바깥·안쪽 기준면을 확인한다.

use gpui::{Context, Div, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

use super::{Workspace, action, array, control, impedance, status, table_with_spans, text};
use crate::result_view::source_button;

#[derive(Default)]
pub(super) struct Fixtures
{
    entries: Vec<Value>,
    active: usize,
    selected: [Option<Value>;2],
}

impl Fixtures
{
    pub(super) fn load(&mut self, project: &Project, revision: Uuid, combined: &Value) -> Result<()>
    {
        let library = project.network_library(revision)?;
        self.entries = array(&library["datasets"]).iter()
            .filter(|entry| &entry["id"] != combined && entry["dataset"].is_object()).cloned().collect();
        Ok(())
    }

    pub(super) fn options(&self) -> Result<Value>
    {
        let [Some(left),Some(right)] = self.selected.each_ref() else
        {
            return Err(Error::Schema("왼쪽과 오른쪽에 사용할 치구 자료를 각각 선택하십시오."));
        };
        Ok(json!({"operation":"deembed_fixtures","left_id":left["source"]["dataset_id"],"right_id":right["source"]["dataset_id"]}))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let choices = [("network-transform-select-left","왼쪽 치구 선택"),("network-transform-select-right","오른쪽 치구 선택")];
        let entries = self.selected.iter().enumerate().map(|(index,detail)| {
            let [outside,inside] = if index == 0 {[0,1]} else {[1,0]};
            let side = if index == 0 {"왼쪽"} else {"오른쪽"};
            let detail = detail.as_ref().unwrap_or(&Value::Null);
            let basis = &detail["descriptor"];
            (format!("network-transform-fixture-basis-{index}"),vec![side.to_owned(),text(&detail["label"]).to_owned(),
                text(&basis["reference_planes"][outside]).to_owned(),text(&basis["reference_planes"][inside]).to_owned(),
                impedance(&basis["z0_ohm"][outside]),text(&detail["pin"]["dataset_sha256"]).to_owned()])
        }).collect();
        div().flex().flex_col().gap_2()
            .child(table_with_spans("network-transform-fixture-basis","선택한 양쪽 치구와 기준면",
                &["방향","치구","바깥 기준면","안쪽 기준면","바깥 첫 Z0","원본 SHA-256"],&[1,2,2,2,1,4],entries))
            .child(div().flex().gap_2().children(choices.into_iter().enumerate().map(|(side,(id,label))| {
                control(id,label,69 + side as isize).aria_selected(self.active == side)
                    .when(self.active == side, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(action(cx, move |view,_| {
                        if let Some(draft) = &mut view.transform.draft
                        {
                            draft.fixtures.active = side;
                        }
                    }))
            })))
            .when(self.entries.is_empty(), |panel| panel.child(status("network-transform-fixture-empty",
                "현재 개정에 선택할 치구 자료가 없습니다.".to_owned())))
            .child(div().flex().flex_wrap().gap_2().children(self.entries.iter().enumerate().map(|(index,entry)| {
                let side = self.active;
                let identity = entry["id"].clone();
                let selected = self.selected[side].as_ref().is_some_and(|detail| detail["source"]["dataset_id"] == identity);
                source_button(format!("network-transform-fixture-source-{index}"),text(&entry["name"]).to_owned(),46 + index,selected)
                    .on_click(action(cx, move |view,project| {
                        let Some(draft) = &mut view.transform.draft else
                        {
                            return;
                        };
                        match project.describe_result(&json!({"kind":"network","dataset_id":identity,
                            "revision_id":draft.revision,"snapshot_id":null}))
                        {
                            Ok(detail) =>
                            {
                                draft.fixtures.selected[side] = Some(detail);
                                draft.reviewed = None;
                                view.transform.notice = None;
                            }
                            Err(error) => view.transform.notice = Some((error.to_string(),true)),
                        }
                    }))
            })))
    }
}
