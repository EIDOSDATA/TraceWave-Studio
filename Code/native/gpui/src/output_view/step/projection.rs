//! @brief 선택한 STEP 기록에서만 원 게시의 표시 메시를 불러오고 시야와 몸체 선택을 유지한다.

mod controls;

use super::selection::identities;
use super::{Mode, Projection, StepView, Workspace, command, control, evidence::validation, label, rows};
use crate::orbit::step::Axis;
use gpui::{ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Role, Stateful, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeSet;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

/// @brief 재검수 보고서 자체의 매니페스트와 원 게시의 매니페스트를 분리한다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding
{
    job: Uuid,
    revision: Uuid,
    snapshot: Uuid,
    digest: String,
}

impl Binding
{
    /// @brief 같은 봉인본을 사용해도 게시 기록과 별도 수신 기록의 시점 단추를 구분한다.
    fn view_controls(&self) -> String
    {
        format!("step-views-{}", self.job)
    }

    /// @brief 완료된 STEP 게시 및 해당 별도 재검수에만 표시 요청을 만든다.
    pub(super) fn from_record(item: &Value) -> Option<Self>
    {
        if item["state"] != "completed" || item["profile"] != "rfad.step.mechanical/0.1"
        {
            return None;
        }
        let digest = match item["operation_method"].as_str()
        {
            Some("export.build") => item["manifest_sha256"].as_str()?,
            Some("export.verify") => item["result"]["source_manifest_sha256"].as_str()?,
            _ => return None,
        };
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return None;
        }
        let id = |value: &Value| Uuid::parse_str(value.as_str()?).ok();
        Some(Self
        {
            job: id(&item["job_id"])?,
            revision: id(&item["snapshot"]["revision_id"])?,
            snapshot: id(&item["snapshot"]["snapshot_id"])?,
            digest: digest.to_owned(),
        })
    }

    /// @brief 보고서와 표시 메시의 몸체 대응을 확인한 뒤에만 정투영을 만든다.
    fn load(&self, project: &Project, item: &Value) -> Result<Projection>
    {
        let mesh = project.desktop_step_mesh(self.job, self.revision, self.snapshot, &self.digest)?;
        let bodies = rows(&validation(item)["bodies"]);
        let report = identities(bodies).ok_or(Error::Integrity("STEP 검수의 몸체 식별자가 없거나 중복됩니다."))?;
        let shown = mesh.bodies.iter().map(|body| body.identity.id).collect::<BTreeSet<_>>();
        if report.len() != mesh.bodies.len() || shown.len() != report.len() || !report.iter().all(|id| shown.contains(id))
        {
            return Err(Error::Integrity("STEP 검수와 표시 메시의 원본 몸체가 다릅니다."));
        }
        Ok(Projection::new(mesh))
    }
}

const RESUME: &str = "원 게시의 동일한 봉인 입력과 해시가 맞는 표시 메시 및 원본 대응표가 있어야 정투영을 열 수 있습니다.";

/// @brief 키보드와 접근성 명령이 같은 보기 상태를 변경한다.
#[derive(Clone, Copy)]
enum Change
{
    Axis(Axis),
    Body(Option<bool>),
    Row,
    Close,
}

/// @brief 좁은 작업대에서만 도크와 출력 탭 사이의 높이에 맞추고 원래 정투영 크기를 상한으로 둔다.
fn projection_layout(width: f32, height: f32) -> (bool, f32)
{
    if height <= 0.
    {
        return (false, 320.);
    }
    let beside = width >= 620. && height < 470.;
    (beside, (height - 16.).clamp(100., 320.))
}

impl StepView
{
    /// @brief 일반 열기와 행 선택 모두 원본을 다시 검증한다. 실패하면 직전 몸체와 속성도 지운다.
    pub(super) fn open_projection(
        &mut self, binding: &Binding, item: &Value, body: Option<Uuid>, project: &Project,
    ) -> FocusHandle
    {
        let prior = self.scene.as_ref().filter(|_| self.binding.as_ref() == Some(binding)).map(Projection::axis);
        self.clear();
        self.binding = Some(binding.clone());
        if let Some(id) = body
        {
            self.table.remember(binding, id);
        }
        let result = binding.load(project, item).and_then(|mut scene|
        {
            if let Some(id) = body && !scene.select_id(id)
            {
                return Err(Error::Integrity("선택한 검수 행에 대응하는 표시 몸체가 없습니다."));
            }
            if let Some(axis) = prior
            {
                scene.orient(axis);
            }
            Ok(scene)
        });
        match result
        {
            Ok(scene) =>
            {
                self.scene = Some(scene);
                self.canvas.handle()
            }
            Err(error) =>
            {
                self.error = Some(format!("정투영 미제공 · {error} {RESUME}"));
                self.open.handle()
            }
        }
    }

