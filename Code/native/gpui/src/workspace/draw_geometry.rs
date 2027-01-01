//! @brief 선과 원호의 입력 초안을 편집하고 확인한 형상만 한 개정에 저장한다.

mod departure;
mod typing;
mod input;

use input::Field;

use gpui::{Context, Div, Entity, FocusHandle, Pixels, Point, ScrollAnchor, Subscription, Window, div, point, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, LengthDisplayUnit, Result};
use uuid::Uuid;

use crate::board_scene::{Anchor, Coordinate, Curve, Drawing, Endpoint, LayerVisibility, PickedPoint, Projection, SnapPointer, SnapTargets};
use crate::note::Note;
use super::{TargetDeparture, Workspace, control, label, layer_control, named_control, section_title, stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool
{
    Line,
    Arc,
}

impl Tool
{
    /// @brief 도면과 명령 찾기에서 같은 그리기 도구 이름을 표시한다.
    pub(super) fn title(self) -> &'static str
    {
        match self
        {
            Self::Line => "선 만들기",
            Self::Arc => "원호 만들기",
        }
    }

    fn steps(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Line => &["시작점", "끝점"],
            Self::Arc => &["중심", "시작점", "끝 방향"],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Relation
{
    Horizontal,
    Vertical,
    Coincident { id: Uuid, anchor: Endpoint, endpoint: Endpoint },
    Midpoint { id: Uuid, endpoint: Endpoint },
    Tangent { id: Uuid, anchor: Endpoint },
}

impl Relation
{
    fn label(self) -> &'static str
    {
        match self
        {
            Self::Horizontal => "수평 구속",
            Self::Vertical => "수직 구속",
            Self::Coincident { .. } => "끝점 일치",
            Self::Midpoint { .. } => "선분 중점",
            Self::Tangent { .. } => "원호 접선",
        }
    }

    fn command(self) -> Value
    {
        match self
        {
            Self::Horizontal => json!({"kind":"parallel","axis":"x"}),
            Self::Vertical => json!({"kind":"parallel","axis":"y"}),
            Self::Coincident { id, anchor, endpoint } =>
                json!({"kind":"coincident","endpoint":endpoint.key(),"target":{"id":id,"point":anchor.key()}}),
            Self::Midpoint { id, endpoint } => json!({"kind":"midpoint","endpoint":endpoint.key(),"target":{"id":id,"point":"start"}}),
            Self::Tangent { id, anchor } => json!({"kind":"tangent","endpoint":"start","target":{"id":id,"point":anchor.key()}}),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct DraftPoint
{
    position: Coordinate,
    relation: Option<Relation>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Candidate
{
    pick: PickedPoint,
    relation: Option<Relation>,
}

pub(super) struct Draft
{
    tool: Tool,
    revision: Uuid,
    command: Uuid,
    id: Uuid,
    step: Uuid,
    layer: Option<Uuid>,
    unit: LengthDisplayUnit,
    width: Entity<Note>,
    x: Entity<Note>,
    y: Entity<Note>,
    save_focus: FocusHandle,
    coordinates_anchor: ScrollAnchor,
    save_anchor: ScrollAnchor,
    _focus_scroll: [Subscription; 3],
    points: Vec<DraftPoint>,
    cursor: Option<Candidate>,
    constraints: bool,
    clockwise: bool,
    applied: bool,
    invalid: Option<(Field, String)>,
}

impl Draft
{
    /// @brief 명령을 연 선폭·다음 점 입력의 이름과 실제 표시 단위를 함께 전달한다.
    pub(super) fn command_origin(&self, focus: &FocusHandle, cx: &gpui::App) -> Option<gpui::SharedString>
    {
        [&self.width, &self.x, &self.y].into_iter().find_map(|input| input.read(cx).origin_label(focus))
    }

    fn new(tool: Tool, revision: Uuid, unit: LengthDisplayUnit, scroll: gpui::ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let (symbol, _) = crate::core_display::unit_caption(unit);
        let width = cx.new(|cx| Note::new("draw-width", format!("선폭 ({symbol})"), cx).with_tab_index(51));
        let x = cx.new(|cx| Note::new("draw-x", format!("다음 점 X ({symbol})"), cx).with_tab_index(53));
        let y = cx.new(|cx| Note::new("draw-y", format!("다음 점 Y ({symbol})"), cx).with_tab_index(54));
        let save_focus = cx.focus_handle().tab_index(57).tab_stop(true);
        let coordinates_anchor = ScrollAnchor::for_handle(scroll.clone());
        let save_anchor = ScrollAnchor::for_handle(scroll);
        let x_focus = x.read(cx).focus.clone();
        let y_focus = y.read(cx).focus.clone();
        let reveal = |window: &Window| super::compact_design::stacked_width(window.viewport_size().width);
        let subscriptions = [
            super::scroll_focus_if(&x_focus,&coordinates_anchor,reveal,window,cx),
            super::scroll_focus_if(&y_focus,&coordinates_anchor,reveal,window,cx),
            super::scroll_focus_if(&save_focus,&save_anchor,reveal,window,cx),
        ];
        Self { tool, revision, command: Uuid::new_v4(), id: Uuid::new_v4(), step: Uuid::new_v4(),
            layer: None, unit, width, x, y, save_focus, coordinates_anchor, save_anchor, _focus_scroll: subscriptions,
            points: Vec::new(), cursor: None, constraints: false,
            clockwise: false, applied: false, invalid: None }
    }

    fn curve(&self, points: &[Coordinate]) -> Option<Curve>
    {
        match (self.tool, points)
        {
            (Tool::Line, &[a, b]) if gap(a, b) > 1e-9 => Some(Curve::Line([a, b])),
            (Tool::Arc, &[center, start, end]) => Curve::from_arc_points(center, start, end, self.clockwise),
            _ => None,
        }
    }

    fn coordinates(&self) -> Vec<Coordinate>
    {
        self.points.iter().map(|point| point.position).collect()
    }

    /// @brief 진행 중인 도구 이름과 사용자의 초안을 분리하여 상단에 표시한다.
    pub(super) fn active_tool(&self) -> Tool
    {
        self.tool
    }

    /// @brief 현재 단계에서 다음 좌표를 입력할 수 있는지 확인한다.
    pub(super) fn can_input_point(&self) -> bool
    {
        !self.applied && self.next().is_some()
    }

    fn next(&self) -> Option<&'static str>
    {
        self.tool.steps().get(self.points.len()).copied()
    }

    fn push(&mut self, point: DraftPoint, cx: &mut Context<Workspace>) -> Result<()>
    {
        if self.next().is_none()
        {
            return Err(Error::Conflict("마지막 점을 지운 뒤 새 위치를 입력하십시오."));
        }
        if point.position.iter().any(|value| !value.is_finite() || value.abs() > 1e9)
        {
            return Err(Error::Geometry("2D 표시 범위의 유한한 좌표를 입력하십시오."));
        }
        let mut staged = self.coordinates();
        staged.push(point.position);
        if staged.len() == self.tool.steps().len() && self.curve(&staged).is_none()
            || matches!((self.tool, staged.as_slice()), (Tool::Arc, &[a, b]) if gap(a, b) <= 1e-9)
        {
            return Err(Error::Geometry("서로 다른 위치의 점이나 끝 방향을 지정하십시오."));
        }
        self.points.push(point);
        if !matches!(self.invalid, Some((Field::Width, _)))
        {
            self.invalid = None;
        }
        self.step = Uuid::new_v4();
        self.cursor = None;
        self.x.update(cx, |note, cx| note.replace_value("", cx));
        self.y.update(cx, |note, cx| note.replace_value("", cx));
        Ok(())
    }

    /// @brief 현재 보이는 활성 층에 한해 미리보기와 클릭에 같은 위치와 구속 후보를 사용한다.
    fn pick(
        &self, drawing: &Drawing, visibility: &LayerVisibility, projection: &Projection, input: SnapPointer, snapping: bool,
    ) -> Option<Candidate>
    {
        self.next()?;
        let layer = self.layer.filter(|id| !visibility.hidden_layers.contains(id))?;
        let points = self.coordinates();
        let permitted = |point| match (self.tool, points.as_slice())
        {
            (Tool::Arc, &[center, start]) =>
            {
                let radius = gap(center, start);
                (gap(center, point) - radius).abs() <= radius * 1e-10
            }
            _ => true,
        };
        let endpoint = match (self.tool, points.len())
        {
            (Tool::Line, 0) | (Tool::Arc, 1) => Some(Endpoint::Start),
            (Tool::Line, 1) | (Tool::Arc, 2) => Some(Endpoint::End),
            _ => None,
        };
        let proposes = self.constraints && endpoint.is_some();
        let targets = SnapTargets { snapping, constraints: proposes };
        let pointer = input.position;
        let pick = drawing.pick_point(projection, input, targets, Some(layer), None, permitted);
        let mut candidate = Candidate { pick, relation: None };
        if let Some(endpoint) = endpoint.filter(|_| proposes)
        {
            candidate.relation = match pick.anchor
            {
                Some(Anchor::Endpoint { id, end }) => Some(Relation::Coincident { id, anchor:end, endpoint }),
                Some(Anchor::Midpoint { id }) => Some(Relation::Midpoint { id, endpoint }),
                // @brief 원호 중심과 선분 교차점에는 수평·수직·접선 구속을 덧붙이지 않는다.
                Some(Anchor::ArcCenter { .. } | Anchor::Intersection { .. }) => return Some(candidate),
                Some(Anchor::Grid) | None => None,
            };
            if candidate.relation.is_none() && let (Tool::Line, &[start]) = (self.tool, self.points.as_slice())
            {
                if let Some(Relation::Coincident { id, anchor, endpoint: Endpoint::Start }) = start.relation
                    && let Some(point) = drawing.tangent_point(id, anchor, projection, pointer)
                {
                    return Some(Candidate { pick: PickedPoint::free(point), relation: Some(Relation::Tangent { id, anchor }) });
                }
                let start = start.position;
                let from = projection.apply(start);
                let movement = pointer - from;
                let [dx, dy] = [f64::from(movement.x).abs(), f64::from(movement.y).abs()];
                if dx > 8.0 && dy <= 8.0
                {
                    candidate.pick = PickedPoint::free([pick.position[0], start[1]]);
                    candidate.relation = Some(Relation::Horizontal);
                }
                else if dy > 8.0 && dx <= 8.0
                {
                    candidate.pick = PickedPoint::free([start[0], pick.position[1]]);
                    candidate.relation = Some(Relation::Vertical);
                }
            }
        }
        Some(candidate)
    }

    fn command(&self, layer: Uuid, width: f64) -> Result<(&'static str, Value)>
    {
        let curve = self.curve(&self.coordinates()).ok_or(Error::Geometry("모든 점과 유효한 끝 방향을 지정하십시오."))?;
        let (operation, mut values) = match curve
        {
            Curve::Line([start, end]) =>
                ("create_line", json!({"id":self.id,"layer_id":layer,"width_mm":width,"start":start,"end":end})),
            Curve::Arc { center, radius, start, sweep } =>
                ("create_arc", json!({"id":self.id,"layer_id":layer,"width_mm":width,"center":center,
                    "radius_mm":radius,"start_angle_deg":start,"sweep_angle_deg":sweep})),
        };
        let relations = self.points.iter().filter_map(|point| point.relation).map(Relation::command).collect::<Vec<_>>();
        if !relations.is_empty()
        {
            values["relations"] = json!(relations);
        }
        Ok((operation, values))
    }

    /// @brief 실제로 표식을 그리는 스냅 후보만 좌표 안내에 사용한다.
    pub(super) fn snapped_cursor(&self) -> Option<PickedPoint>
    {
        self.cursor.map(|candidate| candidate.pick).filter(|pick| pick.anchor.is_some())
    }

    pub(super) fn picture(&self) -> DraftPicture
    {
        let mut points = self.coordinates();
        if let Some(cursor) = self.cursor.filter(|_| self.next().is_some())
        {
            points.push(cursor.pick.position);
        }
        let route = self.curve(&points).map(Curve::vertices)
            .or_else(|| (matches!(self.tool, Tool::Arc) && points.len() == 2).then_some(points));
        DraftPicture { points: self.coordinates(), route, cursor: self.cursor.map(|candidate| candidate.pick) }
    }

    /// @brief 같은 점을 지웠다가 다시 입력해도 이전 단계의 명령과 구분한다. 저장할 도형과 요청 ID는 유지한다.
    pub(super) fn render(&self, drawing: &Drawing, visibility: &LayerVisibility, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let step_id = self.step;
        let current = move |view: &Workspace| view.geometry_draft.as_ref().is_some_and(|draft| draft.step == step_id);
        let mut panel = div().id(format!("draw-step-{step_id}")).w_full().min_w_0().flex().flex_col().gap_2().border_1().border_color(rgb(0xd0d8e3)).p_3()
            .child(section_title(self.tool.title()));
        if !self.applied
        {
            let visible_layers = drawing.layers.iter().filter(|layer| !visibility.hidden_layers.contains(&layer.id));
            let layers = visible_layers.enumerate().map(|(index, layer)| {
                let id = layer.id;
                named_control(format!("draw-layer-{id}"), layer.name.clone(), index as isize)
                    .aria_selected(self.layer == Some(id))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(draft) = view.geometry_draft.as_mut()
                        {
                            if draft.layer != Some(id) && draft.points.iter().any(|point| point.relation.is_some())
                            {
                                view.error = Some("그리기 관계를 지정한 점을 지운 뒤 활성 층을 바꾸십시오.".to_owned());
                            }
                            else
                            {
                                draft.layer = Some(id);
                                draft.cursor = None;
                                view.error = None;
                                draft.width.read(cx).focus.clone().focus(window, cx);
                            }
                            cx.notify();
                        }
                    }))
            });
            panel = panel
                .child(label("draw-active-layer", self.layer.and_then(|id| drawing.layers.iter().find(|layer| layer.id == id))
                    .filter(|layer| !visibility.hidden_layers.contains(&layer.id))
                    .map_or_else(|| "보이는 도체층을 선택하십시오.".to_owned(), |layer| format!("활성 층 {}", layer.name))))
                .child(div().id("draw-layer-options").tab_group().tab_index(50).flex().flex_wrap().gap_2().children(layers))
                .child(super::compact_design::tracked_input(&self.width, cx))
                .children(self.input_alert(true))
                .child(layer_control("draw-constraints".into(), "그리기 구속", self.constraints, 52)
                    .aria_label("그리기 구속")
                    .on_click(cx.listener(|view, _, _, cx| {
                        if let Some(draft) = view.geometry_draft.as_mut()
                        {
                            draft.constraints = !draft.constraints;
                            draft.cursor = None;
                            cx.notify();
                        }
                    })))
                .when(matches!(self.tool, Tool::Arc), |panel| {
                    let text = if self.clockwise { "시계 방향" } else { "반시계 방향" };
                    panel.child(control("draw-arc-direction", text, 52).on_click(cx.listener(|view, _, _, cx| {
                        if let Some(draft) = view.geometry_draft.as_mut()
                        {
                            draft.clockwise = !draft.clockwise;
                            cx.notify();
                        }
                    })))
                })
                .children(self.points.iter().zip(self.tool.steps()).enumerate().map(|(index, (point, step))| {
                    let [x, y] = point.position.map(|value| self.unit.from_mm(value));
                    let (symbol, _) = crate::core_display::unit_caption(self.unit);
                    let [x, y] = [x, y].map(|value| crate::core_display::drawing_length(value, 6));
                    let mut text = format!("{step} · X {x} {symbol} · Y {y} {symbol}");
                    let relation = point.relation.map(|relation| relation.review_label(drawing));
                    if let Some(label) = &relation
                    {
                        text.push_str(" · ");
                        text.push_str(label);
                    }
                    let id = format!("draw-point-{index}");
                    div().id(id.clone()).accessibility_id(id).role(gpui::Role::Label).aria_value(text)
                        .text_sm().text_color(rgb(0x425970)).flex().flex_col()
                        .child(match relation
                        {
                            Some(label) => format!("{step} · {label}"),
                            None => (*step).to_owned(),
                        })
                        .child(format!("X  {x} {symbol}"))
                        .child(format!("Y  {y} {symbol}"))
                }))
                .when_some(self.cursor.and_then(|candidate| candidate.relation), |panel, relation|
                    panel.child(label("draw-relation-candidate", format!("구속 후보 · {}", relation.review_label(drawing)))))
                .when_some(self.next(), |panel, step| panel
                    .child(label("draw-next-point", format!("{step} 지정")))
                    .child(div().id("draw-coordinates-anchor").anchor_scroll(Some(self.coordinates_anchor.clone()))
                        .flex().flex_wrap().gap_2().child(div().flex_1().min_w(px(150.)).child(self.x.clone()))
                        .child(div().flex_1().min_w(px(150.)).child(self.y.clone())))
                    .children(self.input_alert(false))
                    .child(control("draw-add-coordinate", "좌표로 점 지정", 55).on_click(cx.listener(move |view, _, window, cx|
                    {
                        if current(view)
                        {
                            view.add_geometry_coordinates(window, cx);
                        }
                    }))))
                .when(!self.points.is_empty(), |panel| panel.child(control("draw-remove-point", "마지막 점 지우기", 56)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if let Some(draft) = view.geometry_draft.as_mut().filter(|draft| draft.step == step_id)
                        {
                            draft.points.pop();
                            draft.step = Uuid::new_v4();
                            draft.cursor = None;
                            draft.x.read(cx).focus.clone().focus(window, cx);
                            cx.notify();
                        }
                    }))));
        }
        let save = if self.applied { "미저장 도형 저장" } else { "도형 추가 후 저장" };
        panel.child(div().id("draw-save-anchor").anchor_scroll(Some(self.save_anchor.clone())).flex().flex_wrap().gap_2()
            .child(control("draw-save", save, 57).track_focus(&self.save_focus)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if current(view)
                    {
                        view.save_geometry_draft(window, cx);
                    }
                })))
            .when(!self.applied, |row| row.child(control("draw-cancel", "취소", 58)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    if current(view)
                    {
                        view.cancel_geometry_draft(window, cx);
                    }
                })))))
    }
}

