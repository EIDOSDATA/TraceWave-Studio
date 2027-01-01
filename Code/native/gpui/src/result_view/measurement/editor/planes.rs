//! @brief 고정 결과의 포트 식별자로 교정 포트와 기준면을 편집한다.

use super::{Input, array, scroll_focus, status};
use crate::result_view::source_button;
use crate::workspace::{FocusTarget, Workspace, section_title};
use gpui::{App, Context, Div, FocusHandle, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};

mod axis;

const MAX_CALIBRATION_PORTS: usize = 2;
const PORT_TAB: isize = 85;

struct Port
{
    id: Value,
    label: String,
    source_plane: Option<String>,
    current_feed: String,
    design_feed: Option<String>,
    selected: bool,
    focus: FocusHandle,
    anchor: ScrollAnchor,
    _scroll_focus: Subscription,
    plane: Input,
    plane_focus: FocusTarget,
}

pub(super) struct CalibrationPorts(Vec<Port>);

impl CalibrationPorts
{
    /// @brief 각 교정 포트의 기준면 입력을 현재 검토에 연결한다.
    pub(super) fn inputs(&self) -> impl Iterator<Item = &Input>
    {
        self.0.iter().map(|port| &port.plane)
    }

    /// @brief 기록에 고정한 자료 축과 편집 시작 시점의 프로젝트 급전을 별개로 읽는다.
    pub(super) fn new(descriptor: &Value, calibration: &Value, document: &Value, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let selected = array(&calibration["port_ids"]["value"]);
        let planes = array(&calibration["reference_planes"]["value"]);
        let ports = array(&descriptor["port_ids"]).iter().enumerate().map(|(index,id)| {
            let number = index + 1;
            let label = descriptor["port_names"][index].as_str()
                .map_or_else(|| format!("자료 포트 {number}"), |name| format!("자료 포트 {number} · {name}"));
            let source_plane = descriptor["reference_planes"][index].as_str()
                .filter(|text| !text.trim().is_empty()).map(str::to_owned);
            let current_feed = axis::feed(document, id);
            let design_feed = axis::design_feed(document, id);
            let initial = planes.iter().find(|item| item["port_id"] == *id)
                .and_then(|item| item["reference_plane"].as_str()).unwrap_or_default().to_owned();
            let focus = cx.focus_handle().tab_index(PORT_TAB).tab_stop(true);
            let anchor = ScrollAnchor::for_handle(scroll.clone());
            let subscription = scroll_focus(&focus,&anchor,window,cx);
            let plane = Input::new(format!("measurement-calibration-plane-{index}"),format!("{label} 교정 기준면"),
                initial,PORT_TAB,scroll,window,cx);
            let plane_focus = FocusTarget::for_input(plane.handle(cx), window, cx);
            Port {id:id.clone(),label,source_plane,current_feed,design_feed,selected:selected.contains(id),focus,anchor,
                _scroll_focus:subscription,plane,plane_focus}
        }).collect();
        Self(ports)
    }

    /// @brief 가져오기에서 지정한 ID와 일치하는 급전만 검토 요약에 사용한다.
    pub(super) fn design_feed(&self, id: &str) -> Option<&str>
    {
        self.0.iter().find(|port| port.id == id)?.design_feed.as_deref()
    }

