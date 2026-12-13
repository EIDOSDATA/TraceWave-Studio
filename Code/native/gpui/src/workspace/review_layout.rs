//! @brief 해석 조건과 실행 전 검토의 프로젝트 탐색과 속성을 본문 양옆에 둔다.

use super::{Pane, Workspace, section_title, stroke};
use gpui::{Context, Div, FontWeight, Role, Stateful, canvas, div, point, prelude::*, px, rgb};

/// @brief 선으로 그린 탐색 기호로 기판·조건·해석·결과의 종류를 구별한다.
fn symbol(page: Pane) -> impl IntoElement
{
    canvas(|_, _, _| (), move |bounds, _, window, _|
    {
        let paths: &[&[(f32, f32)]] = match page
        {
            Pane::Design => &[&[(1., 5.), (8., 1.), (15., 5.), (8., 9.), (1., 5.)],
                &[(1., 8.), (8., 12.), (15., 8.)], &[(1., 11.), (8., 15.), (15., 11.)]],
            Pane::TargetBand => &[&[(1., 13.), (4., 13.), (5., 3.), (11., 3.), (12., 13.), (15., 13.)]],
            Pane::Conditions => &[&[(1., 4.), (15., 4.)], &[(1., 11.), (15., 11.)],
                &[(5., 1.), (5., 7.)], &[(11., 8.), (11., 14.)]],
            Pane::SolverReview => &[&[(1., 8.), (6., 13.), (15., 2.)]],
            Pane::Results => &[&[(1., 1.), (1., 14.), (15., 14.)], &[(3., 5.), (6., 6.), (9., 11.), (15., 3.)]],
            _ => &[&[(2., 4.), (14., 4.)], &[(2., 8.), (14., 8.)], &[(2., 12.), (14., 12.)]],
        };
        for line in paths
        {
            let points = line.iter().map(|&(x, y)| point(bounds.left() + px(x), bounds.top() + px(y)));
            stroke(window, points, px(1.35), rgb(0x3165a1).into());
        }
    }).size(px(16.)).flex_none()
}

fn group_title(title: &'static str) -> Div
{
    div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0x526981))
        .px_3().py_2().bg(rgb(0xf4f7fb)).child(title)
}

impl Workspace
{
    /// @brief 하위 작업은 상단 명령과 같은 이동·미적용 입력 확인을 거친다.
    fn review_tree(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let pages = [
            ("board", "기판과 레이어", Pane::Design),
            ("targets", "설계 목표", Pane::TargetBand),
            ("conditions", "해석 조건", Pane::Conditions),
            ("review", "실행 전 검토", Pane::SolverReview),
            ("study", "프로젝트 연구", Pane::GridStudy),
            ("progress", "연구 진행", Pane::StudyProgress),
            ("results", "해석 결과", Pane::Results),
            ("jobs", "작업 기록", Pane::Jobs),
        ];
        let mut tree = div().id("solver-project-tree").accessibility_id("solver-project-tree")
            .role(Role::Group).aria_label("프로젝트 탐색").w(px(212.)).flex_none()
            .bg(rgb(0xffffff)).border_r_1().border_color(rgb(0xd5deea)).overflow_y_scroll()
            .child(group_title("프로젝트"))
            .child(div().px_3().py_2().text_sm().font_weight(FontWeight::SEMIBOLD).child(self.title.clone()));
        for (index, (key, title, page)) in pages.into_iter().enumerate()
        {
            if matches!(page, Pane::GridStudy | Pane::StudyProgress)
                && self.grid_study.is_none() && self.pane != Pane::StudyProgress
            {
                continue;
            }
            if page == Pane::GridStudy && self.grid_study.is_none()
            {
                continue;
            }
            if index == 2
            {
                tree = tree.child(group_title("해석"));
            }
            let id = format!("solver-tree-{key}");
            let active = self.pane == page;
            let row = div().id(id.clone()).accessibility_id(id).role(Role::Button).aria_label(title)
                .tab_index(400 + index as isize).cursor_pointer().h(px(32.)).flex().items_center().pl_4()
                .gap_2().text_sm().border_1().border_color(gpui::rgba(0))
                .hover(|style| style.bg(rgb(0xeff5fd))).focus(|style| style.border_color(rgb(0x1464ce)))
                .when(active, |row| row.bg(rgb(0xe1eeff)).text_color(rgb(0x1157b3))
                    .font_weight(FontWeight::SEMIBOLD).aria_label(format!("{title} · 선택됨")))
                .child(symbol(page)).child(title)
                .on_click(cx.listener(move |view, _, window, cx| view.request_navigation(page, window, cx)));
            tree = tree.child(row);
        }
        tree
    }

    /// @brief 좁은 창에서는 상단 탐색을 유지하고 속성부터 본문 흐름으로 되돌린다.
    pub(super) fn review_layout(
        &self, content: Stateful<Div>, inspector: Div, compact: bool, stacked: bool, cx: &mut Context<Self>,
    ) -> Stateful<Div>
    {
        let saved = if self.project.head() == self.project.saved_revision()
        {
            "저장됨"
        }
        else
        {
            "미저장 변경 있음"
        };
        let width = if compact
        {
            px(225.)
        }
        else
        {
            px(266.)
        };
        let properties = div().id("solver-inspector").accessibility_id("solver-inspector")
            .role(Role::Group).aria_label("해석 속성").flex_none().bg(rgb(0xffffff))
            .border_l_1().border_color(rgb(0xd5deea))
            .child(group_title("속성"))
            .child(inspector.w_full().border_0())
            .child(div().px_3().pt_2().child(section_title("프로젝트 개정 상태").text_sm()))
            .child(div().px_3().py_1().text_sm().text_color(rgb(0x475f77)).child(saved));
        let content = content.bg(rgb(0xffffff)).px_4().py_2();
        if stacked
        {
            return content.child(properties.w_full());
        }
        div().id("solver-workbench").flex().flex_1().min_h_0().w_full()
            .when(!compact, |row| row.child(self.review_tree(cx)))
            .child(content)
            .child(properties.w(width).overflow_y_scroll())
    }
}
