//! @brief 주파수를 옮기거나 전력 탭으로 돌아올 때 봉인한 방사 원문과 요청 표본을 대조한다.

use super::{PowerView, ResultView, Workspace, observation, workbench};
use crate::result_view::Tab;
use crate::workspace::control;
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 조회 실패 뒤에는 기존 전력 수치 대신 요청한 주파수와 원본 참조만 남긴다.
#[derive(Clone, PartialEq)]
pub(super) struct Target
{
    hz: f64,
    sources: Value,
}

/// @brief 처음부터 원문을 읽지 못했으면 주파수를 추정하지 않는다.
pub(super) struct Failure
{
    target: Option<Target>,
    message: String,
    request: Uuid,
}

impl Failure
{
    /// @brief 같은 관측을 다시 읽지 못한 경우에도 재시도 명령을 새로 발급한다.
    pub(super) fn new(target: Option<Target>, message: String) -> Self
    {
        Self { target, message, request: Uuid::new_v4() }
    }

    pub(super) fn request(&self) -> Uuid
    {
        self.request
    }
}

/// @brief 표시 자릿수가 같더라도 실제 주파수나 방사 원본이 다르면 같은 관측이 아니다.
pub(super) fn target(detail: &Value, metrics: &Value, index: usize) -> Result<Option<Target>, &'static str>
{
    let Some((row, hz)) = observation(detail, metrics, index)? else
    {
        return Ok(None);
    };
    let sources = row["source_refs"].as_array().filter(|items| !items.is_empty())
        .ok_or("전력 관측의 방사 원본 참조를 확인할 수 없습니다.")?;
    if sources.iter().any(|source| !source["sha256"].is_string() || !source["uri"].is_string())
    {
        return Err("방사 원본 경로나 해시가 없습니다.");
    }
    Ok(Some(Target { hz, sources: row["source_refs"].clone() }))
}

/// @brief 선택 원본과 요청 표본이 일치하는 경우에만 두 표와 오른쪽 방사 기록을 함께 교체한다.
pub(super) fn validate(detail: &Value, metrics: &Value, index: usize, expected: Option<&Target>)
    -> Result<(), &'static str>
{
    let actual = target(detail, metrics, index)?;
    if expected.is_some() && actual.as_ref() != expected
    {
        return Err("요청한 관측 주파수 또는 방사 원본이 다릅니다.");
    }
    Ok(())
}

impl ResultView
{
    /// @brief 원본 재검사에 실패해도 요청 순번을 유지하며 다른 결과를 열면 선택을 초기화한다.
    pub(in crate::result_view) fn load_power(&mut self, project: &Project, index: usize)
    {
        self.frequency = index;
        let expected = if self.metrics.is_null()
        {
            self.power.failure.take().and_then(|failure| failure.target)
        }
        else
        {
            match target(&self.detail, &self.metrics, index)
            {
                Ok(target) => target,
                Err(message) =>
                {
                    self.metrics = Value::Null;
                    self.power.failure = Some(Failure::new(None, message.to_owned()));
                    return;
                }
            }
        };
        self.metrics = Value::Null;
        let response = project.read_pinned_metrics(&self.detail["source"], &self.detail["pin"]);
        let message = match response
        {
            Ok(metrics) =>
            {
                match validate(&self.detail, &metrics, index, expected.as_ref())
                {
                    Ok(()) =>
                    {
                        self.power.reset();
                        self.metrics = metrics;
                        return;
                    }
                    Err(reason) => reason.to_owned(),
                }
            }
            Err(error) => error.to_string(),
        };
        self.power.failure = Some(Failure::new(expected, message));
    }
}

impl PowerView
{
    /// @brief 새 결과와 이전 결과 사이에서 재시도 대상을 공유하지 않는다.
    pub(in crate::result_view) fn reset(&mut self)
    {
        self.failure = None;
        self.observation_id = Uuid::new_v4();
    }

    /// @brief 사라진 주파수 단추에서 같은 관측의 복구 명령으로 초점을 넘긴다.
    pub(super) fn recovery(&self, view: &ResultView, failure: &Failure, cx: &mut Context<Workspace>) -> Div
    {
        let index = view.frequency;
        let requested = failure.target.as_ref().map_or_else(|| format!("{}번", index + 1),
            |target| format!("{}번 · {:.9} GHz", index + 1, target.hz / 1e9));
        let text = format!("전력 관측을 읽지 못했습니다. 요청한 관측은 {requested}입니다. 원본을 확인한 뒤 다시 읽으십시오. {}", failure.message);
        let origin = json!({"source":view.detail["source"],"pin":view.detail["pin"]});
        let request = failure.request();
        let retry = workbench::command(control("result-power-retry", "같은 관측 다시 읽기", 32), cx, move |view, project|
        {
            if view.tab != Tab::Power || view.frequency != index || view.power.failure.as_ref().map(Failure::request) != Some(request)
                || !workbench::same_result(&origin, &view.detail)
            {
                return None;
            }
            view.load_power(project, index);
            view.power.focus_handle(view)
        });
        let panel = div().flex().flex_col().gap_2().items_start()
            .child(div().id("result-power-error").accessibility_id("result-power-error").role(Role::Alert)
                .aria_label(text.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(text))
            .child(div().id(format!("power-retry-{request}")).child(retry.track_focus(&self.entry.handle())));
        self.entry.track_trailing_preview(panel)
    }
}
