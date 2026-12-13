//! @brief 정렬 원본의 포트 기준을 유지하며 실제 검토할 연산과 편집값을 표시한다.

use super::*;
use super::navigation::{cancel, discard, keep, move_operation, switch_grid, toggle_reference, move_port};

impl AlignmentView
{
    pub(in crate::result_view::measurement) fn properties(&self) -> Option<Div>
    {
        let panel = div().flex().flex_col().p_2().gap_2().child(section_title("정렬 조건"));
        if let Some(draft) = &self.draft
        {
            let active = draft.operations.into_iter().filter(|operation| draft.active(*operation))
                .map(Operation::label).collect::<Vec<_>>();
            let order = if active.is_empty()
            {
                "선택 전".to_owned()
            }
            else
            {
                active.join(" → ")
            };
            return Some(panel.child(status("measurement-align-order", format!("연산 순서 · {order}")))
                .child(status("measurement-align-revision", format!("작성 기준 개정 {}", draft.revision)))
                .child(status("measurement-align-policy", "원문 보존 · 외삽과 결측 건너뛰기 금지".to_owned())));
        }
        self.history.as_ref().map(|history| panel.child(history.properties()))
    }
}

impl Draft
{
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        if self.confirmation.visible
        {
            return self.confirmation.render(["measurement-align-discard-question", "measurement-align-keep", "measurement-align-discard"],
                "입력한 정렬 조건과 사유를 버리시겠습니까?", [keep, discard], cx);
        }
        let original = self.source["summary"]["name"].as_str().or_else(|| self.source["label"].as_str()).unwrap_or("고정 원본");
        let mut panel = div().flex().flex_col().gap_2().child(section_title("측정 자료 정렬"))
            .child(status("measurement-align-source", format!("{original} · SHA-256 {}", text(&self.source["pin"]["dataset_sha256"]))))
            .child(input_pair(&self.name, &self.reason)).child(self.evidence.render())
            .child(section_title("파생 자료의 포트 순서")).child(self.ports(cx));
        if !self.references.is_empty()
        {
            let title = "기준 임피던스 재정규화";
            let button = selected(control("measurement-align-renormalize", title, 75), title, self.renormalize);
            panel = panel.child(self.reference_focus.track(trigger(button, cx, toggle_reference)));
        }
        if self.renormalize
        {
            panel = panel.children(self.references.iter().map(Input::render));
        }
        let grids = [("measurement-align-grid-unchanged", "원래 표본", Grid::Unchanged),
            ("measurement-align-grid-list", "명시 주파수 보간", Grid::Explicit),
            ("measurement-align-grid-range", "선형 격자 보간", Grid::Range)];
        let mut grid_modes = div().flex().flex_wrap().gap_2();
        for (index, (id, title, grid)) in grids.into_iter().enumerate()
        {
            let button = selected(control(id, title, 77), title, self.grid == grid);
            grid_modes = grid_modes.child(self.grid_focus[index].track(trigger(button, cx, move |workspace, window, cx|
            {
                switch_grid(workspace, grid, index, window, cx);
            })));
        }
        panel = panel.child(section_title("주파수 격자")).child(grid_modes);
        panel = match self.grid
        {
            Grid::Unchanged => panel,
            Grid::Explicit => panel.child(self.frequencies.render()).child(self.gap.render()),
            Grid::Range => panel.child(input_pair(&self.start, &self.stop)).child(input_pair(&self.count, &self.gap)),
        };
        panel = panel.child(self.operation_order(cx));
        let current = self.review.as_ref().filter(|review| self.input(cx).ok().as_ref() == Some(&review.input));
        if let Some(review) = current
        {
            panel = panel.child(review_table(review));
        }
        let review = control("measurement-align-review", "정렬 검토", 90).track_focus(&self.review_button.focus)
            .anchor_scroll(Some(self.review_button.anchor.clone()));
        let mut row = div().flex().flex_wrap().gap_2().child(trigger(review, cx, review_click));
        if current.is_some_and(|review| review.candidate["can_apply"] == true)
        {
            let apply = control("measurement-align-apply", "정렬 파생 자료 적용", 91)
                .track_focus(&self.apply_button.focus).anchor_scroll(Some(self.apply_button.anchor.clone()));
            row = row.child(trigger(apply, cx, apply_click));
        }
        let close = trigger(control("measurement-align-cancel", "정렬 취소", 92), cx, cancel);
        panel.child(row.child(self.confirmation.cancel.track(close)))
    }

    /// @brief 새 순번과 함께 원래 포트 이름, 기준면을 표시한다.
    fn ports(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_1();
        let descriptor = &self.source["descriptor"];
        for (index, &source) in self.order.iter().enumerate()
        {
            let port = descriptor["port_names"][source].as_str().unwrap_or("이름 미정");
            let plane = descriptor["reference_planes"][source].as_str().unwrap_or("기준면 미정");
            let label = format!("{}번 포트 · 원래 {}번 {port} · {plane}", index + 1, source + 1);
            let mut row = div().flex().flex_wrap().items_center().gap_2()
                .child(status(format!("measurement-align-port-{index}"), label.clone()));
            if index > 0
            {
                let button = named_control(format!("measurement-align-up-{index}"), "위로 이동", 73)
                    .aria_label(format!("{label} 위로 이동"));
                row = row.child(self.port_focus[index][0].track(trigger(button, cx, move |workspace, window, cx|
                {
                    move_port(workspace, index, index - 1, window, cx);
                })));
            }
            if index + 1 < self.order.len()
            {
                let button = named_control(format!("measurement-align-down-{index}"), "아래로 이동", 74)
                    .aria_label(format!("{label} 아래로 이동"));
                row = row.child(self.port_focus[index][1].track(trigger(button, cx, move |workspace, window, cx|
                {
                    move_port(workspace, index, index + 1, window, cx);
                })));
            }
            panel = panel.child(row);
        }
        panel
    }

    fn operation_order(&self, cx: &mut Context<Workspace>) -> Div
    {
        let active: Vec<_> = self.operations.into_iter().enumerate().filter(|(_,operation)| self.active(*operation)).collect();
        let mut panel = div().flex().flex_col().gap_1();
        if active.len() > 1
        {
            panel = panel.child(section_title("연산 순서")).children(active.iter().enumerate().map(|(position,&(slot,operation))|
            {
                let label = operation.label();
                let id = operation.index();
                let [up,down] = &self.operation_controls[id];
                div().flex().flex_wrap().gap_2()
                    .child(status(format!("measurement-align-operation-{position}"),format!("{}단계 {label}",position + 1)))
                    .when(position > 0, |row|
                    {
                        let previous = active[position-1].0;
                        row.child(trigger(named_control(format!("measurement-align-operation-up-{id}"),format!("{label} 먼저 적용"),83)
                            .track_focus(&up.focus).anchor_scroll(Some(up.anchor.clone()))
                            , cx, move |workspace, window, cx|
                            {
                                move_operation(workspace,slot,previous,usize::from(position == 1),window,cx);
                            }))
                    })
                    .when(position + 1 < active.len(), |row|
                    {
                        let next = active[position+1].0;
                        let next_direction = usize::from(position + 2 < active.len());
                        row.child(trigger(named_control(format!("measurement-align-operation-down-{id}"),format!("{label} 나중에 적용"),83)
                            .track_focus(&down.focus).anchor_scroll(Some(down.anchor.clone()))
                            , cx, move |workspace, window, cx|
                            {
                                move_operation(workspace,slot,next,next_direction,window,cx);
                            }))
                    })
            }));
        }
        panel
    }
}


