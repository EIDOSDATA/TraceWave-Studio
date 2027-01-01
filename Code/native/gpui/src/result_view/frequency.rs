//! @brief 전력과 방사 분석에 공통인 주파수 선택과 단추 초점을 관리한다.

use super::{ResultView, Tab, Workspace, array, control, status, workbench};
use gpui::{Context, Div, Stateful, div, prelude::*};
use serde_json::json;

impl ResultView
{
    /// @brief 탭과 원본 및 기록 순번이 바뀌면 이전 주파수 명령을 해제한다. 편파의 방향 복귀도 구분한다.
    fn frequency_group(&self) -> String
    {
        let context = match self.tab
        {
            Tab::Polarization => format!("polarization-{}", self.radiation.visit_id()),
            Tab::Power => format!("power-{}", self.power.observation_id),
            _ => "pattern".to_owned(),
        };
        workbench::command_group(&self.detail, &format!("frequency-{context}-{}", self.frequency))
    }

    /// @brief 원본에 봉인된 관측 주파수를 선택하고 이동 버튼 초점을 유지한다.
    pub(super) fn frequency_controls(&self, count: usize, frequency: f64, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().id(self.frequency_group())
            .flex().flex_wrap().items_center().gap_2()
            .child(status("result-frequency", format!("관측 주파수 {:.9} GHz", frequency / 1e9)))
            .when(self.frequency > 0, |line| line.child(self.frequency_button(false, cx)))
            .when(self.frequency + 1 < count, |line| line.child(self.frequency_button(true, cx)))
    }

    /// @brief 표시했던 원본과 관측이 그대로일 때만 이전·다음 주파수 요청을 받는다.
    fn frequency_button(&self, forward: bool, cx: &mut Context<Workspace>) -> Div
    {
        let (button, focus) = if forward
        {
            (control("result-frequency-next", "다음 주파수", 34), &self.next_frequency)
        }
        else
        {
            (control("result-frequency-prev", "이전 주파수", 33), &self.previous_frequency)
        };
        let origin = json!({"source":self.detail["source"], "pin":self.detail["pin"]});
        let group = self.frequency_group();
        let current = self.frequency;
        let tab = self.tab;
        focus.track(workbench::command(button, cx, move |view, project|
        {
            if view.tab != tab || view.frequency != current || view.frequency_group() != group
                || !workbench::same_result(&origin, &view.detail)
            {
                return None;
            }
            let index = if forward
            {
                current.checked_add(1)?
            }
            else
            {
                current.checked_sub(1)?
            };
            let count = array(&view.metrics["rows"]).len();
            if index >= count
            {
                return None;
            }
            if tab == Tab::Power
            {
                view.load_power(project, index);
                if view.metrics.is_null()
                {
                    return view.power.focus_handle(view);
                }
            }
            else
            {
                view.frequency = index;
                view.load_radiation(project);
                if tab == Tab::Pattern && let Some(retry) = view.pattern.retry_focus()
                {
                    return Some(retry);
                }
            }
            if index == 0 || (forward && index + 1 < count)
            {
                Some(view.next_frequency.handle())
            }
            else
            {
                Some(view.previous_frequency.handle())
            }
        }))
    }
}
