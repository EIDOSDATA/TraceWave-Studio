//! @brief 현재 검토와 보존 출력 상세에서 시작한 요청의 유효 범위를 관리한다.

use super::{App, Context, Mode, OutputView, Uuid, Window, Workspace, pcb::Tab};

/// @brief 같은 전층 검토 해시를 쓰는 화면도 표시 탭과 선택 층을 따로 구분한다.
#[derive(PartialEq)]
struct Review
{
    mode: Mode,
    format: String,
    review: Option<String>,
    tab: Option<Tab>,
    layer: Option<Uuid>,
    publishable: bool,
}

impl Review
{
    fn read(view: &OutputView, cx: &App) -> Option<Self>
    {
        if !view.has_review(cx)
        {
            return None;
        }
        Some(Self
        {
            mode: view.mode,
            format: view.preview["format"].as_str().unwrap_or(view.format).to_owned(),
            review: view.preview["review_hash"].as_str().map(str::to_owned),
            tab: (view.mode == Mode::Pcb).then(|| view.pcb.tab()),
            layer: view.preview["pcb_preview"]["view_layer_id"].as_str().and_then(|id| Uuid::parse_str(id).ok()),
            publishable: !view.work.has_pending() && !view.pin_pending(cx),
        })
    }
}

/// @brief 발행 기록의 조회와 게시 전 검토를 구분한다. 같은 스냅샷에서도 발행마다 작업과 파일 명세가 다르다.
#[derive(PartialEq)]
enum Target
{
    Review(Review),
    Record
    {
        mode: Mode,
        job: Uuid,
        manifest: String,
        format: String,
        verify: bool,
        copy: bool,
    },
}

impl Target
{
    /// @brief 화면에서 실제로 실행 가능한 동작이 바뀌면 이전 명령도 함께 만료시킨다.
    fn read(view: &OutputView, cx: &App) -> Option<Self>
    {
        if view.detail.is_null()
        {
            return Review::read(view, cx).map(Self::Review);
        }
        let item = &view.detail;
        Some(Self::Record
        {
            mode: view.mode,
            job: Uuid::parse_str(item["job_id"].as_str()?).ok()?,
            manifest: item["manifest_sha256"].as_str().filter(|value| !value.is_empty())?.to_owned(),
            format: item["format"].as_str()?.to_owned(),
            verify: view.can_verify_record(),
            copy: view.can_copy_record(),
        })
    }
}

#[derive(Default)]
pub(super) struct Visit
{
    target: Option<Target>,
    id: Uuid,
}

impl Visit
{
    /// @brief 같은 문서를 다시 그릴 때만 기존 접근성 경로를 유지한다.
    fn update(&mut self, next: Option<Target>, visible: bool)
    {
        if self.target != next || (next.is_some() && !visible)
        {
            self.target = next;
            self.id = Uuid::new_v4();
        }
    }

    pub(super) fn id(&self) -> Uuid
    {
        self.id
    }
}

impl OutputView
{
    /// @brief 형식을 바꾸거나 보존 기록과 다른 작업을 거쳐 돌아온 뒤에 이전 단추를 재사용하지 않는다.
    pub(crate) fn prepare_review_visit(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.mode == Mode::Handoff
        {
            self.handoff.prepare_history(window, cx);
        }
        let next = Target::read(self, cx);
        let focus = if self.detail.is_null()
        {
            &self.review_focus
        }
        else
        {
            &self.close_focus
        };
        self.visit.update(next, focus.handle().is_rendered(window));
    }

    /// @brief 이미 접수했거나 다른 검토로 전환한 경우 대기 중이던 게시 요청은 처리하지 않는다.
    pub(super) fn accepts_publication(&self, id: Uuid, window: &Window, cx: &App) -> bool
    {
        self.visit.id == id && matches!(&self.visit.target, Some(Target::Review(review)) if review.publishable)
            && self.visit.target == Target::read(self, cx)
            && self.review_focus.handle().is_rendered(window)
    }

