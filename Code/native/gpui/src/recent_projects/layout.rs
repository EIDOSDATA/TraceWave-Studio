//! @brief 왼쪽에서 프로젝트 작업을 고르고 오른쪽에서 최근 경로와 저장 개정을 확인한다.

use super::*;
use crate::workspace::{control_frame_base, label};

const EDGE: u32 = 0xd5deea;
pub(super) const BLUE: u32 = 0x1464ce;
pub(super) const SELECTED_FILL: u32 = 0xe7f1ff;

impl Studio
{
    /// @brief 환경 진단은 기존 상단 명령에서 열고 시작 화면에서 작업자를 자동 실행하지 않는다.
    pub(crate) fn startup(&self, compact: bool, cx: &mut Context<Self>) -> Div
    {
        let colors = crate::preferences::system_colors(crate::preferences::current(cx));
        let create = control_frame_base("start-new-project", "새 프로젝트", 3).track_focus(&self.new_project_button)
            .bg(rgb(BLUE)).text_color(rgb(0xffffff)).px_3().py_2().border_2().border_color(rgb(BLUE))
            .hover(|style| style.bg(rgb(0x1157b3)))
            .focus(|style| style.border_color(rgb(0x0b2545)).underline())
            .child("＋ 새 프로젝트").on_click(cx.listener(Self::begin_new_project));
        let open = control("open-saved-project", "프로젝트 열기", 4).track_focus(&self.project_button)
            .px_3().py_2().bg(rgb(0xffffff)).on_click(cx.listener(Self::choose_project));
        let recover = control("startup-recovery", "복구 후보 확인", 5).track_focus(&self.recovery_button)
            .px_3().py_2().bg(rgb(0xffffff)).on_click(cx.listener(Self::begin_recovery));
        let actions = div().id("startup-actions").accessibility_id("startup-actions").role(Role::Group)
            .aria_label("프로젝트 시작").flex().flex_none().gap_2().bg(rgb(0xf1f6fc))
            .when(compact, |bar| bar.w_full().flex_wrap().items_center().p_2())
            .when(!compact, |bar| bar.w(px(220.)).flex_col().p_3()
                .child(crate::studio_header::wordmark(colors))
                .child(label("startup-purpose", "안테나 설계 작업 공간".to_owned()).mb_3()))
            .child(create).child(open).child(recover)
            .when(!compact, |bar| bar.child(div().flex_1().min_h_0())
                .child(section_title("실행 환경").text_sm())
                .child(label("startup-environment", "상단 환경 진단에서 CAD와 해석 작업자의 연결을 확인하세요.".to_owned())));
        div().w_full().flex_1().min_h_0().min_w_0().flex().text_sm().text_color(rgb(0x20344c))
            .bg(rgb(0xffffff)).border_1().border_color(rgb(EDGE))
            .when(compact, |panel| panel.flex_col())
            .child(actions)
            .child(self.recent.render(compact, cx))
    }
}

