//! @brief 고정 설계의 근거와 검토한 발행을 표시하고 검증 사본 저장을 연결한다.

use super::*;
use std::path::Path;
use tracewave_core::DesktopPackageKind as Kind;

const PAGE: usize = 12;
const REPORT_PAGE: usize = 30;

struct Review
{
    input: Value,
    candidate: Value,
}

pub(super) struct HandoffView
{
    kind: Kind,
    evidence: Value,
    selected: Vec<Value>,
    include_sources: bool,
    rights: bool,
    review: Option<Review>,
    request: Option<Uuid>,
    history: Value,
    published: Value,
    saving: Option<Uuid>,
    notice: Option<(String,bool)>,
    show_report: bool,
    report_focus: FocusHandle,
    report_anchor: ScrollAnchor,
    _report_scroll: Subscription,
    file_page: usize,
    report_page: usize,
}

impl HandoffView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let report_focus = cx.focus_handle().tab_index(190).tab_stop(true);
        let report_anchor = ScrollAnchor::for_handle(scroll.clone());
        let report_scroll = scroll_focus_if(&report_focus, &report_anchor, Window::last_input_was_keyboard, window, cx);
        Self {kind:Kind::Handoff,evidence:Value::Null,selected:Vec::new(),include_sources:false,rights:false,review:None,request:None,
            history:Value::Null,published:Value::Null,saving:None,notice:None,show_report:false,
            report_focus,report_anchor,_report_scroll:report_scroll,file_page:0,report_page:0}
    }

    pub(super) fn refresh(&mut self, project: &Project)
    {
        self.history = project.desktop_package_list(self.kind);
        if self.kind == Kind::Archive && self.request.is_none()
            && self.review.as_ref().is_some_and(|review| review.input["expected_revision"] != json!(project.head()))
        {
            self.invalidate();
        }
    }

    fn invalidate(&mut self)
    {
        if self.request.is_none()
        {
            self.review = None;
            self.file_page = 0;
            self.show_report = false;
            self.report_page = 0;
        }
    }

    pub(super) fn snapshot_changed(&mut self)
    {
        self.evidence = Value::Null;
        self.selected.clear();
        if self.kind == Kind::Handoff
        {
            self.rights = false;
        }
        self.invalidate();
    }
}

impl OutputView
{
    pub(super) fn refresh_handoff_evidence(&mut self, project: &Project, offset: usize) -> Result<()>
    {
        if self.handoff.kind == Kind::Handoff && let Some(snapshot) = &self.snapshot
        {
            self.handoff.evidence = project.handoff_evidence_query(&json!({"snapshot":pin(snapshot),"kinds":[],"records":[],
                "offset":offset,"limit":PAGE}))?;
        }
        Ok(())
    }

    fn switch_package_kind(&mut self, kind: Kind, project: &Project) -> Result<()>
    {
        if self.handoff.request.is_some() || self.handoff.saving.is_some()
        {
            return Err(Error::Conflict("진행 중인 발행 확인 또는 사본 저장을 마치십시오."));
        }
        if self.handoff.kind != kind
        {
            self.handoff.kind = kind;
            self.handoff.rights = false;
            self.handoff.published = Value::Null;
            self.handoff.notice = None;
            self.handoff.invalidate();
            self.handoff.refresh(project);
            self.refresh_handoff_evidence(project,0)?;
        }
        Ok(())
    }

    fn review_package(&mut self, project: &Project) -> Result<()>
    {
        self.handoff.invalidate();
        let form = &mut self.handoff;
        let input = match form.kind
        {
            Kind::Handoff =>
            {
                let snapshot = self.snapshot.as_ref().ok_or(Error::Schema("보고서에 사용할 고정 원본을 먼저 선택하십시오."))?;
                let include = !form.selected.is_empty();
                let inclusion = if include {"include_selected_files"} else {"design_and_report"};
                json!({"snapshot":pin(snapshot),"inclusion":inclusion,"rights_confirmed":form.rights,"records":form.selected})
            }
            Kind::Archive =>
            {
                if form.include_sources && !form.rights
                {
                    return Err(Error::Conflict("등록 원문을 포함하려면 공유 권한을 확인하십시오."));
                }
                json!({"expected_revision":project.head(),"include_sources":form.include_sources})
            }
        };
        let candidate = project.desktop_package_review(form.kind,&input)?;
        form.review = Some(Review {input,candidate});
        Ok(())
    }

