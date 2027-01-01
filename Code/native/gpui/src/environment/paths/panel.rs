//! @brief 네이티브 CAD와 해석 작업자의 적용 경로, 변경 후보 및 응답을 나란히 배치한다.

use super::{EnvironmentView, Section, Worker};
use crate::environment::{Scope, layout::Palette};
use crate::recent_projects::display_path;
use gpui::{Context, Div, FontWeight, Role, div, prelude::*, rgb};
use std::path::Path;

/// @brief 경로 검사와 실제 프로젝트 해석의 검증 범위를 구분한다.
pub(super) const VERIFICATION: &str = "이 PC의 CAD 임시 형상 생성과 openEMS·CSXCAD 버전 응답을 확인합니다. 설계와 해석 정확도는 별도 검증합니다.";

/// @brief 저장 전 재검사와 후보 응답은 현재 적용한 실행 파일의 상태와 분리한다.
pub(super) fn candidate_state(running: Option<Scope>, checked_at: Option<&str>, failed: bool) -> String
{
    match (running, checked_at)
    {
        (Some(Scope::Save), _) => "저장 전 재검사 중".to_owned(),
        (Some(Scope::Candidate), _) => "후보 경로 검사 중".to_owned(),
        (_, Some(time)) => format!("후보 검사 시각 {time}"),
        _ if failed => "후보 유지 · 적용 경로 변경 없음".to_owned(),
        _ => "후보 실행 파일의 응답을 확인하세요.".to_owned(),
    }
}

/// @brief 시각적 줄바꿈을 추가해도 화면 읽기 도구에는 원래 경로를 전달한다.
fn path_line(id: String, title: &str, path: Option<&Path>, fallback: &str, palette: Palette) -> Div
{
    let value = path.map_or_else(|| fallback.to_owned(), display_path);
    let visible = value.replace('\\', "\\\u{200b}").replace('/', "/\u{200b}");
    div().w_full().min_w_0().flex().flex_col().gap_1().text_color(rgb(palette.ink))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title.to_owned()))
        .child(div().id(id.clone()).accessibility_id(id).role(Role::Label)
            .aria_value(format!("{title} · {value}")).bg(rgb(palette.header)).p_1().child(visible))
}

/// @brief 명시 선택과 검사할 파일이 같으면 경로 한 줄을 공유하되 자동 검색의 결과는 별도로 표시한다.
fn choice_lines(id: &str, selected: Option<&Path>, future: Option<&Path>, show_preview: bool, palette: Palette) -> Div
{
    let choice = format!("environment-path-choice-{id}");
    let preview = format!("environment-path-preview-{id}");
    if show_preview && let Some(path) = future && selected == Some(path)
    {
        let label = format!("검사 후보 · {}", display_path(path));
        return div().child(div().id(preview.clone()).accessibility_id(preview)
            .role(Role::Group).aria_label(label)
            .child(path_line(choice, "사용자 선택 · 검사 후보", selected, "자동 검색", palette)));
    }
    div().flex().flex_col().gap_2()
        .child(path_line(choice, "사용자 선택", selected, "자동 검색", palette))
        .when(show_preview, |column|
        {
            column.child(path_line(preview, "검사 후보", future, "경로 미구성", palette))
        })
}

/// @brief 연결 검사 결과와 실행 파일의 명시·자동 선택 상태를 구별한다.
fn message(id: &str, value: String, color: u32) -> gpui::Stateful<Div>
{
    div().id(id.to_owned()).accessibility_id(id.to_owned()).role(Role::Label).aria_value(value.clone())
        .text_color(rgb(color)).min_w_0().child(value)
}

