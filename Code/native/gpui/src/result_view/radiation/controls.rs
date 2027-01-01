//! @brief 기록된 θ·φ 묶음과 개별 방위각을 이동하고 첫 행과 마지막 행에서 초점을 되돌린다.

use super::{PHI_PAGE_SIZE, RadiationView, Tab, Workspace, control, number, status};
use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, rgb};

impl RadiationView
{
    /// @brief 좁은 작업면에서도 선택 방위각과 같은 표의 극각을 표시한다.
    pub(super) fn theta_label(&self, theta: f64, rows: usize) -> Stateful<Div>
    {
        status("radiation-theta", format!("θ {theta}° · {}번 · 총 {rows}개", self.theta + 1))
    }

    /// @brief 표를 넘겨도 전체 표본의 순번과 각도를 함께 읽는다.
    pub(super) fn phi_label(&self, columns: usize) -> Stateful<Div>
    {
        let azimuth = number(&self.page["phi_deg"][self.selected_phi], 1., "°");
        status("radiation-selected-phi", format!("선택 φ {azimuth} · {}번 · 총 {columns}개", self.selected_phi + 1))
            .font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x174982))
    }

    /// @brief 표본이 있는 범위에서만 이전·다음 버튼을 만들고 이동 후에도 표시된 버튼에 초점을 둔다.
    pub(super) fn controls(
        &self, theta: f64, rows: usize, columns: usize, end: usize, compact: bool, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let mut row = div().flex().flex_wrap().items_center().gap_2()
            .when(!compact, |line| line.child(self.theta_label(theta, rows)));
        for (next, id, title, focus, index) in [
            (false, "radiation-theta-prev", "이전 θ", &self.previous_theta, 35),
            (true, "radiation-theta-next", "다음 θ", &self.next_theta, 36),
        ]
        {
            if (!next && self.theta == 0) || (next && self.theta + 1 >= rows)
            {
                continue;
            }
            row = row.child(focus.track(self.visit.command(control(id, title, index), cx, move |view, project|
            {
                if !view.radiation.current(view)
                {
                    return None;
                }
                let old = view.radiation.theta;
                view.radiation.theta = if next
                {
                    (old + 1).min(rows - 1)
                }
                else
                {
                    old.saturating_sub(1)
                };
                view.load_radiation(project);
                let table = &view.radiation;
                if table.theta == 0 || (next && table.theta + 1 < rows)
                {
                    Some(table.next_theta.handle())
                }
                else
                {
                    Some(table.previous_theta.handle())
                }
            })));
        }
        row = row.child(status("radiation-phi", format!("φ 표본 {}~{end}번 · 총 {columns}개", self.phi_offset + 1)));
        let mut samples = div().flex().flex_wrap().items_center().gap_2()
            .when(!compact, |line| line.child(self.phi_label(columns)));
        for (next, id, title, focus, index) in [
            (false, "radiation-phi-prev", "이전 φ 묶음", &self.previous_phi, 37),
            (true, "radiation-phi-next", "다음 φ 묶음", &self.next_phi, 38),
            (false, "radiation-sample-prev", "이전 φ 표본", &self.previous_sample, 45),
            (true, "radiation-sample-next", "다음 φ 표본", &self.next_sample, 46),
        ]
        {
            let group = index < 40;
            let position = if group
            {
                self.phi_offset
            }
            else
            {
                self.selected_phi
            };
            let step = if group
            {
                PHI_PAGE_SIZE
            }
            else
            {
                1
            };
            if (!next && position == 0) || (next && position + step >= columns)
            {
                continue;
            }
            let target = if next
            {
                position + step
            }
            else
            {
                position.saturating_sub(step)
            };
            let button = focus.track(self.visit.command(control(id, title, index), cx, move |view, _|
            {
                if view.tab != Tab::Polarization || !view.radiation.current(view)
                    || !view.radiation.page["phi_deg"][target].is_number()
                {
                    return None;
                }
                let table = &mut view.radiation;
                table.select_phi(target);
                let forward = target == 0 || (next && target + step < columns);
                let focus = match (group, forward)
                {
                    (true, true) => &table.next_phi,
                    (true, false) => &table.previous_phi,
                    (false, true) => &table.next_sample,
                    (false, false) => &table.previous_sample,
                };
                Some(focus.handle())
            }));
            if group
            {
                row = row.child(button);
            }
            else
            {
                samples = samples.child(button);
            }
        }
        div().min_w_0().flex().flex_col().gap_1().child(row).child(samples)
    }
}