    fn build_package(&mut self, project: &mut Project) -> Result<()>
    {
        let form = &mut self.handoff;
        let review = form.review.as_ref().ok_or(Error::Conflict("현재 포함 범위를 먼저 검토하십시오."))?;
        let digest = review.candidate["review_hash"].as_str().ok_or(Error::Integrity("인계의 검토 SHA-256이 없습니다."))?;
        let key = *form.request.get_or_insert_with(Uuid::new_v4);
        match project.publish_desktop_package(form.kind,&review.input,digest,key)
        {
            Ok(receipt) =>
            {
                form.request = None;
                form.published = receipt;
                form.notice = Some(("발행을 완료했습니다.".to_owned(),false));
                form.refresh(project);
                Ok(())
            }
            Err(error) =>
            {
                if !matches!(error,Error::Io(_))
                {
                    form.request = None;
                    form.invalidate();
                }
                Err(error)
            }
        }
    }

    pub(super) fn render_handoff(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let left = panel().w(px(235.)).flex_shrink_0()
            .when(form.kind == Kind::Handoff && form.request.is_none(),|left| left.child(self.sources(project,cx)))
            .child(self.render_package_history(cx));
        let shown = form.kind == Kind::Archive || self.snapshot.is_some();
        let review = &form.review;
        let center = panel().flex_1().min_w_0().child(section_title("보고서와 인계"))
            .child(div().flex().flex_wrap().gap_1()
                .when(shown && form.request.is_none(),|row| row.child(control("handoff-review","인계 범위 검토",184)
                    .on_click(action(cx,|view,project,_| view.review_package(project)))))
                .when(review.is_some() && form.request.is_none(),|row| row.child(control("handoff-build","검토한 ZIP 발행",185)
                    .on_click(action(cx,|view,project,_| view.build_package(project)))))
                .when(form.request.is_some(),|row| row.child(control("handoff-retry","원래 발행 요청 다시 확인",185)
                    .on_click(action(cx,|view,project,_| view.build_package(project))))))
            .when(form.kind == Kind::Handoff,|center| center.child(self.render_handoff_evidence(cx)))
            .when_some(form.notice.clone(),|center,(message,failed)| {
                if failed
                {
                    center.child(alert("handoff-notice",message))
                }
                else
                {
                    center.child(div().id("handoff-notice").accessibility_id("handoff-notice").role(Role::Status)
                        .aria_label(message.clone()).child(message))
                }
            })
            .when(!form.published.is_null(),|center| center.child(self.render_published_package(cx)))
            .when_some(review.as_ref(),|center,review| center.child(self.render_package_review(review,cx)));
        div().flex().gap_3().items_start().child(left).child(center)
            .child(panel().w(px(230.)).flex_shrink_0().child(self.render_handoff_options(project,cx)))
    }

    fn render_handoff_options(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let mut options = div().flex().flex_col().gap_2().child(section_title("인계 기준"))
            .child(tab("handoff-kind","읽기 전용 보고서와 인계",110,form.kind == Kind::Handoff)
                .on_click(action(cx,|view,project,_| view.switch_package_kind(Kind::Handoff,project))))
            .child(tab("handoff-archive-kind","편집 복원용 프로젝트 묶음",111,form.kind == Kind::Archive)
                .on_click(action(cx,|view,project,_| view.switch_package_kind(Kind::Archive,project))));
        if form.kind == Kind::Handoff
        {
            options = options.child(label("handoff-scope",format!("선택 원문 {}건 · 제작 및 실측 검증 미확립",form.selected.len())));
            if let Some(source) = &self.snapshot
            {
                options = options.child(label("handoff-source-revision",format!("봉인 입력 개정 {}",text_value(&source["revision_id"]))))
                    .child(label("handoff-source",format!("고정 원본 {}",text_value(&source["snapshot_id"]))))
                    .child(label("handoff-source-hash",format!("내용 SHA-256 {}",text_value(&source["content_hash"]))));
            }
        }
        else
        {
            options = options.child(label("handoff-head",format!("현재 개정 {}",project.head())))
                .child(label("handoff-saved",format!("저장 개정 {}",project.saved_revision())))
                .when(form.request.is_none(),|options| options.child(tab("handoff-archive-sources","등록 원문 포함",112,form.include_sources)
                    .on_click(action(cx,|view,_,_| {
                        view.handoff.include_sources = !view.handoff.include_sources;
                        view.handoff.rights = false;
                        view.handoff.invalidate();
                        Ok(())
                    }))));
        }
        options.when(form.request.is_none(),|options| options.child(tab("handoff-rights","원문 공유 권한 확인",113,form.rights)
            .on_click(action(cx,|view,_,_| {
                view.handoff.rights = !view.handoff.rights;
                view.handoff.invalidate();
                Ok(())
            }))))
    }

