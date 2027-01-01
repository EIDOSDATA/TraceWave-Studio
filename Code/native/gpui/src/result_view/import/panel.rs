//! @brief 파일, 포트 대응, 시료·교정과 가져오기 검토를 같은 작업대에서 연결한다.

use super::grid::Area;
use super::navigation::invoke;
use super::preview::review_issues;
use super::{FileChoice, FocusTarget, ImportFormat, ImportView, Project, ReviewState, Tab, Workspace,
    choose_file, control, open_csv_editor, register, section_title, status};
use crate::result_view::{Scope, measurement::editor::begin_import};
use crate::workspace::named_control;
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px, rgb};

impl ImportView
{
    /// @brief 편집 중에는 이전 검토의 등록·취소 단추를 숨긴다.
    pub(in crate::result_view) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let state = self.state(project);
        let mut panel = div().id(self.visit.id()).w_full().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c))
            .child(status("import-source-preservation", "등록할 때 원문과 변환 조건을 함께 보존합니다.".to_owned()))
            .child(self.steps(state, cx))
            .child(status("import-review-state", state.label().to_owned()).text_color(rgb(0x1157b3)));
        if let Some((editor, draft)) = self.port_editor.as_ref().zip(self.draft.as_ref())
        {
            return panel.child(editor.render(draft, self.visit, cx));
        }
        if let Some((editor, file)) = self.csv_editor.as_ref().zip(self.csv_file.as_ref())
        {
            return panel.child(csv_file(file)).child(editor.render(self.visit, cx));
        }
        panel = panel.child(self.choices(state != ReviewState::Pending, cx))
            .when_some(self.notice.as_ref(), |panel, (message, failed)|
            {
                let (role, color) = if *failed
                {
                    (Role::Alert, 0xffefed)
                }
                else
                {
                    (Role::Status, 0xe8f3fe)
                };
                panel.child(div().id("touchstone-notice").accessibility_id("touchstone-notice")
                    .role(role).aria_label(message.clone())
                    .p_2().bg(rgb(color)).child(message.clone()))
            });
        if let Some(rejected) = &self.rejected
        {
            panel = panel.children(review_issues(rejected));
        }
        if let Some(draft) = &self.draft
        {
            let (description, digest) = draft.description();
            panel = panel.child(status("touchstone-file-info", description))
                .child(digest_label("touchstone-source-hash", digest));
            if draft.review["can_apply"] == true
            {
                let revision = draft.review["revision_id"].as_str().unwrap_or("미정");
                let reviewed = match state
                {
                    ReviewState::Ready => "검토 완료",
                    ReviewState::Conflict => "이전 검토 · 다시 선택 필요",
                    _ => "이전 검토 · 등록 보류",
                };
                panel = panel.child(status("touchstone-review", format!("{reviewed} · 입력 개정 {revision}")));
                if matches!(draft.format, ImportFormat::Touchstone)
                {
                    panel = panel.child(draft.touchstone_format());
                }
                if let ImportFormat::Csv(columns) = &draft.format
                {
                    panel = panel.child(draft.mapping(columns, &self.mappings, cx));
                }
                panel = panel
                    .child(Area::Ports.track(self, draft.command, section("import-review-ports", "포트와 기준면")
                        .child(draft.conditions(Some(cx))), cx))
                    .child(draft.port_summary())
                    .when(matches!(state, ReviewState::Ready | ReviewState::Stale), |panel| panel.child(
                        self.ports_focus.track(self.visit.invoke(control("import-ports-edit", "급전과 기준면 대응", 47), cx, super::ports::open))))
                    .child(draft.channel_controls(&self.channel_focus, self.visit, cx))
                    .child(Area::Samples.track(self, draft.command, section("import-review-samples", "가져오기 검토")
                        .child(draft.samples(self, cx)), cx));
            }
            else if self.rejected.is_none()
            {
                panel = panel.children(review_issues(&draft.review));
            }
        }
        else if let Some(file) = &self.csv_file
        {
            panel = panel.child(csv_file(file))
                .child(status("csv-await-columns", "열 대응을 직접 입력하거나 JSON 또는 교환 조건 파일을 선택하세요.".to_owned()));
        }
        panel.child(self.actions(state, cx))
    }

    /// @brief 가능한 단계는 해당 파일 조작이나 검토 표로 이동하며, 기록 입력은 명시적으로 시작한다.
    fn steps(&self, state: ReviewState, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let inspected = self.draft.as_ref().is_some_and(|draft| draft.review["can_apply"] == true);
        let active = match state
        {
            ReviewState::Editing | ReviewState::Mapping => 1,
            ReviewState::Ready | ReviewState::Registered | ReviewState::Stale => 3,
            _ => 0,
        };
        let entries = [
            ("import-step-file", "파일과 형식", true),
            ("import-step-ports", "열과 포트 대응", self.csv_file.is_some() || inspected),
            ("import-step-record", "시료와 교정", state == ReviewState::Ready),
            ("import-step-review", "가져오기 검토", inspected),
        ];
        div().id("import-steps").accessibility_id("import-steps").role(Role::Group).aria_label("측정 자료 가져오기 단계")
            .flex().flex_wrap().border_b_1().border_color(rgb(0xd5deea))
            .children(entries.into_iter().enumerate().map(|(index, (id, title, allowed))|
            {
                let step = div().id(id).accessibility_id(id)
                    .px_2().py_1().border_b_2().border_color(rgb(0xffffff))
                    .when(active == index, |step| step.border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
                    .child(title);
                if !allowed || matches!(state, ReviewState::Pending | ReviewState::Editing)
                {
                    return step.role(Role::Label).aria_value(title).text_color(rgb(0x566b82));
                }
                let step = step.role(Role::Button).aria_label(title).tab_index(36 + index as isize)
                    .cursor_pointer().focus(|style| style.bg(rgb(0xe7f1ff)))
                    .hover(|style| style.bg(rgb(0xf0f5fc)));
                if index == 2
                {
                    return self.visit.invoke(step, cx, begin_import);
                }
                self.visit.command(step, cx, move |view, _|
                {
                    let import = &view.import;
                    match index
                    {
                        0 => Some(import.origin_focus()),
                        1 if import.csv_file.is_some() => Some(import.mapping_edit_focus.handle()),
                        1 => Some(import.conditions_focus.handle()),
                        _ => Some(import.review_focus.handle()),
                    }
                })
            }))
    }

    /// @brief 선택한 CSV가 있을 때만 대응 파일과 직접 입력을 제공한다.
    fn choices(&self, idle: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().id("import-file-choices").accessibility_id("import-file-choices").role(Role::Group).aria_label("파일과 형식")
            .flex().flex_wrap().gap_2()
            .child(file_control(cx, FileChoice::Touchstone, "touchstone-file", "Touchstone 파일 선택", 40, &self.file_focus, idle))
            .child(file_control(cx, FileChoice::Csv, "csv-file-select", "CSV 파일 선택", 41, &self.csv_focus, idle))
            .when(self.csv_file.is_some(), |row|
            {
                row.child(file_control(cx, FileChoice::Columns, "csv-columns-select", "CSV 열 대응 선택", 42, &self.mapping_focus, idle))
                    .when(idle, |row| row.child(self.mapping_edit_focus.track(self.visit.invoke(
                        control("csv-columns-edit", "CSV 열 대응 직접 입력", 43), cx, open_csv_editor))))
            })
            .child(file_control(cx, FileChoice::Hdf5, "hdf5-file-select", "정규 HDF5 파일 선택", 44, &self.hdf5_focus, idle))
    }

    /// @brief 검토 복원과 등록은 별도 조작이며 등록 뒤에는 실제 등록한 자료를 연다.
    fn actions(&self, state: ReviewState, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_wrap().gap_2()
            .when(matches!(state, ReviewState::Retained | ReviewState::Stale), |row|
            {
                let label = if state == ReviewState::Retained
                {
                    "이전 검토 복원"
                }
                else
                {
                    "현재 개정에서 다시 검토"
                };
                row.child(self.apply_focus.track(self.visit.command(control("import-review-recover", label, 53), cx, |view, project|
                {
                    view.import.recover(project);
                    view.import.entry_handle()
                })))
            })
            .when(state == ReviewState::Ready, |row|
            {
                let title = self.draft.as_ref().map_or_else(|| "검토한 자료 등록".to_owned(), |draft|
                {
                    format!("{} {}포트 등록", draft.format.label(), draft.port_count())
                });
                row.child(self.apply_focus.track(self.visit.invoke(named_control("touchstone-apply", title, 53)
                    .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)), cx, register)))
                    .child(self.measurement_focus.track(self.visit.invoke(
                        control("measurement-import-record", "시료·교정 기록과 함께 등록", 54), cx, begin_import)))
            })
            .when(state != ReviewState::Pending && self.has_draft(), |row|
            {
                row.child(self.reset_focus.track(self.visit.command(control("touchstone-reset", "검토 취소", 55), cx, |view, _|
                {
                    let import = &mut view.import;
                    if import.pending.is_some() || import.csv_editor.is_some() || import.port_editor.is_some()
                    {
                        return None;
                    }
                    let focus = import.origin_focus();
                    import.draft = None;
                    import.csv_file = None;
                    import.rejected = None;
                    import.notice = None;
                    Some(focus)
                })))
            })
            .when(state == ReviewState::Registered, |row|
            {
                row.child(self.open_focus.track(self.visit.command(control("touchstone-open-result", "등록한 결과 열기", 56), cx, |view, project|
                {
                    let source = view.import.registered.clone()?;
                    view.tab = Tab::Network;
                    view.open_scope(project, Scope::Current);
                    view.select(project, source);
                    view.chart_handle()
                })))
            })
    }
}

