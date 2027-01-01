//! @brief 왼쪽 봉인 원본과 이력, 오른쪽 출력 기준 및 가운데 인계 검토를 공용 작업대에 배치한다.

use super::*;
use buttons::OptionButton;
use crate::result_view::table_with_spans;

impl OutputView
{
    /// @brief 좁은 창의 배치와 스크롤은 출력 작업대가 다른 출력 모드와 같은 기준으로 처리한다.
    pub(in crate::output_view) fn render_handoff(
        &self, project: &Project, side: Option<&ScrollHandle>, error: Option<Stateful<Div>>, cx: &mut Context<Workspace>,
    ) -> (Div, Div, Div)
    {
        let form = &self.handoff;
        let left = div().min_w_0().flex().flex_col().gap_2()
            .when(form.kind == Kind::Handoff && form.request.is_none() && form.published.is_null(), |left| left.child(self.sources(project, cx)))
            .child(self.render_package_history(cx));
        let options = self.render_handoff_options(project, side, cx);
        let center = div().min_w_0().flex().flex_col().gap_2()
            .when_some(form.notice.clone(), |center, (message, failed)|
            {
                if failed
                {
                    center.child(alert("handoff-notice", message))
                }
                else
                {
                    center.child(div().id("handoff-notice").accessibility_id("handoff-notice").role(Role::Status)
                        .aria_label(message.clone()).child(message))
                }
            });
        if !form.published.is_null()
        {
            return (left, options, center.children(error).child(section_title("보존한 인계 ZIP")).child(self.render_published_package(cx)));
        }
        let title = group("handoff-draft", "보고서와 인계".to_owned()).child(section_title("보고서와 인계"));
        // 공유 확인에 실패해도 원인과 재검토 단추를 한 화면에서 읽는다.
        let actions = div().min_w_0().flex().flex_col().gap_2()
            .children(error).child(self.package_actions(cx));
        let center = center.child(form.focus.draft.track_section(title))
            .when(form.kind == Kind::Handoff && self.snapshot.is_some(), |center| center.child(summary(form)))
            .child(form.buttons.review.track_trailing_preview(actions))
            .when(form.kind == Kind::Handoff, |center| center.child(self.render_handoff_evidence(cx)))
            .when_some(form.review.as_ref(), |center, review| center.child(self.render_package_review(review, cx)));
        (left, options, center)
    }

    /// @brief 외부 저장과 발행은 명시적으로 요청할 때만 실행한다.
    fn package_actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let kind = form.kind;
        let shown = form.kind == Kind::Archive || self.snapshot.is_some();
        let ready = form.ready().is_ok();
        div().flex().flex_wrap().gap_1()
            .when(shown && ready, |row|
            {
                let button = control("handoff-review", "인계 파일 목록 검토", 184);
                row.child(command(button.track_focus(&form.buttons.review.handle()), cx, move |view, project, _|
                {
                    view.require_draft(kind)?;
                    view.handoff.buttons.review.reveal_after_layout(&view.handoff.buttons.page);
                    view.review_package(project)?;
                    Ok(Some(view.handoff.focus.files.handle()))
                }))
            })
            .when(ready && form.review.as_ref().is_some_and(|review| !review.submitted), |row|
            {
                row.child(form.buttons.build.track(build_button(form, control("handoff-build", "검토한 ZIP 발행", 185), cx)))
            })
            .when(form.request.is_some(), |row|
            {
                row.child(form.buttons.build.track(build_button(form, control("handoff-retry", "원래 발행 요청 다시 확인", 185), cx)))
            })
    }

    /// @brief 편집 복원과 봉인 원본의 기준 개정을 구분하고 공유 확인은 선택 변경 시 해제한다.
    fn render_handoff_options(&self, project: &Project, side: Option<&ScrollHandle>, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let kind_button = |key: OptionButton, id, title, kind, cx: &mut Context<Workspace>|
        {
            let button = tab(id, title, key.order(), form.kind == kind);
            form.buttons.option(key, side, command(button, cx, move |view, project, _|
            {
                view.switch_package_kind(kind, project)?;
                view.handoff.buttons.changed(key);
                Ok(None)
            }))
        };
        let mut options = div().min_w_0().flex().flex_col().gap_2()
            .child(section_title("출력 기준").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .child(label("handoff-project", format!("프로젝트 {}", project.id())))
            .child(kind_button(OptionButton::Handoff, "handoff-kind", "읽기 전용 보고서와 인계", Kind::Handoff, cx))
            .child(kind_button(OptionButton::Archive, "handoff-archive-kind", "편집 복원용 프로젝트 묶음", Kind::Archive, cx));
        if !form.published.is_null()
        {
            return options.child(form.publication_origin());
        }
        let kind = form.kind;
        if form.kind == Kind::Handoff
        {
            options = options.child(label("handoff-scope",
                format!("선택 원문 {}건 · 제작 및 실측 검증 미확립", form.selected.len())));
            if let Some(source) = &self.snapshot
            {
                options = options
                    .child(label("handoff-source-revision", format!("봉인 입력 개정 {}", text_value(&source["revision_id"]))))
                    .child(label("handoff-source", format!("고정 원본 {}", text_value(&source["snapshot_id"]))))
                    .child(label("handoff-source-hash", format!("내용 SHA-256 {}", text_value(&source["content_hash"]))));
            }
        }
        else
        {
            options = options.child(label("handoff-head", format!("현재 개정 {}", project.head())))
                .child(label("handoff-saved", format!("저장 개정 {}", project.saved_revision())))
                .when(form.ready().is_ok(), |options|
                {
                    let key = OptionButton::Sources;
                    let button = tab("handoff-archive-sources", "등록 원문 포함", key.order(), form.include_sources);
                    options.child(form.buttons.option(key, side, command(button, cx, move |view, _, _|
                    {
                        view.require_draft(Kind::Archive)?;
                        let form = &mut view.handoff;
                        form.ready()?;
                        form.include_sources = !form.include_sources;
                        form.rights = false;
                        form.invalidate();
                        form.buttons.changed(key);
                        Ok(None)
                    })))
                });
        }
        let options = options.child(label("handoff-sharing-state", scope::sharing(form)))
            .when(form.ready().is_ok() && (form.include_sources && kind == Kind::Archive
                || !form.selected.is_empty() && kind == Kind::Handoff), |options|
            {
                let key = OptionButton::Rights;
                let button = tab("handoff-rights", "원문 공유 권한 확인", key.order(), form.rights);
                let selected = form.selected.clone();
                let include_sources = form.include_sources;
                let rights = form.rights;
                options.child(form.buttons.option(key, side, command(button, cx, move |view, _, _|
                {
                    view.require_draft(kind)?;
                    if view.handoff.selected != selected || view.handoff.include_sources != include_sources
                        || view.handoff.rights != rights
                    {
                        return Err(Error::Conflict("선택한 원문이 달라졌습니다. 공유 범위를 다시 확인하십시오."));
                    }
                    let form = &mut view.handoff;
                    form.ready()?;
                    form.rights = !form.rights;
                    form.invalidate();
                    form.buttons.changed(key);
                    Ok(None)
                })))
            });
        options.when_some(report::position(form), |options, position| options.child(position))
    }
}