    fn render_handoff_evidence(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        if self.snapshot.is_none()
        {
            return div().child(label("handoff-source-required","보고서에 사용할 고정 원본을 먼저 선택하십시오.".to_owned()));
        }
        let mut table = div().flex().flex_col().gap_1()
            .child(section_title("인계 근거"))
            .child(evidence_columns("종류","자료","상태").child(div().w(px(100.)).child("사본")));
        for (index,row) in rows(&form.evidence["items"]).iter().enumerate()
        {
            let identity = json!({"kind":row["kind"],"id":row["id"]});
            let included = form.selected.contains(&identity);
            let name = text_value(&row["name"]);
            let registered = row["kind"] != "snapshot" && (!row["artifact"].is_null() || !rows(&row["detail"]["artifacts"]).is_empty());
            let mut item = evidence_columns(kind_label(&row["kind"]),name,evidence_status(&row["status"]));
            let mut copy = div().w(px(100.));
            if registered && form.request.is_none()
            {
                let text = if included {format!("{name} 사본 해제")} else {format!("{name} 사본 포함")};
                let title = if included {"포함 해제"} else {"사본 포함"};
                copy = copy.child(choice(format!("handoff-evidence-{index}"),title.to_owned(),included,128+index as isize)
                    .aria_label(text)
                    .on_click(action(cx,move |view,_,_| {
                        let form = &mut view.handoff;
                        if let Some(index) = form.selected.iter().position(|item| item == &identity)
                        {
                            form.selected.remove(index);
                        }
                        else
                        {
                            if form.selected.len() >= 64
                            {
                                return Err(Error::Resource("인계 근거 사본은 최대 64개입니다."));
                            }
                            form.selected.push(identity.clone());
                        }
                        form.rights = false;
                        form.invalidate();
                        Ok(())
                    })));
            }
            item = item.child(copy);
            table = table.child(item);
        }
        let start = offset(&form.evidence,"offset");
        table.child(div().flex().flex_wrap().gap_1()
            .when(start > 0,|row| row.child(control("handoff-evidence-back","이전 근거",141)
                .on_click(action(cx,move |view,project,_| view.refresh_handoff_evidence(project,start.saturating_sub(PAGE))))))
            .when_some(form.evidence["next_offset"].as_u64(),|row,next| row.child(control("handoff-evidence-more","다음 근거",142)
                .on_click(action(cx,move |view,project,_| view.refresh_handoff_evidence(project,next as usize))))))
    }

    fn render_package_history(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let mut list = div().flex().flex_col().gap_1().child(section_title("인계 발행 기록"));
        for (index,item) in rows(&form.history["items"]).iter().enumerate()
        {
            let chosen = item["package_id"] == form.published["package_id"];
            let name = text_value(&item["file_name"]);
            let id = text_value(&item["package_id"]);
            let short = id.split('-').next().unwrap_or(id);
            let text = format!("{name} · {short}");
            let item = item.clone();
            list = list.child(choice(format!("handoff-history-{index}"),text,chosen,75+index as isize)
                .on_click(action(cx,move |view,_,_| {
                    view.handoff.published = item.clone();
                    Ok(())
                })));
        }
        list
    }

