//! @brief 봉인한 전기장과 자기장을 성분별 Yee 좌표에 맞춰 표시한다.

use super::array;
use crate::workspace::{FocusTarget, Workspace};
use gpui::{Bounds, Context, FocusHandle, Pixels, ScrollHandle, Window};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::{FieldQuery, Project};
use uuid::Uuid;

mod geometry;
mod jump;
mod layout;
mod maximum;
mod navigation;
mod outline;
mod projection;
mod properties;
mod roi;
mod samples;

#[cfg(test)]
mod tests;

use samples::PlaneImage;

const AXES: [&str; 3] = ["x", "y", "z"];
const AXIS_NAMES: [&str; 3] = ["X", "Y", "Z"];
const IN_PLANE_AXES: [[&str; 2]; 3] = [["y", "z"], ["x", "z"], ["x", "y"]];
const PLANES: [(&str, &str); 3] = [("field-plane-x", "YZ"), ("field-plane-y", "XZ"), ("field-plane-z", "XY")];

pub(super) struct FieldView
{
    description: Value,
    slice_request: Uuid,
    image: Option<Rc<PlaneImage>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    editor: Option<roi::Editor>,
    component: usize,
    normal: usize,
    plane: usize,
    marker: usize,
    jump: jump::Jump,
    error: Option<String>,
    components_focus: [FocusTarget; 6],
    normal_focus: [FocusTarget; 3],
    plane_focus: [FocusTarget; 2],
    viewport: ScrollHandle,
    chart_focus: FocusTarget,
    marker_focus: [FocusTarget; 2],
    projection: projection::Projection,
    maximum_focus: FocusTarget,
}

impl FieldView
{
    /// @brief 기존 탭 순서를 유지하며 각 명령과 단면의 초점 위치를 실제 배치 후에 계산한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self {
            description: Value::Null,
            slice_request: Uuid::new_v4(),
            image: None,
            bounds: Rc::default(),
            editor: None,
            component: 0,
            normal: 2,
            plane: 0,
            marker: 0,
            jump: jump::Jump::new(scroll, window, cx),
            error: None,
            components_focus: std::array::from_fn(|index| FocusTarget::new(60 + index as isize, window, cx)),
            normal_focus: std::array::from_fn(|index| FocusTarget::new(66 + index as isize, window, cx)),
            plane_focus: [69, 70].map(|order| FocusTarget::new(order, window, cx)),
            viewport: scroll.clone(),
            chart_focus: FocusTarget::new(71, window, cx),
            marker_focus: [72, 73].map(|order| FocusTarget::new(order, window, cx)),
            projection: projection::Projection::new(scroll, window, cx),
            maximum_focus: FocusTarget::new(77, window, cx),
        }
    }

    /// @brief 다른 봉인 결과로 이동할 때 표본과 화면 좌표를 함께 버린다.
    pub(super) fn reset(&mut self)
    {
        self.description = Value::Null;
        self.clear_slice();
        self.editor = None;
        self.component = 0;
        self.normal = 2;
        self.plane = 0;
    }

    /// @brief 새 단면이나 범위를 조회할 때만 이전 도구와 입력 요청을 만료한다.
    fn clear_slice(&mut self)
    {
        self.slice_request = Uuid::new_v4();
        self.projection.clear();
        self.image = None;
        self.bounds.set(None);
        self.set_marker(0);
        self.error = None;
    }

    /// @brief 단면이 없을 때는 오류 또는 미기록 사유로 초점을 옮긴다.
    pub(super) fn chart_handle(&self) -> Option<FocusHandle>
    {
        (self.image.is_some() || self.error.is_some() || self.description["status"] == "unavailable")
            .then(|| self.chart_focus.handle())
    }

    /// @brief 선택한 결과의 좌표와 첫 단면을 열고 같은 원본에 재진입하면 표본 위치를 유지한다.
    pub(super) fn open(&mut self, project: &Project, detail: &Value)
    {
        if self.image.is_some() || self.description["status"] == "unavailable"
        {
            return;
        }
        self.clear_slice();
        match project.read_pinned_fields(&detail["source"], &detail["pin"], FieldQuery::Describe)
        {
            Ok(description) =>
            {
                self.description = description;
                if self.description["status"] != "unavailable"
                {
                    self.open_center(project, detail);
                }
            }
            Err(error) =>
            {
                self.description = Value::Null;
                self.error = Some(error.to_string());
            }
        }
    }

    /// @brief 전기장과 자기장은 각자 기록한 축과 간격을 사용한다.
    fn components(&self) -> impl Iterator<Item = (&Value, &Value)>
    {
        array(&self.description["monitors"]).iter().flat_map(|monitor|
        {
            array(&monitor["components"]).iter().map(move |component| (monitor, component))
        })
    }

    fn plane_count(&self) -> usize
    {
        self.components().nth(self.component).map_or(0, |(_, component)|
        {
            array(&component["coordinates_mm"][AXES[self.normal]]).len()
        })
    }

    /// @brief 성분 또는 단면 방향이 달라지면 새 격자의 첫 표본에서 조회 범위를 정한다.
    fn open_center(&mut self, project: &Project, detail: &Value)
    {
        self.plane = self.plane_count() / 2;
        let editor = self.components().nth(self.component).and_then(|(_, component)|
        {
            let axes = IN_PLANE_AXES[self.normal];
            let dimensions = axes.map(|axis| array(&component["coordinates_mm"][axis]).len());
            roi::Editor::new(dimensions, axes)
        });
        self.editor = editor;
        self.read_slice(project, detail);
    }

    /// @brief 페이지 일부라도 일치하지 않으면 이전 단면이나 미완성 단면을 보여 주지 않는다.
    fn read_slice(&mut self, project: &Project, detail: &Value)
    {
        self.clear_slice();
        let Some((monitor, component)) = self.components().nth(self.component) else
        {
            self.error = Some("기록한 필드 성분을 찾을 수 없습니다.".to_owned());
            return;
        };
        let Some(editor) = &self.editor else
        {
            self.error = Some("선택한 성분의 단면 좌표를 확인할 수 없습니다.".to_owned());
            return;
        };
        let image = PlaneImage::read(monitor, component, self.normal, self.plane, editor.applied, |selection|
        {
            project.read_pinned_fields(&detail["source"], &detail["pin"], FieldQuery::Page(selection))
                .map_err(|error| error.to_string())
        });
        match image
        {
            Ok(image) => self.image = Some(Rc::new(image)),
            Err(error) => self.error = Some(error),
        }
    }
}
