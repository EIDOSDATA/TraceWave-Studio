//! @brief 보고서 근거와 선택 사본, 발행 요청 및 보존 ZIP 확인 상태를 분리한다.

mod buttons;
mod evidence;
mod exchange;
mod layout;
mod publication;
mod report;
mod scope;
mod verification;
#[cfg(test)]
mod tests;

use super::*;
use tracewave_core::DesktopPackageKind as Kind;

const PAGE: usize = 12;
const REPORT_PAGE: usize = 30;

/// @brief 검토 시점에 사용한 입력과 반환된 명세를 발행할 때까지 한 쌍으로 유지한다.
struct Review
{
    identity: Rc<()>,
    input: Value,
    candidate: Value,
    submitted: bool,
}

/// @brief 가운데 본문에서 목록과 상세를 전환한 뒤 실제로 읽을 곳에 초점을 둔다.
struct Targets
{
    draft: FocusTarget,
    publication: FocusTarget,
    verified: FocusTarget,
    evidence: FocusTarget,
    detail: [FocusTarget; PAGE],
    inspector: FocusTarget,
    files: FocusTarget,
    report: FocusTarget,
    entry: FocusTarget,
    source_line: FocusTarget,
}

/// @brief 원본에 속하는 근거 선택과 독립적으로 발행하지 않은 검토 및 이전 ZIP을 보관한다.
pub(super) struct HandoffView
{
    kind: Kind,
    evidence: Value,
    inspected: Option<exchange::Exchange>,
    selected: Vec<Value>,
    include_sources: bool,
    rights: bool,
    review: Option<Review>,
    request: Option<Uuid>,
    history: Value,
    published: Value,
    publication_visit: Uuid,
    verified: Option<scope::Verified>,
    checking: Option<Uuid>,
    check_failed: bool,
    saving: Option<Uuid>,
    notice: Option<(String, bool)>,
    show_report: bool,
    report_source: bool,
    focus: Targets,
    buttons: buttons::Buttons,
    file_page: usize,
    report_page: usize,
    report_line: Option<usize>,
}

impl HandoffView
{
    /// @brief 공용 본문으로 복귀하는 초점은 현재 작업대의 실제 배치에서 위치를 확인한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let focus = Targets
        {
            draft: FocusTarget::new(119, window, cx),
            publication: FocusTarget::new(114, window, cx),
            verified: FocusTarget::new(116, window, cx),
            evidence: FocusTarget::new(120, window, cx),
            detail: std::array::from_fn(|index| FocusTarget::new(125 + 2 * index as isize, window, cx)),
            inspector: FocusTarget::new(150, window, cx),
            files: FocusTarget::new(186, window, cx),
            report: FocusTarget::new(190, window, cx),
            entry: FocusTarget::new(194, window, cx),
            source_line: FocusTarget::new(194, window, cx),
        };
        Self
        {
            kind: Kind::Handoff,
            evidence: Value::Null,
            inspected: None,
            selected: Vec::new(),
            include_sources: false,
            rights: false,
            review: None,
            request: None,
            history: Value::Null,
            published: Value::Null,
            publication_visit: Uuid::new_v4(),
            verified: None,
            checking: None,
            check_failed: false,
            saving: None,
            notice: None,
            show_report: false,
            report_source: false,
            focus,
            buttons: buttons::Buttons::new(scroll, window, cx),
            file_page: 0,
            report_page: 0,
            report_line: None,
        }
    }

    /// @brief 발행의 식별자와 출처가 그대로일 때만 마지막 대조 결과를 재사용한다.
    pub(super) fn refresh(&mut self, project: &Project)
    {
        self.history = project.desktop_package_list(self.kind);
        if !self.published.is_null() && !rows(&self.history["items"]).contains(&self.published)
        {
            self.leave_history();
            self.notice = Some(("기존 발행이 목록과 다릅니다. 출처를 다시 선택하십시오.".to_owned(), true));
        }
        if self.kind == Kind::Archive && self.request.is_none()
            && self.review.as_ref().is_some_and(|review| review.input["expected_revision"] != json!(project.head()))
        {
            self.rights = false;
            self.invalidate();
            self.notice = Some(("편집 개정이 바뀌어 복원용 묶음을 다시 검토해야 합니다.".to_owned(), true));
        }
    }

    /// @brief 원래 키로 확인할 인계 요청은 다른 출력 탭에서도 기준 원본을 바꾸지 않는다.
    pub(super) fn allow_source_change(&self) -> Result<()>
    {
        if self.kind == Kind::Handoff && (self.request.is_some() || self.saving.is_some())
        {
            return Err(Error::Conflict("보고서 및 인계에서 진행 중인 발행 확인이나 저장을 마치십시오."));
        }
        Ok(())
    }

    /// @brief 비동기 사본 저장과 응답 미확정 발행에 사용하는 입력을 유지한다.
    fn ready(&self) -> Result<()>
    {
        if self.request.is_some() || self.saving.is_some()
        {
            return Err(Error::Conflict("진행 중인 발행 확인 또는 사본 저장을 마치십시오."));
        }
        Ok(())
    }

    /// @brief 같은 발행을 다시 열어도 직전 열람의 대조·저장·복귀 단추를 재사용하지 않는다.
    fn open_publication(&mut self, item: Value)
    {
        self.leave_history();
        self.publication_visit = Uuid::new_v4();
        self.published = item;
    }

    /// @brief 열람을 마친 보존본의 대조 결과와 대기 요청만 해제하고 검토 중인 초안을 유지한다.
    fn leave_history(&mut self)
    {
        self.published = Value::Null;
        self.verified = None;
        self.checking = None;
        self.check_failed = false;
        self.notice = None;
    }

    /// @brief 사용자 선택과 발행 이력은 건드리지 않고 이전 검토의 본문과 위치만 무효화한다.
    fn invalidate(&mut self)
    {
        if self.request.is_none()
        {
            self.review = None;
            self.file_page = 0;
            self.show_report = false;
            self.report_source = false;
            self.report_page = 0;
            self.report_line = None;
        }
    }

    /// @brief 다른 봉인 원본의 파일 선택을 옮기지 않으며 독립 편집 복원 검토는 유지한다.
    pub(super) fn snapshot_changed(&mut self)
    {
        self.evidence = Value::Null;
        self.inspected = None;
        self.selected.clear();
        if self.kind == Kind::Handoff
        {
            self.leave_history();
            self.rights = false;
            self.invalidate();
        }
    }
}

