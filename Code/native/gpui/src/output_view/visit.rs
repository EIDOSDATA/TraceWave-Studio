//! @brief 현재 검토에 붙은 게시 및 제조 파일 이동 요청의 유효 범위를 관리한다.

use super::{App, Mode, OutputView, Uuid, Window, pcb::Tab};

/// @brief 같은 전층 검토 해시를 쓰는 화면도 표시 탭과 선택 층을 따로 구분한다.
#[derive(PartialEq)]
struct Target
{
    mode: Mode,
    format: String,
    review: Option<String>,
    tab: Option<Tab>,
    layer: Option<Uuid>,
    publishable: bool,
}

impl Target
{
    fn read(view: &OutputView, cx: &App) -> Option<Self>
    {
        if !view.detail.is_null() || !view.has_review(cx)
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
    pub(crate) fn prepare_review_visit(&mut self, window: &Window, cx: &App)
    {
        let next = Target::read(self, cx);
        self.visit.update(next, self.review_focus.handle().is_rendered(window));
    }

    /// @brief 이미 접수했거나 다른 검토로 전환한 경우 대기 중이던 게시 요청은 처리하지 않는다.
    pub(super) fn accepts_publication(&self, id: Uuid, window: &Window, cx: &App) -> bool
    {
        self.visit.id == id && self.visit.target.as_ref().is_some_and(|target| target.publishable)
            && self.visit.target == Target::read(self, cx)
            && self.review_focus.handle().is_rendered(window)
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    fn cam(tab: Tab) -> Target
    {
        Target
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
        visit.update(Some(cam(Tab::Gerber)), false);
        let picture = visit.id();
        visit.update(Some(cam(Tab::Gerber)), true);
        assert_eq!(picture, visit.id());
        visit.update(Some(cam(Tab::Job)), true);
        let job = visit.id();
        visit.update(Some(cam(Tab::Gerber)), true);
        assert_ne!(picture, job);
        assert_ne!(visit.id(), picture);
        assert_ne!(visit.id(), job);
    }

    /// @brief 접수 상태가 바뀌거나 화면을 떠난 뒤에는 게시 대상을 다시 확인한다.
    #[test]
    fn publishing_and_leaving_the_workspace_expire_actions()
    {
        let mut visit = Visit::default();
        visit.update(Some(cam(Tab::Gerber)), false);
        let initial = visit.id();
        visit.update(Some(Target {publishable: false, ..cam(Tab::Gerber)}), true);
        assert_ne!(initial, visit.id());
        visit.update(Some(cam(Tab::Gerber)), true);
        let resumed = visit.id();
        assert_ne!(initial, resumed);
        visit.update(Some(cam(Tab::Gerber)), false);
        assert_ne!(resumed, visit.id());
    }
}