    /// @brief 이전 기록의 상태는 새로 선택한 입력에 넘기지 않는다.
    pub(super) fn projection(&self, item: &Value, table: Option<Stateful<Div>>, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().w_full().min_w_0().flex().flex_col().gap_1().children(table);
        let Some(binding) = Binding::from_record(item) else
        {
            return panel.child(label("output-step-no-mesh", RESUME.to_owned()));
        };
        let current = self.binding.as_ref() == Some(&binding);
        if current && let Some(scene) = &self.scene
        {
            let selected = match self.active_body(item)
            {
                Some(body) =>
                {
                    let name = body["label"].as_str().or_else(|| body["id"].as_str()).unwrap_or("이름 미기록");
                    format!("선택한 몸체 · {name}")
                }
                None => "전체 몸체".to_owned(),
            };
            let keyboard = binding.clone();
            let pointer = binding.clone();
            let area = self.scroll.bounds().size;
            let (beside, height) = projection_layout(f32::from(area.width), f32::from(area.height));
            let canvas = scene.render().h(gpui::px(height))
                .on_key_down(cx.listener(move |workspace, event, window, cx| key(workspace, &keyboard, event, window, cx)))
                .on_click(cx.listener(move |workspace, event, window, cx| pick(workspace, &pointer, event, window, cx)));
            let status = div().flex().flex_wrap().items_center().justify_between().gap_x_2()
                .child(label("output-step-scene-status", scene.caption()))
                .child(label("output-step-selection", selected));
            let actions = controls::actions(&binding, scene, cx);
            let canvas = canvas.track_focus(&self.canvas.handle());
            // 짧은 창에서는 표와 그림을 함께 볼 수 없어도 선택한 몸체와 네 시점은 그림 옆에 둔다.
            let comparison = if beside
            {
                let sidebar = div().w(gpui::relative(0.47)).min_w_0().flex_none().flex().flex_col().gap_2()
                    .child(status).child(actions);
                panel.child(div().w_full().min_w_0().flex().items_start().gap_2()
                    .child(sidebar).child(div().flex_1().min_w_0().child(canvas)))
            }
            else
            {
                panel.child(actions).child(status).child(canvas)
            };
            return div().w_full().min_w_0().flex().flex_col().gap_2()
                .child(self.canvas.track_trailing_preview(comparison))
                .child(label("output-step-mesh-run", format!("원 게시의 표시 메시 · 실행 {}", scene.run())))
                .child(label("output-step-projection-purpose",
                    "표시용 삼각형입니다. 형상 검수는 위의 저장된 판정을 따릅니다. 좌우 방향키로 몸체를 고르고 Enter로 검수 행에 돌아갑니다. Home은 전체 보기입니다.".to_owned()));
        }
        let button = control("output-step-projection-open", "게시 원본 정투영 보기", 190);
        panel.when(current, |panel| panel.when_some(self.error.as_ref(), |panel, error|
            panel.child(div().id("output-step-no-mesh").accessibility_id("output-step-no-mesh")
                .role(Role::Alert).aria_label(error.clone()).bg(rgb(0xfff6e8)).p_2().child(error.clone()))))
            .child(self.open.track(command(button, cx, move |view, project, _|
            {
                if view.mode != Mode::Step || Binding::from_record(&view.detail).as_ref() != Some(&binding)
                {
                    return Ok(None);
                }
                Ok(Some(view.step.open_projection(&binding, &view.detail, None, project)))
            })))
    }