    /// @brief 다른 발행으로 바뀌었거나 기록을 닫고 돌아온 뒤에는 이전 실행을 받지 않는다.
    pub(super) fn accepts_record(&self, id: Uuid, window: &Window, cx: &App) -> bool
    {
        self.visit.id == id && matches!(self.visit.target, Some(Target::Record { .. }))
            && self.visit.target == Target::read(self, cx)
            && self.close_focus.handle().is_rendered(window)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    fn cam(tab: Tab) -> Review
    {
        Review
        {
            mode: Mode::Pcb,
            format: "gerber_job".to_owned(),
            review: Some("same".to_owned()),
            tab: Some(tab),
            layer: Some(Uuid::from_u128(1)),
            publishable: true,
        }
    }

    /// @brief 층과 검토 해시가 같은 왕복에서도 처음 열린 단추를 사용하지 않는다.
    #[test]
    fn returning_to_the_same_picture_requires_new_controls()
    {
        let mut visit = Visit::default();
        visit.update(Some(Target::Review(cam(Tab::Gerber))), false);
        let picture = visit.id();
        visit.update(Some(Target::Review(cam(Tab::Gerber))), true);
        assert_eq!(picture, visit.id());
        visit.update(Some(Target::Review(cam(Tab::Job))), true);
        let job = visit.id();
        visit.update(Some(Target::Review(cam(Tab::Gerber))), true);
        assert_ne!(picture, job);
        assert_ne!(visit.id(), picture);
        assert_ne!(visit.id(), job);
    }

    /// @brief 접수 상태가 바뀌거나 화면을 떠난 뒤에는 게시 대상을 다시 확인한다.
    #[test]
    fn publishing_and_leaving_the_workspace_expire_actions()
    {
        let mut visit = Visit::default();
        visit.update(Some(Target::Review(cam(Tab::Gerber))), false);
        let initial = visit.id();
        visit.update(Some(Target::Review(Review {publishable: false, ..cam(Tab::Gerber)})), true);
        assert_ne!(initial, visit.id());
        visit.update(Some(Target::Review(cam(Tab::Gerber))), true);
        let resumed = visit.id();
        assert_ne!(initial, resumed);
        visit.update(Some(Target::Review(cam(Tab::Gerber))), false);
        assert_ne!(resumed, visit.id());
    }

    /// @brief 검토 해시와 달리 발행 식별자와 파일 해시는 보존한 출력별로 대조한다.
    fn record(job: u128, manifest: &str, verify: bool, copy: bool) -> Option<Target>
    {
        Some(Target::Record
        {
            mode: Mode::Pcb,
            job: Uuid::from_u128(job),
            manifest: manifest.to_owned(),
            format: "gerber_job".to_owned(),
            verify,
            copy,
        })
    }

    /// @brief 같은 봉인본의 두 발행은 명세가 같아도 이전 단추를 공유하지 않는다.
    #[test]
    fn records_require_both_the_job_and_its_manifest()
    {
        let mut visit = Visit::default();
        visit.update(record(1, "a", true, true), false);
        let first = visit.id();
        visit.update(record(1, "a", true, true), true);
        assert_eq!(first, visit.id());
        visit.update(record(2, "a", true, true), true);
        let second = visit.id();
        assert_ne!(first, second);
        visit.update(record(2, "b", true, true), true);
        assert_ne!(second, visit.id());
        visit.update(record(1, "a", true, true), true);
        assert_ne!(first, visit.id());
    }

    /// @brief 저장을 마치거나 접수를 닫고 재진입해도 이전 실행을 되살리지 않는다.
    #[test]
    fn leaving_or_changing_record_actions_expires_the_controls()
    {
        let mut visit = Visit::default();
        visit.update(record(1, "a", true, true), false);
        for (verify, copy, visible) in [
            (true, false, true), (true, true, true), (false, true, true), (true, true, true), (true, true, false),
        ]
        {
            let last = visit.id();
            visit.update(record(1, "a", verify, copy), visible);
            assert_ne!(last, visit.id());
        }
    }
}
