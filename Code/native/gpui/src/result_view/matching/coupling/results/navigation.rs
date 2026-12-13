//! @brief 결합 결과의 처음과 마지막 표본을 바로 열고 같은 위치의 부하 원문으로 돌아간다.

use super::*;

/// @brief 마지막 쪽이 한 점이더라도 표본의 시작 순번과 상한을 유지한다.
fn page_offsets(offset: usize, count: usize) -> [Option<usize>; 4]
{
    let last = count.saturating_sub(1) / PAGE_SIZE * PAGE_SIZE;
    let next = offset.saturating_add(PAGE_SIZE);
    [
        (offset > PAGE_SIZE).then_some(0),
        (offset > 0).then_some(offset.saturating_sub(PAGE_SIZE)),
        (next < count).then_some(next),
        (next < last).then_some(last),
    ]
}

impl Stored
{
    /// @brief 현재 표시하는 표본 범위를 읽고 이동 단추가 사라져도 쪽 제목에서 탐색을 이어 간다.
    pub(super) fn navigation(&self, focus: &Anchors, cx: &mut Context<Workspace>) -> Div
    {
        let page = &self.result.page;
        let offset = number(&page["offset"]);
        let count = number(&page["total"]);
        let end = offset + array(&page["samples"]).len();
        let text = if offset + 1 == end
        {
            format!("{end}번 · 총 {count}개")
        }
        else
        {
            format!("{}~{end}번 · 총 {count}개", offset + 1)
        };
        let heading = status("matching-result-page", text.clone()).role(Role::Group)
            .aria_label(format!("결합 표본 {text}")).border_1().border_color(rgb(0xd5deea)).p_2()
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .on_key_down(cx.listener(move |workspace, event: &gpui::KeyDownEvent, window, cx|
            {
                let next = offset.saturating_add(PAGE_SIZE);
                let destination = match event.keystroke.key.as_str()
                {
                    "home" => 0,
                    "left" => offset.saturating_sub(PAGE_SIZE),
                    "right" if next < count => next,
                    "end" => count.saturating_sub(1) / PAGE_SIZE * PAGE_SIZE,
                    _ => return,
                };
                cx.stop_propagation();
                if destination != offset
                {
                    let target = workspace.update_results(|view, project| view.matching.move_outcome(project, destination));
                    if let Some(focus) = target.flatten()
                    {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }));
        let buttons = [
            ("matching-result-first", "첫 결합 표본"),
            ("matching-result-prev", "이전 결합 표본"),
            ("matching-result-next", "다음 결합 표본"),
            ("matching-result-last", "마지막 결합 표본"),
        ];
        let moves = page_offsets(offset, count).into_iter().enumerate().filter_map(|(index, target)|
        {
            let offset = target?;
            let (id, title) = buttons[index];
            let button = command(control(id, title, 83 + index as isize), cx, move |view, project|
            {
                view.matching.move_outcome(project, offset)
            });
            Some(focus.moves[index].track(button))
        });
        let navigation = div().flex().flex_wrap().gap_2().children(moves);
        let input = command(control("matching-result-input", "원래 부하 열기", 87), cx, |view, project|
        {
            let matching = &mut view.matching;
            match matching.open_result_input(project)
            {
                Ok(()) => Some(matching.load_page_focus.handle()),
                Err(error) =>
                {
                    matching.coupling.clear_load();
                    matching.notice = Some((error.to_string(), true));
                    Some(matching.result_focus.handle())
                }
            }
        });
        div().flex().flex_col().gap_2()
            .child(focus.page.track_section(heading))
            .when(count > PAGE_SIZE, |panel| panel.child(status("matching-result-shortcuts",
                "표본 범위에서 좌우 방향키, Home, End로 이동".to_owned())))
            .child(navigation.child(focus.input.track(input)))
    }
}

impl MatchingView
{
    /// @brief 진단을 다시 읽지 못한 경우 이전 곡선과 표본을 함께 지우고 탭으로 돌아간다.
    fn move_outcome(&mut self, project: &Project, offset: usize) -> Option<FocusHandle>
    {
        let stored = self.coupling.stored.as_mut()?;
        match stored.page_at(project, offset)
        {
            Ok(()) =>
            {
                self.notice = None;
                Some(self.outcome_focus.page.handle())
            }
            Err(error) =>
            {
                self.coupling.clear_result();
                self.notice = Some((error.to_string(), true));
                Some(self.result_focus.handle())
            }
        }
    }

    /// @brief 입력으로 돌아갈 때 원문 참조와 개정이 불변임을 확인하고 표본 위치를 유지한다.
    fn open_result_input(&mut self, project: &Project) -> Result<()>
    {
        let stored = self.coupling.stored.as_ref()
            .ok_or(Error::Conflict("조회할 저장 결합이 없습니다."))?;
        let mut load = Source::open(project, &stored.load.entry)?;
        if load.details["pin"] != stored.load.details["pin"]
        {
            return Err(Error::Conflict("결합 당시 고정한 부하와 현재 부하가 다릅니다."));
        }
        load.page = stored.load.page.clone();
        self.coupling.install_verified_load(project, load)?;
        self.page = Page::Load;
        self.notice = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 8개와 1,001개에서 없어진 이동 단추를 초점 대상으로 사용하지 않는다.
    #[test]
    fn page_boundaries_include_the_single_last_sample()
    {
        assert_eq!(page_offsets(0, 8), [None; 4]);
        assert_eq!(page_offsets(0, 1001), [None, None, Some(8), Some(1000)]);
        assert_eq!(page_offsets(8, 1001), [None, Some(0), Some(16), Some(1000)]);
        assert_eq!(page_offsets(1000, 1001), [Some(0), Some(992), None, None]);
    }
}
