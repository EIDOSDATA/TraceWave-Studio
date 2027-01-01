//! @brief 현재 적용한 경로, 실제 버전 응답과 검사 시각을 읽기 전용으로 표시한다.

use super::{EnvironmentView, Section, layout::Palette};
use crate::recent_projects::display_path;
use crate::workspace::label;
use gpui::{Div, FontWeight, Role, div, prelude::*, relative, rgb};
use std::path::Path;
use tracewave_core::DesktopRuntimeCheck;

/// @brief 확인이 필요한 작업자만 나열하고 검사 전에는 실패 상태를 만들지 않는다.
fn response(check: Option<&DesktopRuntimeCheck>, failed: &str) -> String
{
    let Some(check) = check else
    {
        return "연결 검사 대기".to_owned();
    };
    let workers = match (check.cad.is_ok(), check.openems.is_ok())
    {
        (true, true) => return "두 작업자 응답 확인".to_owned(),
        (false, true) => "CAD",
        (true, false) => "openEMS",
        (false, false) => "CAD와 openEMS",
    };
    format!("{failed} · {workers}")
}

/// @brief 현재 적용 경로의 검사 결과만 표시한다.
pub(super) fn status(check: Option<&DesktopRuntimeCheck>) -> String
{
    let result = response(check, "확인이 필요한 구성 요소");
    format!("적용 경로 · {result}")
}

/// @brief 후보 검사는 사용자 설정에 반영되지 않았음을 함께 표시한다.
pub(super) fn candidate_status(check: Option<&DesktopRuntimeCheck>) -> String
{
    let result = response(check, "확인 필요");
    format!("미적용 후보 경로 · {result}")
}

/// @brief 이 PC에서 실행 파일의 응답을 확인하는 범위와 별도 검증 항목을 구분한다.
pub(super) const SCOPE: &str = "응답과 버전 확인 · FDTD 해석 미수행 · 물리 정확도 미평가 · 자동 설치 없음";

/// @brief 계측기 연결과 구분하고 현재 적용 경로의 응답에 맞는 다음 동작을 안내한다.
pub(super) fn guidance(changed: bool, checked: Option<&DesktopRuntimeCheck>) -> String
{
    let next = match checked
    {
        _ if changed => "자동 검색 경로가 바뀌었습니다. 적용 경로 검사를 다시 실행하세요.",
        None => "‘적용 경로 검사’를 실행하세요.",
        Some(row) if row.cad.is_err() || row.openems.is_err() =>
            "‘경로와 연결’에서 적용 경로를 확인하세요. 설계 편집과 저장 결과 조회는 계속할 수 있습니다.",
        Some(_) => "두 프로그램이 응답했습니다. 실제 설계 검증은 프로젝트에서 진행하세요.",
    };
    format!("이 PC에서 CAD와 openEMS 실행 파일의 경로와 응답을 확인합니다. 계측기는 필요 없습니다. {next}")
}

impl EnvironmentView
{
    /// @brief 진행 중인 대상은 요청 시점에 고정하고 응답 후에는 현재 탭의 대상을 표시한다.
    pub(super) fn status(&self) -> String
    {
        if let Some(scope) = self.probe.running
        {
            return format!("{} 중 · CAD와 openEMS", scope.caption());
        }
        if self.candidate()
        {
            return candidate_status(self.runtime.response());
        }
        if self.section == Section::Diagnosis
        {
            return "다음 검사 · 현재 적용 경로".to_owned();
        }
        status(self.applied.response(&self.paths))
    }