    fn render_published_package(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let item = &form.published;
        div().flex().flex_col().gap_1().child(section_title("발행 파일"))
            .child(label("handoff-published-size",format!("{} · {}바이트",text_value(&item["file_name"]),item["artifact"]["bytes"])))
            .child(label("handoff-published-hash",format!("SHA-256 {}",text_value(&item["artifact"]["sha256"]))))
            .when(form.saving.is_none(),|panel| panel.child(control("handoff-save","검증 사본 저장",186)
                .on_click(cx.listener(|workspace,_,_,cx| begin_copy(workspace,cx)))))
    }

    fn render_package_review(&self, review: &Review, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        let candidate = &review.candidate;
        let files = rows(&candidate["files"]);
        let start = form.file_page;
        let mut table = div().flex().flex_col().gap_1()
            .child(section_title("검토한 파일 목록"))
            .child(label("handoff-estimate",format!("예상 ZIP {}바이트",candidate["estimated_bytes"])))
            .child(label("handoff-review-revision",format!("개정 {}",text_value(&candidate["revision_id"]))))
            .child(label("handoff-review-hash",format!("검토 SHA-256 {}",text_value(&candidate["review_hash"]))))
            .when_some(candidate["included_count"].as_u64(),|table,count| table.child(label("handoff-review-included",
                format!("포함 원문 {count}개 · 근거 {}건",candidate["evidence_count"]))))
            .when_some(candidate["missing_count"].as_u64(),|table,count| table.child(label("handoff-archive-omissions",
                format!("제외·누락 {count}건 · 전체 파일 {}개",candidate["file_count"]))));
        for (index,file) in files.iter().skip(start).take(PAGE).enumerate()
        {
            let key = format!("handoff-file-{index}");
            let name = text_value(&file["uri"]);
            let text = format!("{name} · {}바이트 · SHA-256 {}",file["bytes"],text_value(&file["sha256"]));
            table = table.child(div().id(SharedString::from(key.clone())).accessibility_id(SharedString::from(key))
                .role(Role::Label).aria_value(text.clone()).text_sm().child(text));
        }
        table.child(div().flex().flex_wrap().gap_1()
            .when(start > 0,|row| row.child(control("handoff-files-back","이전 파일",187)
                .on_click(action(cx,move |view,_,_| {
                    view.handoff.file_page = start.saturating_sub(PAGE);
                    Ok(())
                }))))
            .when(start+PAGE < files.len(),|row| row.child(control("handoff-files-more","다음 파일",188)
                .on_click(action(cx,move |view,_,_| {
                    view.handoff.file_page = start+PAGE;
                    Ok(())
                }))))
            .when(candidate["report_markdown"].is_string(),|row| row.child(control("handoff-report-toggle","보고서 미리보기",189)
                .aria_expanded(form.show_report).on_click(action(cx,|view,_,_| {
                    view.handoff.show_report = !view.handoff.show_report;
                    Ok(())
                })))))
            .when(form.show_report,|table| table.child(render_report(candidate,form,cx)))
            .children(rows(&candidate["omitted_preview"]).iter().map(|row| {
                div().text_sm().child(format!("{} · {}",text_value(&row["uri"]),text_value(&row["reason"])))
            }))
    }
}

/// @brief 봉인 보고서의 줄 범위와 원문을 키보드 및 UI Automation에 노출한다.
fn render_report(candidate: &Value, form: &HandoffView, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let start = form.report_page;
    let markdown = candidate["report_markdown"].as_str().unwrap_or_default();
    let total = markdown.lines().count();
    let end = (start+REPORT_PAGE).min(total);
    let range = format!("보고서 {}–{}줄 / {}줄",start+1,end,total);
    div().id("handoff-report").accessibility_id("handoff-report").role(Role::Group).aria_label(range.clone())
        .track_focus(&form.report_focus).anchor_scroll(Some(form.report_anchor.clone()))
        .focus(|style| style.border_color(rgb(0x125ca5)))
        .border_1().border_color(rgb(0xd3dce5)).p_2().flex().flex_col().gap_1().text_sm()
        .child(label("handoff-report-lines",range))
        .children(markdown.lines().skip(start).take(REPORT_PAGE).enumerate().filter(|(_,line)| !line.trim().is_empty())
            .map(|(index,line)| label(format!("handoff-report-line-{}",start+index+1),line.to_owned())))
        .child(div().flex().flex_wrap().gap_1()
            .when(start > 0,|row| row.child(control("handoff-report-back","이전 보고서 줄",191)
                .on_click(report_page_action(cx,start.saturating_sub(REPORT_PAGE)))))
            .when(end < total,|row| row.child(control("handoff-report-more","다음 보고서 줄",192)
                .on_click(report_page_action(cx,end)))))
}