    /// @brief 정투영 버튼은 출력 설정과 별도로 화면과 선택만 갱신한다.
    /// @details 같은 그림에 초점이 남아도 선택 이름과 조작부의 줄 수가 바뀌면 새 배치에서 다시 맞춘다.
    fn change(&mut self, change: Change) -> Option<FocusHandle>
    {
        match change
        {
            Change::Axis(axis) => self.scene.as_mut()?.orient(axis),
            Change::Body(back) => self.scene.as_mut()?.select(back),
            Change::Row => return self.selected_row(),
            Change::Close =>
            {
                let focus = self.table.restore().unwrap_or_else(|| self.open.handle());
                self.scene = None;
                self.binding = None;
                self.error = None;
                return Some(focus);
            }
        }
        self.canvas.reveal_after_layout(&self.scroll);
        Some(self.canvas.handle())
    }
}

/// @brief 게시와 재수신이 같은 메시를 쓰더라도 다른 작업의 지연 입력은 적용하지 않는다.
fn matches_record(view: &super::super::OutputView, expected: &Binding) -> bool
{
    view.mode == Mode::Step && view.step.binding.as_ref() == Some(expected)
        && Binding::from_record(&view.detail).as_ref() == Some(expected)
}

/// @brief 정투영의 키보드 명령에는 원본 기록 변경이나 게시 동작이 없다.
fn key(workspace: &mut Workspace, source: &Binding, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform
    {
        return;
    }
    let change = match event.keystroke.key.as_str()
    {
        "left" => Change::Body(Some(true)),
        "right" => Change::Body(Some(false)),
        "home" => Change::Body(None),
        "enter" => Change::Row,
        "escape" => Change::Close,
        _ => return,
    };
    let focus = workspace.edit_output(|view, _|
    {
        if !matches_record(view, source) || !view.step.canvas.handle().is_focused(window)
        {
            return None;
        }
        view.step.change(change)
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }
}

/// @brief 화면의 가장 앞쪽 몸체를 원래 보고서의 이름으로 선택한다.
fn pick(workspace: &mut Workspace, source: &Binding, event: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let ClickEvent::Mouse(event) = event
    {
        workspace.edit_output(|view, _|
        {
            if matches_record(view, source) && let Some(scene) = view.step.scene.as_mut()
            {
                scene.pick(event.up.position);
                view.step.canvas.reveal_after_layout(&view.step.scroll);
                view.step.canvas.handle().focus(window, cx);
            }
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::{Binding, Uuid, projection_layout};
    use serde_json::json;

    /// @brief 검수표가 작업대를 넘어도 초점이 있는 정투영은 가리지 않는다.
    #[test]
    fn fit_projection_between_output_tabs_and_job_dock()
    {
        assert_eq!(projection_layout(0., 0.), (false, 320.));
        assert_eq!(projection_layout(692., 290.), (true, 274.));
        assert_eq!(projection_layout(692., 364.), (true, 320.));
        assert_eq!(projection_layout(520., 290.), (false, 274.));
        assert_eq!(projection_layout(1132., 770.), (false, 320.));
    }

    /// @brief 재검수 매니페스트는 원 게시 매니페스트를 대신할 수 없다.
    #[test]
    fn reread_binds_the_original_manifest_and_the_selected_revision()
    {
        let source = "a".repeat(64);
        let mut record = json!({"state":"completed","profile":"rfad.step.mechanical/0.1",
            "operation_method":"export.verify","job_id":Uuid::from_u128(3),
            "snapshot":{"snapshot_id":Uuid::from_u128(2),"revision_id":Uuid::from_u128(1)},
            "manifest_sha256":"b".repeat(64),"result":{"source_manifest_sha256":source}});
        let binding = Binding::from_record(&record).unwrap();
        assert_eq!(binding.digest, source);
        record["job_id"] = json!(Uuid::from_u128(9));
        assert_ne!(Binding::from_record(&record).unwrap().view_controls(), binding.view_controls());
        record["job_id"] = json!(Uuid::from_u128(3));
        record["snapshot"]["revision_id"] = json!(Uuid::from_u128(4));
        assert_ne!(Binding::from_record(&record), Some(binding));
        record["result"]["source_manifest_sha256"] = json!(null);
        assert!(Binding::from_record(&record).is_none());
        record["operation_method"] = json!("geometry.build");
        assert!(Binding::from_record(&record).is_none());
        record["operation_method"] = json!("export.build");
        record["state"] = json!("cancelled");
        assert!(Binding::from_record(&record).is_none());
    }
}