    /// @brief 실행 중인 본체와 Rust 코어의 버전은 작업자 검사 결과와 별도로 읽는다.
    pub(super) fn components(&self, palette: Palette, narrow: bool) -> Div
    {
        let checked = self.applied.response(&self.paths);
        let pending = checked.is_none_or(|row| row.cad.is_err() || row.openems.is_err());
        let note = guidance(self.applied.changed, checked);
        let (timestamp, color) = if self.applied.changed
        {
            ("자동 검색 경로 변경 · 적용 경로 검사 전".to_owned(), palette.caution)
        }
        else
        {
            let time = checked.map_or_else(|| "적용 경로 · 검사 전".to_owned(),
                |check| format!("적용 경로 · 마지막 검사 시각 {}", check.checked_at));
            (time, palette.ink)
        };
        let mut table = div().id("environment-table").accessibility_id("environment-table")
            .role(Role::Group).aria_label("구성 요소, 상태, 환경, 다음 동작")
            .w_full().flex().flex_col().border_1().border_color(rgb(palette.line));
        if !narrow
        {
            table = table.child(div().w_full().flex().gap_2().px_2().py_1()
                .bg(rgb(palette.header)).font_weight(FontWeight::SEMIBOLD)
                .child(div().w(relative(0.24)).child("구성 요소"))
                .child(div().w(relative(0.15)).child("상태"))
                .child(div().flex_1().child("환경"))
                .child(div().w(relative(0.26)).child("다음 동작")));
        }
        for (id, title, response, next, failed) in [
            ("gui", "GPUI 본창", Some(Ok(env!("CARGO_PKG_VERSION"))), "환경설정에서 표시 조정", ""),
            ("core", "Rust 코어", Some(Ok(DesktopRuntimeCheck::core_version())), "프로젝트 개정 확인", ""),
            ("cad", "OCCT CAD 작업자", checked.map(|row| row.cad.as_deref()), "진단 기록 확인",
                "경로와 연결에서 CAD 실행 파일과 OCCT 라이브러리를 확인하세요."),
            ("openems", "openEMS와 CSXCAD", checked.map(|row| row.openems.as_deref()), "진단 기록 확인",
                "경로와 연결에서 openEMS와 같은 배포본의 CSXCAD를 확인하세요."),
        ]
        {
            let (state, detail, action, color) = match response
            {
                None => ("검사 대기", "검사 후 표시합니다.", super::Scope::Active.caption(), palette.ink),
                Some(Err(error)) => ("확인 필요", error_summary(error), failed, palette.caution),
                Some(Ok(version)) => ("응답 확인", version, next, palette.success),
            };
            let heading = div().min_w_0().child(title).when(!narrow, |cell| cell.w(relative(0.24)));
            let state_cell = div().min_w_0().child(state).text_color(rgb(color))
                .when(!narrow, |cell| cell.w(relative(0.15)));
            let row = div().id(id).accessibility_id(format!("environment-{id}")).role(Role::Group)
                .aria_label(format!("{title} · {state}")).w_full().flex().border_t_1().border_color(rgb(palette.line))
                .px_2().py_2().gap_2()
                .when(!narrow, |row| row.child(heading).child(state_cell))
                .when(narrow, |row| row.flex_col().gap_1().child(div().flex().flex_wrap().gap_2()
                    .font_weight(FontWeight::SEMIBOLD).child(title).child(div().text_color(rgb(color)).child(state))))
                .child(label(format!("environment-{id}-detail"), detail.to_owned()).text_color(rgb(palette.ink))
                    .min_w_0().when(!narrow, |cell| cell.flex_1()))
                .child(label(format!("environment-{id}-action"), action.to_owned()).text_color(rgb(palette.ink))
                    .min_w_0().when(!narrow, |cell| cell.w(relative(0.26))));
            table = table.child(row);
        }
        let highlight = if pending
        {
            palette.caution
        }
        else
        {
            palette.success
        };
        div().w_full().flex().flex_col().gap_2()
            .child(label("environment-active-time", timestamp).text_color(rgb(color)))
            .child(table)
            .child(div().px_3().py_2().bg(rgb(palette.header))
                .border_l_2().border_color(rgb(highlight))
                .child(label("environment-guidance", note).text_color(rgb(highlight))))
            .child(active_path("cad", "CAD 적용 경로", self.paths.cad.as_deref(), palette))
            .child(active_path("openems", "openEMS 적용 경로", self.paths.openems.as_deref(), palette))
            .child(label("environment-scope", SCOPE.to_owned()).text_color(rgb(palette.ink)))
    }
}

/// @brief 원본 응답은 진단 기록에 보관하고 표에서는 중복된 파일 없음 안내만 줄인다.
pub(super) fn error_summary(message: &str) -> &str
{
    const MISSING_FILE: &str = "실행 파일을 찾을 수 없습니다.";
    if message.starts_with(MISSING_FILE) && message.ends_with("(os error 2)")
    {
        return MISSING_FILE;
    }
    message
}

/// @brief 시각적 줄바꿈 지점과 접근성 트리에서 제공하는 실제 경로를 구분한다.
fn active_path(id: &'static str, title: &'static str, path: Option<&Path>, palette: Palette) -> Div
{
    let key = format!("environment-active-path-{id}");
    let value = path.map_or_else(|| "경로 미구성".to_owned(), display_path);
    let visible = value.replace('\\', "\\\u{200b}").replace('/', "/\u{200b}");
    div().w_full().min_w_0().flex().flex_col().gap_1()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().id(key.clone()).accessibility_id(key).role(Role::Label)
            .aria_value(format!("{title} · {value}")).px_2().py_1().bg(rgb(palette.header)).child(visible))
}