/// @brief 최초 발행과 미확정 요청의 확인을 동일한 경로로 처리한다.
fn build_button(form: &HandoffView, button: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let kind = form.kind;
    let request = form.request;
    let hash = form.review.as_ref().map(|review| review.candidate["review_hash"].clone());
    command(button, cx, move |view, project, _|
    {
        view.require_draft(kind)?;
        if request != view.handoff.request || hash.as_ref().and_then(Value::as_str).is_none_or(|value| !digest(value))
            || hash.as_ref() != view.handoff.review.as_ref().map(|review| &review.candidate["review_hash"])
        {
            return Err(Error::Conflict("검토한 목록이 변경됐습니다. 현재 인계 내용을 확인하십시오."));
        }
        view.build_package(project)?;
        Ok(Some(view.handoff.focus.publication.handle()))
    })
}

/// @brief 표시 범위가 일부이면 해당 범위에서 조회한 수임을 명시한다.
fn summary(form: &HandoffView) -> Div
{
    let (records, total) = match &form.review
    {
        Some(review) => (rows(&review.candidate["preview_records"]), offset(&review.candidate, "evidence_count")),
        None => (rows(&form.evidence["items"]), offset(&form.evidence, "total")),
    };
    let count = |kind: &str| records.iter().filter(|record| record["kind"] == kind).count();
    let exchange = records.iter().filter(|row| row["kind"] == "output"
        && matches!(row["name"].as_str(), Some("export.build" | "export.verify"))).count();
    let drawings = records.iter().filter(|row| row["kind"] == "output"
        && matches!(row["detail"]["format"].as_str(), Some("svg" | "pdf" | "dxf"))).count();
    let item = |key: &str, label: &str, details: String, state: &str|
    {
        (format!("handoff-summary-{key}"), vec![label.to_owned(), details, state.to_owned()])
    };
    let entries = vec![
        item("source", "프로젝트 원본", "봉인 입력 개정 · 내용 해시".to_owned(), "읽기 전용"),
        item("drawing", "설계 문서", format!("도면 발행 {drawings}건"), "별도 검토"),
        item("solver", "계산 결과", format!("해석 {}건 · 복소 자료 {}건", count("solver_result"), count("network")), "사본 선택"),
        item("verification", "검증 상태", format!("검증 보고서 {}건 · 측정 {}건", count("verification_report"), count("measurement")), "개별 판정"),
        item("exchange", "교환 파일", format!("발행·재검수 {exchange}건"), "작업별 확인"),
        item("limits", "제한과 미정", "물리 정확도 · 제작 · 실측".to_owned(), "미확립"),
    ];
    div().min_w_0().flex().flex_col().gap_1()
        .when(records.len() < total, |panel| panel.child(label("handoff-summary-partial",
            format!("아래 집계는 전체 {total}건 중 표시 근거 {}건 기준입니다.", records.len()))))
        .child(table_with_spans("handoff-summary", "인계 근거 종류와 확인 상태",
            &["근거 종류", "자료", "상태"], &[3, 6, 3], entries))
        .child(label("handoff-caution", "부분 실패나 미검수 파일은 완성 패키지로 표시하지 않습니다.".to_owned())
            .bg(rgb(0xfff4db)).text_color(rgb(0x774709)).p_2())
}
