//! @brief 선택한 STEP 기록에서만 원 게시의 표시 메시를 불러오고 시야와 몸체 선택을 유지한다.

use super::{Mode, Projection, StepView, Workspace, command, control, evidence::validation, label, rows};
use crate::orbit::step::Axis;
use gpui::{ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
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
    /// @brief 완료된 STEP 게시 및 해당 별도 재검수에만 표시 요청을 만든다.
    fn from_record(item: &Value) -> Option<Self>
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
        if bodies.len() != mesh.bodies.len() || mesh.bodies.iter().any(|body|
        {
            !bodies.iter().any(|entry| entry["id"] == json!(body.identity.id))
        })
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
    Close,
}

impl StepView
{
    /// @brief 이전 기록의 상태는 새로 선택한 입력에 넘기지 않는다.
    pub(super) fn projection(&self, item: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2();
        let Some(binding) = Binding::from_record(item) else
        {
            return panel.child(label("output-step-no-mesh", RESUME.to_owned()));
        };
        let current = self.binding.as_ref() == Some(&binding);
        if current && let Some(scene) = &self.scene
        {
            let name = scene.selected().and_then(|id| rows(&validation(item)["bodies"]).iter()
                .find(|body| body["id"] == json!(id))).and_then(|body| body["label"].as_str());
            let selected = name.map_or_else(|| "전체 몸체".to_owned(), |label| format!("선택한 몸체 · {label}"));
            let canvas = scene.render().on_key_down(cx.listener(key)).on_click(cx.listener(pick));
            return panel.child(actions(cx))
                .child(label("output-step-scene-status", scene.title()))
                .child(label("output-step-selection", selected))
                .child(self.canvas.track(canvas))
                .child(label("output-step-mesh-run", format!("원 게시의 표시 메시 · 실행 {}", scene.run())))
                .child(label("output-step-projection-purpose",
                    "표시용 삼각형입니다. 형상 검수는 위의 저장된 판정을 따릅니다. 좌우 방향키로 몸체를 선택하고 Home으로 전체를 봅니다.".to_owned()));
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
                view.step.clear();
                view.step.binding = Some(binding.clone());
                match binding.load(project, &view.detail)
                {
                    Ok(scene) =>
                    {
                        view.step.scene = Some(scene);
                        Ok(Some(view.step.canvas.handle()))
                    }
                    Err(error) =>
                    {
                        view.step.error = Some(format!("정투영 미제공 · {error} {RESUME}"));
                        Ok(Some(view.step.open.handle()))
                    }
                }
            })))
    }

    /// @brief 정투영 버튼은 출력 설정과 별도로 화면과 선택만 갱신한다.
    fn change(&mut self, change: Change) -> Option<FocusHandle>
    {
        match change
        {
            Change::Axis(axis) => self.scene.as_mut()?.orient(axis),
            Change::Body(back) => self.scene.as_mut()?.select(back),
            Change::Close =>
            {
                self.clear();
                return Some(self.open.handle());
            }
        }
        Some(self.canvas.handle())
    }
}

/// @brief 시점을 바꾸거나 이전·다음 몸체를 선택하고 초점을 같은 도면으로 돌린다.
fn actions(cx: &mut Context<Workspace>) -> Div
{
    let controls = [
        ("output-step-view-oblique", "사시도", Change::Axis(Axis::Oblique)),
        ("output-step-view-top", "윗면", Change::Axis(Axis::Top)),
        ("output-step-view-front", "정면", Change::Axis(Axis::Front)),
        ("output-step-view-side", "옆면", Change::Axis(Axis::Side)),
        ("output-step-body-prev", "이전 몸체", Change::Body(Some(true))),
        ("output-step-body-next", "다음 몸체", Change::Body(Some(false))),
        ("output-step-body-all", "전체 몸체", Change::Body(None)),
        ("output-step-projection-close", "정투영 닫기", Change::Close),
    ];
    div().flex().flex_wrap().gap_1().children(controls.into_iter().enumerate().map(|(index, (id, title, change))|
    {
        command(control(id, title, 192 + index as isize), cx, move |view, _, _|
        {
            if view.mode != Mode::Step || view.step.binding.is_none() || view.step.binding != Binding::from_record(&view.detail)
            {
                return Ok(None);
            }
            Ok(view.step.change(change))
        })
    }))
}

/// @brief 정투영의 키보드 명령에는 원본 기록 변경이나 게시 동작이 없다.
fn key(workspace: &mut Workspace, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>)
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
        "escape" => Change::Close,
        _ => return,
    };
    if let Some(focus) = workspace.edit_output(|view, _| view.step.change(change)).flatten()
    {
        focus.focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }
}

/// @brief 화면의 가장 앞쪽 몸체를 원래 보고서의 이름으로 선택한다.
fn pick(workspace: &mut Workspace, event: &ClickEvent, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let ClickEvent::Mouse(event) = event
    {
        workspace.edit_output(|view, _|
        {
            if let Some(scene) = view.step.scene.as_mut()
            {
                scene.pick(event.up.position);
                view.step.canvas.handle().focus(window, cx);
            }
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::{Binding, Uuid, json};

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