/// @brief 아래 단계를 선택할 때 긴 표도 제목부터 찾을 수 있게 한다.
fn section(id: &'static str, title: &'static str) -> Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Group).aria_label(title)
        .min_w_0().w_full().flex().flex_col().gap_1().border_l_2().border_color(rgb(0xd5deea)).pl_2()
        .focus(|style| style.border_color(rgb(0x1464ce))).child(section_title(title))
}

/// @brief 표시용 해시는 줄바꿈하되 접근성 값에는 공백 없이 원문 해시를 남긴다.
fn digest_label(id: &'static str, digest: &str) -> Stateful<Div>
{
    let pieces = digest.as_bytes().chunks(16).map(|chunk| String::from_utf8_lossy(chunk).into_owned()).collect::<Vec<_>>();
    status(id, format!("원문 SHA-256 {}", pieces.join(" "))).aria_value(format!("원문 SHA-256 {digest}")).text_size(px(12.))
}

/// @brief 직접 입력과 대응 파일 선택 양쪽에서 같은 원문을 보여 준다.
fn csv_file(file: &tracewave_core::SelectedNetworkFile) -> Div
{
    let (bytes, digest) = file.source();
    div().min_w_0().flex().flex_col().gap_1()
        .child(status("csv-source-file", format!("{} · {bytes}바이트", file.name())))
        .child(digest_label("csv-source-sha256", digest))
}

/// @brief 별도 원본 대화상자가 열린 동안 다른 선택을 시작하지 않는다.
fn file_control(
    cx: &mut Context<Workspace>, choice: FileChoice, id: &'static str, label: &'static str, index: isize,
    focus: &FocusTarget, active: bool,
) -> Div
{
    let button = control(id, label, index);
    if !active
    {
        return div().child(button.opacity(0.55).tab_stop(false));
    }
    focus.track(invoke(button, cx, move |workspace, _, cx| choose_file(workspace, choice, cx)))
}