impl OutputView
{
    /// @brief 봉인 원본의 읽기 전용 인계와 현재 개정의 편집 복원을 구분한다.
    fn switch_package_kind(&mut self, kind: Kind, project: &Project) -> Result<()>
    {
        self.handoff.ready()?;
        if self.handoff.kind != kind
        {
            self.handoff.kind = kind;
            self.handoff.rights = false;
            self.handoff.leave_history();
            self.handoff.invalidate();
            self.handoff.refresh(project);
            self.refresh_handoff_evidence(project, 0)?;
        }
        Ok(())
    }

    /// @brief 화면 전환 후 늦게 도착한 명령은 보존본이나 다른 형식의 초안에 적용하지 않는다.
    fn require_draft(&self, kind: Kind) -> Result<()>
    {
        if self.mode != Mode::Handoff || self.handoff.kind != kind || !self.handoff.published.is_null()
        {
            return Err(Error::Conflict("현재 인계 형식과 검토 범위를 다시 확인하십시오."));
        }
        Ok(())
    }

    /// @brief 공유 확인을 자동 승인하지 않고 선택한 원문만 공용 검토 계약에 넘긴다.
    fn review_package(&mut self, project: &Project) -> Result<()>
    {
        let form = &mut self.handoff;
        form.ready()?;
        form.invalidate();
        form.notice = None;
        let input = match form.kind
        {
            Kind::Handoff =>
            {
                let snapshot = self.snapshot.as_ref()
                    .ok_or(Error::Schema("보고서에 사용할 고정 원본을 먼저 선택하십시오."))?;
                let inclusion = if form.selected.is_empty()
                {
                    "design_and_report"
                }
                else
                {
                    "include_selected_files"
                };
                json!({"snapshot": pin(snapshot), "inclusion": inclusion,
                    "rights_confirmed": form.rights, "records": form.selected})
            }
            Kind::Archive =>
            {
                if form.include_sources && !form.rights
                {
                    return Err(Error::Conflict("등록 원문을 포함하려면 공유 권한을 확인하십시오."));
                }
                json!({"expected_revision": project.head(), "include_sources": form.include_sources})
            }
        };
        let candidate = project.desktop_package_review(form.kind, &input)?;
        form.review = Some(Review { identity: Rc::new(()), input, candidate, submitted: false });
        Ok(())
    }

    /// @brief 입출력 오류에는 원 요청 키를 유지하고 성공한 검토의 중복 실행을 차단한다.
    fn build_package(&mut self, project: &mut Project) -> Result<()>
    {
        let form = &mut self.handoff;
        if form.saving.is_some()
        {
            return Err(Error::Conflict("사본 저장을 마친 뒤 발행하십시오."));
        }
        let review = form.review.as_mut().filter(|review| !review.submitted)
            .ok_or(Error::Conflict("현재 포함 범위를 먼저 검토하십시오."))?;
        let digest = review.candidate["review_hash"].as_str()
            .ok_or(Error::Integrity("인계의 검토 SHA-256이 없습니다."))?;
        let key = *form.request.get_or_insert_with(Uuid::new_v4);
        match project.publish_desktop_package(form.kind, &review.input, digest, key)
        {
            Ok(receipt) =>
            {
                review.submitted = true;
                form.request = None;
                form.open_publication(receipt);
                form.notice = Some(("발행을 완료했습니다.".to_owned(), false));
                form.refresh(project);
                Ok(())
            }
            Err(error) =>
            {
                if !matches!(error, Error::Io(_))
                {
                    form.request = None;
                    form.invalidate();
                }
                Err(error)
            }
        }
    }
}

/// @brief 교환 근거 조회와 발행 검토가 같은 봉인 입력만 가리키도록 한다.
fn pin(snapshot: &Value) -> Value
{
    json!({"snapshot_id": snapshot["snapshot_id"], "content_hash": snapshot["content_hash"]})
}

/// @brief 자료에 없는 필드를 추정해 채우지 않는다.
fn text_value(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

/// @brief 초점이 있는 그룹은 목록과 상세의 경계를 색상으로도 드러낸다.
fn group(id: &'static str, title: String) -> Stateful<Div>
{
    div().id(id).accessibility_id(id).role(Role::Group).aria_label(title)
        .w_full().min_w_0().flex().flex_col().gap_1().p_2()
        .border_1().border_color(rgb(0xd5deea)).focus(|style| style.border_color(rgb(0x1464ce)))
}

/// @brief 인계 기록의 식별자가 없으면 다른 발행을 임의로 선택하지 않는다.
fn uuid(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
        .ok_or(Error::Integrity("인계 기록에 올바른 식별자가 없습니다."))
}

/// @brief 코어에서 사용하는 소문자 16진 SHA-256 표기를 확인한다.
fn digest(value: &str) -> bool
{
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
