//! @brief 데스크톱 구성, 작업자 경로와 마지막 실제 연결 검사 응답을 표시한다.

use gpui::{Context, Div, FocusHandle, Role, SharedString, Window, div, prelude::*, px, rgb};
use tracewave_core::{DesktopRuntimeCheck, DesktopRuntimePaths};

use crate::workspace::{control, label, section_title};

#[derive(Clone, Copy, PartialEq)]
enum Section
{
    Components,
    Paths,
    Diagnosis,
}

pub(super) struct EnvironmentView
{
    paths: DesktopRuntimePaths,
    latest: Option<DesktopRuntimeCheck>,
    checking: bool,
    section: Section,
    check_focus: FocusHandle,
}

impl EnvironmentView
{
    /// @brief 프로젝트를 열기 전에도 같은 실행 환경을 확인할 수 있다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self
    {
        let check_focus = cx.focus_handle().tab_index(1).tab_stop(true);
        check_focus.focus(window, cx);
        Self {paths:DesktopRuntimePaths::read(), latest:None, checking:false, section:Section::Components, check_focus}
    }

    /// @brief 파일 확인과 제한 시간이 있는 작업자 호출을 배경에서 실행한다.
    fn check(&mut self, cx: &mut Context<Self>)
    {
        if self.checking
        {
            return;
        }
        self.checking = true;
        cx.spawn(async move |entity, cx| {
            let (paths, checked) = cx.background_executor().spawn(async {
                let paths = DesktopRuntimePaths::read();
                let checked = paths.check();
                (paths, checked)
            }).await;
            let _ = entity.update(cx, |view, cx| {
                view.paths = paths;
                view.latest = Some(checked);
                view.checking = false;
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn components(&self) -> Div
    {
        let checked = self.latest.as_ref();
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("구성 요소"))
            .child(component("gui", "GPUI 본창", Some(Ok(env!("CARGO_PKG_VERSION"))), "본창과 분리 창의 입력을 확인하십시오."))
            .child(component("core", "Rust 기록자", Some(Ok(DesktopRuntimeCheck::core_version())), "저장 개정과 결과는 프로젝트에서 확인하십시오."))
            .child(component("cad", "OCCT CAD 작업자", checked.map(|row| row.cad.as_deref()),
                "설치된 작업자와 OCCT 라이브러리 경로를 확인하십시오."))
            .child(component("openems", "openEMS / CSXCAD", checked.map(|row| row.openems.as_deref()),
                "설치된 openEMS와 같은 배포본의 CSXCAD 라이브러리를 확인하십시오."))
    }

    fn paths(&self) -> Div
    {
        let cad = self.paths.cad.as_deref().map(crate::recent_projects::display_path);
        let solver = self.paths.openems.as_deref().map(crate::recent_projects::display_path);
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("경로와 연결"))
            .child(label("environment-path-cad", format!("OCCT CAD 작업자  {}", cad.as_deref().unwrap_or("경로 미구성"))))
            .child(label("environment-path-openems", format!("openEMS  {}", solver.as_deref().unwrap_or("경로 미구성"))))
            .child(label("environment-path-config", "명시 설정  TRACEWAVE_CAD_WORKER · TRACEWAVE_OPENEMS".to_owned()))
            .child(label("environment-path-install", "기본 검색  본체와 같은 폴더 · 설치 루트의 cad 및 openems 폴더".to_owned()))
    }

    fn diagnosis(&self) -> Div
    {
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("이 창의 마지막 검사"))
            .when_some(self.latest.as_ref(), |rows, checked| rows
                .child(label("environment-checked-at", format!("검사 시간  {}", checked.checked_at)))
                .child(component("cad", "OCCT CAD 작업자", Some(checked.cad.as_deref()), "CAD 실행 파일과 OCCT 라이브러리 경로를 확인하십시오."))
                .child(component("openems", "openEMS / CSXCAD", Some(checked.openems.as_deref()),
                    "openEMS 실행 파일과 CSXCAD 라이브러리 경로를 확인하십시오.")))
            .when(self.latest.is_none(), |rows| rows.child(label("environment-no-check", "연결 검사를 실행하십시오.".to_owned())))
    }

    fn tabs(&self, cx: &mut Context<Self>) -> impl IntoElement
    {
        let mut tabs = div().id("environment-sections").role(Role::TabList).aria_label("환경 진단 보기")
            .flex().flex_wrap().gap_2();
        for (index, (section, title, id)) in [
            (Section::Components, "구성 요소", "environment-components"),
            (Section::Paths, "경로와 연결", "environment-paths"),
            (Section::Diagnosis, "진단 기록", "environment-diagnosis"),
        ].into_iter().enumerate()
        {
            tabs = tabs.child(control(id, title, 2 + index as isize).role(Role::Tab).aria_selected(self.section == section)
                .when(self.section == section, |tab| tab.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.section = section;
                    cx.notify();
                })));
        }
        tabs
    }
}

impl Render for EnvironmentView
{
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement
    {
        crate::preferences::scale(window,cx);
        let status = if self.checking
        {
            "연결 검사 중"
        }
        else if let Some(checked) = &self.latest
        {
            if checked.cad.is_ok() && checked.openems.is_ok()
            {
                "연결 검사 완료 · 두 작업자 응답 확인"
            }
            else
            {
                "연결 검사 완료 · 확인이 필요한 구성 요소가 있습니다."
            }
        }
        else
        {
            "연결 검사 대기"
        };
        super::panel()
            .child(super::heading("environment-title", "환경 / 진단".into()))
            .child(div().flex().items_center().flex_wrap().gap_3()
                .child(control("environment-check", "연결 검사", 1).track_focus(&self.check_focus)
                    .when(self.checking, |button| button.aria_label("연결 검사 진행 중"))
                    .on_click(cx.listener(|view, _, _, cx| view.check(cx))))
                .child(div().id("environment-status").accessibility_id("environment-status").role(Role::Status)
                    .aria_label(status).child(status)))
            .child(self.tabs(cx))
            .child(div().id("environment-body").flex_1().min_h_0().w_full().overflow_y_scroll().child(match self.section
            {
                Section::Components => self.components(),
                Section::Paths => self.paths(),
                Section::Diagnosis => self.diagnosis(),
            }))
            .child(control("environment-close", "환경 진단 닫기", 5).on_click(|_, window, _| window.remove_window()))
    }
}

/// @brief 구성 요소의 상태, 확인값과 필요한 조치를 접근성 트리와 화면에 표시한다.
fn component(id: &'static str, title: &'static str, checked: Option<Result<&str,&String>>, action: &'static str) -> impl IntoElement
{
    let (state, version, failed) = match checked
    {
        Some(Ok(version)) => ("응답 확인", version, false),
        Some(Err(detail)) => ("확인 필요", detail.as_str(), true),
        None => ("검사 대기", "연결 검사에서 읽습니다.", false),
    };
    let summary: SharedString = format!("{title} · {state}").into();
    div().id(id).accessibility_id(format!("environment-{id}")).role(Role::Group).aria_label(summary.clone())
        .flex().flex_col().gap_1().p_2().rounded(px(5.))
        .border_1().border_color(rgb(if failed {0xc18c34} else {0xd0d8e3})).bg(rgb(0xf8fafc))
        .child(summary)
        .child(label(format!("environment-{id}-detail"),version.to_owned()))
        .when(failed, |row| row.child(label(format!("environment-{id}-action"),action.to_owned())))
}