/// @brief 페이지를 바꾼 뒤 새 보고서 본문으로 초점을 돌린다.
fn report_page_action(cx: &mut Context<Workspace>, start: usize) -> impl Fn(&ClickEvent,&mut Window,&mut App) + 'static
{
    cx.listener(move |workspace,_,window,cx| {
        workspace.edit_output(|view,_| {
            view.handoff.report_page = start;
            view.handoff.report_focus.focus(window,cx);
        });
        cx.notify();
    })
}

fn begin_copy(workspace: &mut Workspace, cx: &mut Context<Workspace>)
{
    let pending = workspace.edit_output(|view,project| {
        let form = &mut view.handoff;
        if form.saving.is_some()
        {
            return None;
        }
        let id = form.published["package_id"].as_str().and_then(|value| Uuid::parse_str(value).ok())?;
        let digest = form.published["artifact"]["sha256"].as_str()?;
        match project.desktop_package_copy(form.kind,id,digest)
        {
            Ok(copy) =>
            {
                let request = Uuid::new_v4();
                form.saving = Some(request);
                Some((request,copy))
            }
            Err(error) =>
            {
                form.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    let Some((request,copy)) = pending else
    {
        cx.notify();
        return;
    };
    let chooser = cx.prompt_for_new_path(Path::new(""),Some(copy.file_name()));
    cx.spawn(async move |entity,cx| {
        let status = match chooser.await
        {
            Ok(Ok(Some(path))) => cx.background_executor().spawn(async move {
                match copy.save_to(&path)
                {
                    Ok(()) => (format!("검증 사본을 저장했습니다. {}",path.display()),false),
                    Err(error) => (error.to_string(),true),
                }
            }).await,
            Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"),true),
            _ => ("사본 저장을 취소했습니다.".to_owned(),false),
        };
        let _ = entity.update(cx,|workspace,cx| {
            workspace.edit_output(|view,_| {
                if view.handoff.saving == Some(request)
                {
                    view.handoff.saving = None;
                    view.handoff.notice = Some(status);
                }
            });
            cx.notify();
        });
    }).detach();
    cx.notify();
}

fn pin(snapshot: &Value) -> Value
{
    json!({"snapshot_id":snapshot["snapshot_id"],"content_hash":snapshot["content_hash"]})
}

fn evidence_columns(kind: &str, name: &str, status: &str) -> Div
{
    div().flex().items_center().flex_wrap().gap_2().border_b_1().border_color(rgb(0xd3dce5)).pb_1().text_sm()
        .child(div().w(px(75.)).child(kind.to_owned())).child(div().flex_1().min_w(px(130.)).child(name.to_owned()))
        .child(div().w(px(84.)).child(status.to_owned()))
}

fn text_value(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

fn kind_label(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("snapshot") => "설계 원본",
        Some("material") => "물성",
        Some("target") => "목표",
        Some("solver_result") => "해석 결과",
        Some("output") => "출력",
        Some("network") => "복소 자료",
        Some("assessment") => "목표 판정",
        Some("measurement") => "측정",
        Some("alignment") => "측정 정렬",
        Some("comparison") => "측정 비교",
        Some("verification_report") => "검증 보고서",
        _ => text_value(value),
    }
}

fn evidence_status(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("sealed") => "봉인",
        Some("recorded" | "imported") => "등록",
        Some("computed") => "계산 완료",
        Some("completed") => "완료",
        Some("not_evaluated_here") => "목표 기록",
        _ => text_value(value),
    }
}