pub(super) struct DraftPicture
{
    points: Vec<Coordinate>,
    route: Option<Vec<Coordinate>>,
    cursor: Option<PickedPoint>,
}

impl DraftPicture
{
    pub(super) fn paint(&self, window: &mut Window, projection: &Projection)
    {
        let color = rgb(0x087f72).into();
        if let Some(route) = &self.route
        {
            stroke(window, route.iter().map(|vertex| projection.apply(*vertex)), px(2.), color);
        }
        for &vertex in &self.points
        {
            let center = projection.apply(vertex);
            let offset = |x, y| center + point(px(x), px(y));
            stroke(window, [offset(-4., 0.), offset(4., 0.)].into_iter(), px(2.), color);
            stroke(window, [offset(0., -4.), offset(0., 4.)].into_iter(), px(2.), color);
        }
        if let Some(cursor) = self.cursor
        {
            cursor.paint(window, projection);
        }
    }
}

impl Workspace
{
    pub(super) fn begin_geometry_draft(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        let draft = Draft::new(tool, self.project.head(), self.length_unit, self.scroll.clone(), window, cx);
        draft.width.read(cx).focus.clone().focus(window, cx);
        self.geometry_draft = Some(draft);
        self.compact_design.edit_properties();
        self.error = None;
        cx.notify();
    }

