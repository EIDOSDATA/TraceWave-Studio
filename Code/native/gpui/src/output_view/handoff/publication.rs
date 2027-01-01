//! @brief 보존 ZIP의 출처·검토 해시와 실제 바이트의 무결성 대조를 구분한다.

use super::*;
use std::path::Path;
use tracewave_core::PreparedPackageCopy;

impl OutputView
{
    /// @brief 같은 이름으로 발행한 여러 ZIP을 짧은 식별자와 접근성 전체 이름으로 구별한다.
    pub(super) fn render_package_history(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let mut list = div().flex().flex_col().gap_1()
            .child(section_title("인계 발행 기록").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .when(rows(&form.history["items"]).is_empty(), |list|
                list.child(label("handoff-history-empty", "보존한 ZIP이 없습니다.".to_owned())));
        for (index, item) in rows(&form.history["items"]).iter().enumerate()
        {
            let chosen = item == &form.published;
            let name = text_value(&item["file_name"]);
            let id = text_value(&item["package_id"]);
            let short = id.split('-').next().unwrap_or(id);
            let selected = if chosen
            {
                " · 선택됨"
            }
            else
            {
                ""
            };
            let button = choice(format!("handoff-history-{index}"), format!("{name} · {short}"), chosen, 75 + index as isize)
                .aria_label(format!("{name} · 발행 {id}{selected}"));
            let item = item.clone();
            let action = command(button, cx, move |view, _, _|
            {
                let form = &mut view.handoff;
                form.ready()?;
                if !rows(&form.history["items"]).contains(&item)
                {
                    return Err(Error::Conflict("현재 형식의 발행 목록에서 다시 선택하십시오."));
                }
                if form.published != item
                {
                    form.open_publication(item.clone());
                }
                Ok(Some(form.focus.publication.handle()))
            });
            list = list.child(form.buttons.history[index].track_in_panel(action, &self.panels.left));
        }
        list
    }

    /// @brief 외부 파일을 만들지 않는 검증을 제공하고 저장 시에는 원문을 다시 읽는다.
    pub(super) fn render_published_package(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let form = &self.handoff;
        let item = &form.published;
        let checked = form.verified.as_ref().filter(|result| result.matches(item));
        let title = format!("발행 파일 · {}", text_value(&item["file_name"]));
        let file = group("handoff-publication", title.clone())
            .when(checked.is_none(), |panel| panel
                .child(label("handoff-published-size",
                    format!("{} · {}바이트", text_value(&item["file_name"]), item["artifact"]["bytes"])))
                .child(label("handoff-published-hash", format!("SHA-256 {}", text_value(&item["artifact"]["sha256"])))))
            .when(checked.is_some(), |panel| panel.child(section_title(title).text_sm()))
            .when(form.check_failed, |panel| panel.child(label("handoff-check-failed",
                "사본 저장을 보류했습니다. 원래 발행 파일을 복구한 뒤 보존 ZIP을 다시 대조하십시오.".to_owned())))
            .when(checked.is_none() && form.checking.is_none() && !form.check_failed, |panel| panel.child(label("handoff-unverified",
                "발행 기록만 조회했습니다. 보존 ZIP과 대조할 수 있습니다.".to_owned())))
            .when(form.checking.is_some(), |panel| panel.child(label("handoff-checking",
                "보존 ZIP의 파일 목록과 전달 범위를 대조하고 있습니다.".to_owned()).role(Role::Status)))
            .when(form.ready().is_ok() && form.checking.is_none(), |panel| panel.child(div().flex().flex_wrap().gap_1()
                .child(form.buttons.verify.track(verification::button(item.clone(), cx)))
                .when(!form.check_failed, |row| row.child(form.buttons.save.track(save_button(item.clone(), cx))))
                .child(form.buttons.back.track(return_button(item.clone(), cx)))))
            .when(form.checking.is_some(), |panel| panel.child(form.buttons.back.track(return_button(item.clone(), cx))));
        div().id(format!("handoff-package-{}", form.publication_visit))
            .min_w_0().flex().flex_col().gap_1().child(form.focus.publication.track(file))
            .when_some(checked, |panel, result|
            {
                let verified = group("handoff-verified", "보존 ZIP의 길이와 SHA-256 일치".to_owned())
                    .child(section_title("보존 ZIP의 길이와 SHA-256 일치").text_sm())
                    .child(label("handoff-verified-id", format!("발행 {}", text_value(&item["package_id"]))))
                    .child(label("handoff-verified-size", format!("{}바이트", item["artifact"]["bytes"])))
                    .child(label("handoff-verified-hash", format!("SHA-256 {}", text_value(&item["artifact"]["sha256"]))));
                panel.child(form.focus.verified.track_section(verified)).child(result.render().bg(rgb(0xf2f7fc)).p_2())
            })
    }
}

impl HandoffView
{
    /// @brief 과거 발행의 원본은 현재 고정한 스냅샷이나 편집 개정과 다를 수 있다.
    pub(super) fn publication_origin(&self) -> Div
    {
        let item = &self.published;
        let profile = text_value(&item["profile"]);
        let revision = text_value(&item["revision_id"]);
        div().min_w_0().flex().flex_col().gap_1()
            .child(section_title("선택한 발행의 출처").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .child(label("handoff-published-id", format!("발행 {}", text_value(&item["package_id"]))))
            .child(label("handoff-published-profile", format!("형식 {profile}")))
            .child(label("handoff-published-revision", format!("발행 개정 {revision}")))
            .when_some(item["snapshot_id"].as_str(), |panel, id|
                panel.child(label("handoff-published-snapshot", format!("발행 원본 {id}"))))
            .child(label("handoff-published-review", format!("검토 SHA-256 {}", text_value(&item["review_hash"]))))
    }

    /// @brief 재검증이 실패하면 이전 성공 표시를 남기지 않는다.
    pub(super) fn verify_copy(&mut self, project: &Project, expected: &Value) -> Result<PreparedPackageCopy>
    {
        self.ready()?;
        if self.checking.is_some() || expected != &self.published
        {
            return Err(Error::Conflict("선택한 발행이 변경됐습니다. 출처를 확인하십시오."));
        }
        let prior = self.verified.take();
        self.notice = None;
        let history = project.desktop_package_list(self.kind);
        let (id, digest) = publication(&history, expected)?;
        let copy = project.desktop_package_copy(self.kind, id, digest)?;
        self.verified = prior.filter(|result| result.matches(expected));
        Ok(copy)
    }
}

/// @brief 화면이 기억하는 개정·스냅샷·형식·크기와 해시가 모두 현재 등록 기록과 같아야 한다.
pub(super) fn publication<'a>(history: &Value, expected: &'a Value) -> Result<(Uuid, &'a str)>
{
    if expected["profile"] != history["profile"] || expected["project_id"] != history["project_id"]
        || !rows(&history["items"]).contains(expected)
    {
        return Err(Error::Integrity("선택한 ZIP의 발행 출처와 현재 보존 기록이 다릅니다."));
    }
    let id = uuid(&expected["package_id"])?;
    let sha = expected["artifact"]["sha256"].as_str().filter(|value| digest(value))
        .ok_or(Error::Integrity("보존 ZIP의 SHA-256이 올바르지 않습니다."))?;
    Ok((id, sha))
}

/// @brief 검토가 열려 있으면 이전 페이지와 읽기 방식을 그대로 복구한다.
fn return_button(package: Value, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    command(control("handoff-return", "인계 검토로 돌아가기", 118), cx, move |view, _, _|
    {
        let form = &mut view.handoff;
        form.ready()?;
        if view.mode != Mode::Handoff || form.published != package
        {
            return Err(Error::Conflict("발행 기록을 다시 선택하십시오."));
        }
        form.leave_history();
        let focus = if form.review.is_some() && form.show_report
        {
            &form.focus.report
        }
        else if form.review.is_some()
        {
            &form.focus.files
        }
        else if form.kind == Kind::Handoff && view.snapshot.is_some()
        {
            &form.focus.evidence
        }
        else
        {
            &form.focus.draft
        };
        Ok(Some(focus.handle()))
    })
}

/// @brief 키보드, 화면 읽기 프로그램과 포인터를 같은 경로 선택기에 연결한다.
fn save_button(package: Value, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let start = Rc::new(cx.listener(move |workspace, _: &(), _, cx|
    {
        begin_copy(workspace, &package, cx);
    }));
    let click = start.clone();
    control("handoff-save", "검증 사본 저장", 117)
        .on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| start(&(), window, cx))
}

/// @brief 확인한 한 스트림의 바이트만 새 경로에 저장하고 취소나 실패 시 이력을 유지한다.
fn begin_copy(workspace: &mut Workspace, package: &Value, cx: &mut Context<Workspace>)
{
    let pending = workspace.edit_output(|view, project|
    {
        if view.mode != Mode::Handoff
        {
            return None;
        }
        let form = &mut view.handoff;
        if form.check_failed || form.checking.is_some() || form.ready().is_err() || &form.published != package
        {
            return None;
        }
        match form.verify_copy(project, package)
        {
            Ok(copy) =>
            {
                let request = Uuid::new_v4();
                form.saving = Some(request);
                view.error = None;
                Some((request, copy))
            }
            Err(error) =>
            {
                form.check_failed = true;
                view.error = Some(error.to_string());
                None
            }
        }
    }).flatten();
    let Some((request, copy)) = pending else
    {
        cx.notify();
        return;
    };
    let package = package.clone();
    let chooser = cx.prompt_for_new_path(Path::new(""), Some(copy.file_name()));
    cx.spawn(async move |entity, cx|
    {
        let status = match chooser.await
        {
            Ok(Ok(Some(path))) => cx.background_executor().spawn(async move
            {
                match copy.save_to(&path)
                {
                    Ok(()) => (format!("검증 사본을 저장했습니다. {}", path.display()), false),
                    Err(error) => (error.to_string(), true),
                }
            }).await,
            Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"), true),
            _ => ("사본 저장을 취소했습니다.".to_owned(), false),
        };
        let _ = entity.update(cx, |workspace, cx|
        {
            workspace.edit_output(|view, _|
            {
                if view.handoff.saving == Some(request)
                {
                    view.handoff.saving = None;
                    if view.handoff.published == package
                    {
                        view.handoff.notice = Some(status);
                    }
                }
            });
            cx.notify();
        });
    }).detach();
    cx.notify();
}