    /// @brief 연결된 급전이 없어도 첫 자료 포트에서 원래 순서대로 검토한다.
    pub(super) fn first_focus(&self) -> Option<FocusHandle>
    {
        self.0.first().map(|port| port.focus.clone())
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2();
        if self.0.is_empty()
        {
            return panel;
        }
        panel = panel.child(section_title("자료 포트와 교정 기준면"))
            .child(status("measurement-calibration-ports-limit",
                "교정 포트와 기준면은 각각 두 곳까지 기록합니다. 급전과 자료의 기준면은 바뀌지 않습니다.".to_owned()));
        for (index,port) in self.0.iter().enumerate()
        {
            let action = if port.selected {"교정 포트에서 제외"} else {"교정 포트에 포함"};
            // 같은 포트의 세 기준면을 함께 드러낸다. 이름이 길어 한 화면을 넘으면 입력을 우선한다.
            let row = div().min_w_0().flex().flex_col().gap_1()
                .child(status(format!("measurement-source-plane-{index}"),
                    format!("{} · 자료 기준면 {}",port.label,port.source_plane.as_deref().unwrap_or("미정"))))
                .child(status(format!("measurement-current-feed-{index}"),port.current_feed.clone()))
                .child(div().flex().child(source_button(format!("measurement-calibration-port-{index}"),
                    format!("{} {action}",port.label),(PORT_TAB - 25) as usize,port.selected)
                    .track_focus(&port.focus).on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.edit_results(|view, _| {
                            if let Some(draft) = &mut view.measurement.editor
                            {
                                if let Some(port) = draft.calibration_ports.0.get_mut(index)
                                {
                                    port.selected = !port.selected;
                                    draft.review = None;
                                    view.measurement.notice = None;
                                }
                            }
                        });
                        cx.notify();
                    }))))
                .child(port.plane.render());
            panel = panel.child(div().id(format!("measurement-calibration-row-{index}")).pt_1()
                .anchor_scroll(Some(port.anchor.clone())).child(port.plane_focus.track_trailing_preview(row)));
        }
        panel
    }

    /// @brief 바뀐 교정 값만 제출하고 나머지 값과 원본 순서를 유지한다.
    pub(super) fn collect(&self, calibration: &Value, evidence: &str, cx: &App, values: &mut Map<String, Value>) -> Result<()>
    {
        let original_ports = array(&calibration["port_ids"]["value"]);
        let original_planes = array(&calibration["reference_planes"]["value"]);
        let mut ports = original_ports.to_vec();
        let mut planes = original_planes.to_vec();
        for port in &self.0
        {
            if port.selected && !original_ports.contains(&port.id)
            {
                ports.push(port.id.clone());
            }
            else if !port.selected && original_ports.contains(&port.id)
            {
                ports.retain(|id| id != &port.id);
            }
            let text = port.plane.value(cx)?;
            if text != port.plane.initial
            {
                if text.trim().is_empty()
                {
                    planes.retain(|item| item["port_id"] != port.id);
                }
                else if let Some(item) = planes.iter_mut().find(|item| item["port_id"] == port.id)
                {
                    item["reference_plane"] = json!(text);
                }
                else
                {
                    planes.push(json!({"port_id":port.id,"reference_plane":text}));
                }
            }
        }
        if ports.len() > MAX_CALIBRATION_PORTS || planes.len() > MAX_CALIBRATION_PORTS
        {
            return Err(Error::Schema("교정 포트와 기준면은 각각 두 포트까지 기록할 수 있습니다."));
        }
        for (field,updated,original) in [("calibration.port_ids",ports,original_ports),("calibration.reference_planes",planes,original_planes)]
        {
            if updated != original
            {
                let leaf = if updated.is_empty()
                {
                    Value::Null
                }
                else
                {
                    json!({"value":updated,"evidence":evidence,"source_refs":[]})
                };
                values.insert(field.to_owned(),leaf);
            }
        }
        Ok(())
    }

    pub(super) fn review(&self, candidate: &Value) -> Div
    {
        let calibration = &candidate["record"]["calibration"];
        let selected = array(&calibration["port_ids"]["value"]);
        let planes = array(&calibration["reference_planes"]["value"]);
        let panel = div().flex().flex_col().children(self.0.iter().enumerate().map(|(index,port)| {
            let included = if selected.contains(&port.id) {"포함"} else {"미정"};
            let plane = axis::plane(planes, &port.id);
            let source = port.source_plane.as_deref();
            let comparison = axis::comparison(source, plane);
            status(format!("measurement-review-plane-{index}"),
                format!("{} · 교정 포트 {included} · 교정 기준면 {} · 자료 기준면 {} · {comparison}",
                    port.label, plane.unwrap_or("미정"), source.unwrap_or("미정")))
        }));
        let diagnostics = array(&candidate["context_assessment"]["diagnostics"]);
        panel.children(["uncovered_ports","plane_mismatch","plane_unknown","uncovered_planes","outside_calibration"]
            .into_iter().filter_map(|code| {
            let message = diagnostics.iter().find(|item| item["code"] == code)?["message"].as_str()?;
            Some(status(format!("measurement-review-{code}"),message.to_owned()))
        }))
    }
}