fn review_table(review: &Review) -> Div
{
    let candidate = &review.candidate;
    let mut panel = div().flex().flex_col().gap_1();
    if candidate["can_apply"] == true
    {
        let ports = array(&candidate["descriptor"]["port_names"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        let count = candidate["page"]["total"].as_u64().unwrap_or(0);
        panel = panel.child(status("measurement-align-preview-label",format!("검토한 포트 순서 {ports} · 복소 표본 {count}개")));
        let samples = array(&candidate["page"]["samples"]).iter().take(HISTORY_PAGE).enumerate().map(|(index,row)|
        {
            (format!("measurement-align-preview-{index}"),vec![frequency_text(&row["frequency_hz"]),number_text(&row["real"]),
                number_text(&row["imag"]),sample_state(&row["status"]).to_owned()])
        }).collect();
        panel = panel.child(table("measurement-align-preview","정렬 후보의 첫 회로망 채널",&["주파수","실수","허수","상태"],samples));
        let diagnostics = array(&candidate["diagnostics"]);
        if !diagnostics.is_empty()
        {
            let total = candidate["diagnostic_count"].as_u64().unwrap_or_default();
            let descriptor = &candidate["descriptor"];
            for (index,name) in array(&descriptor["port_names"]).iter().enumerate()
            {
                let reference = impedance(&descriptor["z0_ohm"][index]);
                panel = panel.child(status(format!("measurement-align-preview-reference-{index}"),
                    format!("{}번 포트 {} · 기준 임피던스 {reference}",index + 1,text(name))));
            }
            panel = panel.child(status("measurement-align-diagnostic-count",format!("후보 수치 진단 1~{}행 · 총 {total}행",diagnostics.len())))
                .child(diagnostics::diagnostics_table("measurement-align-diagnostics",diagnostics,0));
        }
    }
    panel.children(array(&candidate["issues"]).iter().enumerate().map(|(index,issue)|
    {
        let id = format!("measurement-align-issue-{index}");
        let message = format!("{} {}",text(&issue["code"]),text(&issue["message"]));
        div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
    }))
}