    /// @brief 새 점 좌표의 원래 입력란을 열고 X 값에 초점을 준다.
    pub(super) fn focus_geometry_coordinates(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.geometry_draft.as_ref().filter(|draft| draft.can_input_point())
        {
            self.compact_design.show_properties();
            draft.x.read(cx).focus.clone().focus(window,cx);
            cx.notify();
        }
    }

    /// @brief 캔버스와 속성의 Esc 및 취소 단추에서 실제로 입력한 값만 확인한다.
    pub(super) fn cancel_geometry_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.geometry_draft.as_ref().is_some_and(|draft| !draft.applied)
            && !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.close_geometry_draft(window, cx);
        }
    }

    /// @brief 저장 완료 또는 명시적으로 버린 초안을 닫고 해당 도구에 초점을 돌린다.
    pub(super) fn close_geometry_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.geometry_draft.take()
        {
            self.focus_for_drawing_tool(draft.tool).focus(window, cx);
            if super::compact_design::stacked_width(window.viewport_size().width)
            {
                self.scroll.set_offset(Default::default());
            }
        }
        self.error = None;
        cx.notify();
    }

    /// @brief 막대를 새로 배치해도 도형을 그리기 시작한 단추에 복귀한다.
    fn focus_for_drawing_tool(&self, tool: Tool) -> FocusHandle
    {
        self.drawing_tool_focus.as_ref().expect("생성 도구의 초점이 필요합니다.").creation(tool)
    }

    pub(super) fn draw_click(&mut self, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>)
    {
        let (Some(bounds), Some(draft)) = (self.board_bounds.get(), self.geometry_draft.as_mut()) else
        {
            return;
        };
        let projection = self.viewport.projection(&self.drawing, bounds);
        let input = SnapPointer::at(pointer, draft.snapped_cursor());
        if let Some(cursor) = draft.pick(&self.drawing, &self.visibility, &projection, input, self.board_edit.snapping)
        {
            let point = DraftPoint { position: cursor.pick.position, relation: cursor.relation };
            self.error = draft.push(point, cx).err().map(|error| error.to_string());
            if draft.next().is_none()
            {
                draft.save_focus.focus(window, cx);
            }
            else if let Some(focus) = &self.board_edit.focus
            {
                focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    pub(super) fn draw_hover(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>)
    {
        let (Some(bounds), Some(draft)) = (self.board_bounds.get(), self.geometry_draft.as_mut()) else
        {
            return;
        };
        let projection = self.viewport.projection(&self.drawing, bounds);
        let input = SnapPointer::at(pointer, draft.snapped_cursor());
        let cursor = draft.pick(&self.drawing, &self.visibility, &projection, input, self.board_edit.snapping);
        if cursor != draft.cursor
        {
            draft.cursor = cursor;
            cx.notify();
        }
    }

    /// @brief 선택한 점에 맞춰 구속 제안도 다시 계산한다. 편집 중인 입력값과 초점은 유지한다.
    pub(super) fn cycle_drawing_cursor(&mut self, cx: &mut Context<Self>) -> bool
    {
        let (Some(bounds), Some(draft)) = (self.board_bounds.get(), self.geometry_draft.as_mut()) else
        {
            return false;
        };
        let Some(input) = draft.snapped_cursor().and_then(PickedPoint::next_candidate) else
        {
            return false;
        };
        if !bounds.contains(&input.position) || draft.revision != self.project.head()
        {
            self.clear_drawing_cursor(cx);
            return false;
        }
        let projection = self.viewport.projection(&self.drawing, bounds);
        draft.cursor = draft.pick(&self.drawing, &self.visibility, &projection, input, self.board_edit.snapping);
        cx.notify();
        true
    }

    pub(super) fn clear_drawing_cursor(&mut self, cx: &mut Context<Self>)
    {
        if self.geometry_draft.as_mut().is_some_and(|draft| draft.cursor.take().is_some())
        {
            cx.notify();
        }
    }

    fn add_geometry_coordinates(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(draft) = self.geometry_draft.as_mut() else
        {
            return;
        };
        self.error = None;
        let Some(x) = draft.read_field(Field::X, window, cx) else
        {
            return;
        };
        let Some(y) = draft.read_field(Field::Y, window, cx) else
        {
            return;
        };
        let result = draft.push(DraftPoint { position: [x, y], relation: None }, cx);
        if result.is_ok()
        {
            let focus = if draft.next().is_some() { draft.x.read(cx).focus.clone() } else { draft.save_focus.clone() };
            focus.focus(window, cx);
        }
        self.error = result.err().map(|error| error.to_string());
        cx.notify();
    }

    /// @brief 선과 원호를 한 번만 추가하고 적용 후 실패한 경우 기존 개정의 저장만 다시 시도한다.
    pub(super) fn save_geometry_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(draft) = self.geometry_draft.as_mut() else
        {
            return;
        };
        if !draft.applied
        {
            let Some(layer) = draft.layer.filter(|layer| !self.visibility.hidden_layers.contains(layer)) else
            {
                self.error = Some(Error::Conflict("보이는 도체층을 선택하십시오.").to_string());
                cx.notify();
                return;
            };
            self.error = None;
            let Some(width) = draft.read_field(Field::Width, window, cx) else
            {
                return;
            };
            let result = draft.command(layer, width).and_then(|(operation, values)|
            {
                self.project.apply_canvas_edit(draft.revision, draft.command, operation, &values)
            });
            if let Err(error) = result
            {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
            draft.applied = true;
            draft.step = Uuid::new_v4();
            self.selected = Some(draft.id);
        }
        let result = self.finish_edit();
        match result
        {
            Ok(()) => self.close_geometry_draft(window, cx),
            Err(error) =>
            {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
}

fn gap(a: Coordinate, b: Coordinate) -> f64
{
    (a[0] - b[0]).hypot(a[1] - b[1])
}