impl EnvironmentView
{
    /// @brief 적용 상태는 구성 요소에서 사용한 경로를 표시하고 후보 응답은 편집기에만 표시한다.
    fn path_column(&self, worker: Worker, palette: Palette, cx: &mut Context<Self>) -> gpui::Stateful<Div>
    {
        let editor = &self.runtime;
        let pending = editor.dirty();
        let effective = &editor.preview;
        let checked = if pending
        {
            editor.response()
        }
        else
        {
            self.applied.response(&self.paths)
        };
        let (id, title, active, selected, future, response) = match worker
        {
            Worker::Cad => ("cad", "OCCT CAD 작업자", &self.paths.cad, &editor.draft.cad,
                &effective.cad, checked.map(|check| &check.cad)),
            Worker::OpenEms => ("openems", "openEMS와 CSXCAD", &self.paths.openems, &editor.draft.openems,
                &effective.openems, checked.map(|check| &check.openems)),
        };
        let mut heading = div().flex().flex_wrap().items_center().justify_between().gap_1()
            .bg(rgb(palette.header)).px_2().py_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title));
        if let Some(Ok(version)) = response
        {
            let scope = if pending
            {
                "후보 응답 확인"
            }
            else
            {
                "적용 경로 응답 확인"
            };
            heading = heading.child(message(&format!("environment-path-response-{id}"),
                format!("{scope} · {version}"), palette.success));
        }
        // 두 단추가 공유하는 위치를 사용자 선택과 검사 후보에 한 번만 연결한다.
        let index = worker as usize * 2;
        let choice = choice_lines(id, selected.as_deref(), future.as_deref(), pending && active != future, palette)
            .id(format!("environment-path-selection-{id}"))
            .anchor_scroll(Some(editor.controls[index].anchor.clone()));
        let applied = path_line(format!("environment-path-{id}"), "적용 경로", active.as_deref(), "경로 미구성", palette);
        let mut column = div().id(format!("environment-path-column-{id}"))
            .anchor_scroll(Some(editor.columns[worker as usize].clone()))
            .accessibility_id(format!("environment-path-column-{id}")).role(Role::Group).aria_label(title)
            .min_w_0().flex_1().flex().flex_col().gap_2().p_2()
            .border_1().border_color(rgb(palette.line))
            .child(heading);
        // 다른 창에서 저장한 뒤에도 현재 선택과 재검사 응답을 경고 바로 아래에서 함께 읽는다.
        column = if pending && !editor.can_edit()
        {
            column.child(choice).child(applied)
        }
        else
        {
            column.child(applied).child(choice)
        };
        if let Some(Err(error)) = response
        {
            let scope = if pending { "후보" } else { "적용 경로" };
            column = column.child(message(&format!("environment-path-response-{id}"),
                format!("{scope} 확인 필요 · {error}"), palette.caution));
        }
        if editor.can_edit() && self.can_close()
        {
            let choose = self.bound_command(format!("environment-choose-{id}"), "실행 파일 선택", 6 + index as isize, palette, cx,
                move |view, window, cx| view.choose_worker(worker, window, cx))
                .aria_label(format!("{title} 실행 파일 선택"));
            let mut buttons = div().flex().flex_wrap().gap_1().child(choose.track_focus(&editor.controls[index].focus));
            if selected.is_some()
            {
                let automatic = self.bound_command(format!("environment-default-{id}"), "자동 검색 사용", 7 + index as isize,
                    palette, cx, move |view, window, cx| view.change_worker(worker, None, window, cx))
                    .aria_label(format!("{title} 자동 검색 사용"));
                buttons = buttons.child(automatic.track_focus(&editor.controls[index + 1].focus));
            }
            column = column.child(buttons);
        }
        column
    }

    /// @brief 작은 창에서는 세로로 전환하고 상태와 검사 시각은 두 작업자가 공유한다.
    pub(in crate::environment) fn paths_panel(&self, palette: Palette, narrow: bool, cx: &mut Context<Self>) -> Div
    {
        let editor = &self.runtime;
        let blocked = narrow && editor.dirty() && !editor.can_edit();
        let mut body = div().w_full().min_w_0().flex().flex_col().gap_2()
            .when(blocked, |body| body.gap_1());
        let notice = editor.notice.message(editor.dirty());
        if let Some((text, failed)) = notice.filter(|_| editor.reminder().is_none())
        {
            let (role, color) = if failed
            {
                (Role::Alert, palette.caution)
            }
            else
            {
                (Role::Status, palette.ink)
            };
            body = body.child(div().id("environment-path-notice").accessibility_id("environment-path-notice")
                .role(role).aria_label(text.to_owned()).text_color(rgb(color))
                .when(failed, |alert| alert.border_l_2().border_color(rgb(color)).pl_2())
                .child(text.to_owned()));
        }
        if self.applied.changed
        {
            body = body.child(message("environment-path-changed",
                "자동 검색 경로 변경 · 적용 경로와 검사 대상을 다시 확인하십시오.".to_owned(), palette.caution));
        }
        if editor.dirty()
        {
            let state = candidate_state(self.probe.running, editor.response().map(|check| check.checked_at.as_str()),
                matches!(notice, Some((_, true))));
            body = body.child(message("environment-path-dirty", format!("미적용 경로 편집 · {state}"), palette.ink));
        }
        let mut order = [Worker::Cad, Worker::OpenEms];
        if blocked && let Some(saved) = &editor.saved
            && matches!(super::pending_worker(saved, &editor.draft, editor.last_worker), Some(Worker::OpenEms))
        {
            order.reverse();
        }
        let columns = div().w_full().flex().items_start().gap_2().when(narrow, |panel| panel.flex_col())
            .children(order.into_iter().map(|worker| self.path_column(worker, palette, cx)
                .when(narrow, |panel| panel.w_full().flex_none().gap_1().py_1())));
        body.child(columns)
            .child(message("environment-path-priority", "우선 순위 · 사용자 선택 · 환경 변수 · 설치 위치".to_owned(), palette.ink))
            .child(message("environment-path-config",
                "환경 변수 · TRACEWAVE_CAD_WORKER · TRACEWAVE_OPENEMS".to_owned(), palette.ink))
            .child(message("environment-path-scope",
                "저장한 경로는 새 작업에 적용합니다. 프로젝트 출처, 진행 중인 작업과 과거 결과는 그대로 둡니다.".to_owned(),
                palette.ink))
            .child(message("environment-path-verification", VERIFICATION.to_owned(), palette.ink))
    }

    /// @brief 미적용 경로가 있을 때 닫기 자리에 취소를 두고 검사를 통과한 선택에만 저장을 제공한다.
    pub(in crate::environment) fn paths_footer(&self, palette: Palette, cx: &mut Context<Self>) -> Div
    {
        let mut actions = div().flex().items_center().gap_1().flex_none();
        if self.section != Section::Paths
        {
            return actions.child(self.bound_command("environment-resume-paths".into(), "경로 변경 보기", 5, palette, cx,
                |view, window, cx| view.show_paths(window, cx)));
        }
        actions = actions.child(self.bound_command("environment-cancel-paths".into(), "경로 취소", 10, palette, cx,
            |view, window, cx| view.cancel_paths(window, cx)));
        if self.runtime.can_save()
        {
            let save = self.bound_command("environment-save-paths".into(), "경로 설정 저장", 11, palette, cx,
                |view, window, cx| view.save_worker_paths(window, cx));
            actions = actions.child(save.border_color(rgb(palette.highlight)));
        }
        actions
    }
}