impl RecentProjects
{
    /// @brief 검색 뒤에도 화면에 보이는 프로젝트와 상세 명령이 같은 경로를 가리키게 한다.
    pub(super) fn render(&self, compact: bool, cx: &mut Context<Studio>) -> Div
    {
        // @brief 작은 창에서도 긴 경로와 확대된 두 검색 결과를 함께 볼 수 있게 위아래 여백만 줄인다.
        let panel = div().flex_1().w_full().min_w_0().min_h_0().flex().flex_col().gap_2().p_3()
            .when(compact, |panel| panel.py_2())
            .child(div().w_full().flex().flex_none().items_center().justify_between().gap_2()
                .child(section_title("최근 프로젝트"))
                .child(control("recent-project-refresh", "최근 목록 새로 고침", 20)
                    .on_click(cx.listener(|studio, _, _, cx|
                    {
                        studio.error = None;
                        studio.load_recent_projects(cx);
                    }))))
            .child(div().w_full().flex_none().child(self.search.clone()));
        if self.loading
        {
            return panel.child(status_label("최근 프로젝트 확인 중"));
        }
        if let Some(error) = &self.error
        {
            return panel.child(div().id("recent-project-error").accessibility_id("recent-project-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        let visible = &self.view.visible;
        let Some(selected) = self.view.selected else
        {
            let message = if self.projects.is_empty()
            {
                "최근에 연 프로젝트가 없습니다."
            }
            else
            {
                "검색과 일치하는 최근 프로젝트가 없습니다."
            };
            return panel.child(status_label(message))
                .child(label("startup-guidance",
                    "새 프로젝트를 만들거나 저장 폴더를 여세요. CAD와 해석 작업자 없이도 입력과 저장이 가능합니다.".to_owned())
                    .bg(rgb(0xeaf3ff)).p_2());
        };
        panel.child(div().id("recent-project-columns").accessibility_id("recent-project-columns").role(Role::Group)
            .aria_label("프로젝트, 위치, 저장 개정 시각, 상태").flex_none().px_2().py_1().bg(rgb(0xf1f5fa))
            .child(columns("프로젝트", "위치", "저장 개정 시각", "상태", compact, false)))
            .child(div().id(("recent-project-list", self.view.rows_id)).accessibility_id("recent-project-list").role(Role::Group)
                .aria_label(format!("최근 프로젝트 {}개", visible.len()))
                .flex().flex_col().flex_initial().min_h_0().max_h(px(260.))
                .overflow_y_scroll().track_scroll(&self.focus.scroll)
                .children(visible.iter().copied().map(|index| self.row(index, index == selected, compact, cx))))
            .child(detail(&self.projects[selected], self.view.action_id, compact, cx))
            .when(!compact, |panel| panel.child(label("recent-navigation",
                "↑ ↓ 선택    Home 처음    End 마지막    Enter 열기 또는 폴더 찾기".to_owned())
                .mt_3().bg(rgb(0xeaf3ff)).p_2()))
    }
}

/// @brief 상태가 바뀔 수 있으므로 잠금과 손상은 재확인을 안내하고 누락된 위치만 재연결한다.
fn detail(project: &DesktopRecentProject, action_id: usize, compact: bool, cx: &mut Context<Studio>) -> Div
{
    let path = project.path.clone();
    let missing = matches!(project.status, DesktopRecentStatus::Missing);
    let (title, action) = if missing
    {
        ("마지막으로 확인한 개정", control("recent-project-locate", "이동한 폴더 찾기", 19)
            .on_click(cx.listener(move |studio, event, window, cx|
            {
                if studio.recent.view.action_id == action_id
                {
                    studio.choose_recent_relocation(&path, event, window, cx);
                }
            })))
    }
    else
    {
        ("저장 개정", control("recent-project-open", "선택한 프로젝트 열기", 19)
            .on_click(cx.listener(move |studio, _, window, cx|
            {
                if studio.recent.view.action_id == action_id
                {
                    studio.open_recent_project(&path, window, cx);
                }
            })))
    };
    let status = project_status(project.status);
    let date = project.revision_time.as_deref().unwrap_or("기록 없음");
    let stamp = format!("{status} · {}", abbreviated_date(date));
    let revision = project.saved_revision.to_string();
    let short = revision.split('-').next().unwrap_or(&revision);
    div().w_full().min_w_0().flex().flex_none().flex_col().gap_1().border_t_1().border_color(rgb(EDGE)).pt_2()
        .child(div().flex().flex_wrap().items_center().gap_2()
            .child(section_title("선택한 프로젝트"))
            .child(label("recent-selected-status", stamp.clone()).role(Role::Time)
                .aria_label(stamp).aria_value(format!("{status} · {date}"))))
        .child(label("recent-selected-revision", format!("{} · {title} {short}", project.name))
            .aria_value(format!("{} · {title} {revision}", project.name))
            .when(compact, |line| line.truncate()))
        .child(label("recent-selected-path", display_path(&project.path)))
        .child(div().id(("recent-action", action_id)).flex().child(action))
}

/// @brief 초점선과 독립된 선택 막대의 폭을 제목과 모든 행에 확보한다. 좁은 창의 시각은 상세에 둔다.
pub(super) fn columns(name: &str, path: &str, date: &str, status: &str, compact: bool, active: bool) -> Div
{
    let cell = |value: &str, width| div().w(relative(width)).min_w_0().truncate().child(value.to_owned());
    let marker = div().w(px(5.)).h(gpui::rems(1.)).flex_none().when(active, |bar| bar.bg(rgb(BLUE)));
    let project = div().flex().flex_1().min_w_0().gap_2()
        .child(cell(name, 0.42))
        .child(div().flex_1().min_w_0().truncate().child(path.to_owned()));
    let details = div().flex().min_w_0().gap_2()
        .when(compact, |part| part.w(gpui::rems(7.5)))
        .when(!compact, |part| part.w(gpui::rems(18.)))
        .when(!compact, |part| part.child(cell(date, 0.60)))
        .child(div().flex_1().min_w_0().truncate().child(status.to_owned()));
    div().w_full().min_w_0().flex().items_center().text_sm().gap_2()
        .child(marker).child(project).child(details)
}
