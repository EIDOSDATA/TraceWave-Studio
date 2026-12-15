//! @brief 작업의 선택과 조회, 명시적인 취소 요청 및 원본 열기를 서로 분리한다.

use super::*;
use selection::{Page, Source};

impl Workspace
{
    /// @brief 최초 진입은 필터에서 시작하고 봉인 로그를 닫으면 같은 작업의 상세로 복귀한다.
    pub(in crate::workspace) fn open_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::Jobs;
        self.select_job_dock(JobDock::Jobs);
        let view = self.jobs.get_or_insert_with(|| JobView::new(window, cx));
        view.cancel_generation = Uuid::new_v4();
        let from_log = view.log.take().is_some();
        view.events = None;
        self.scroll.set_offset(Default::default());
        if from_log && view.selected.is_some()
        {
            view.detail_focus.focus(window, cx);
        }
        else
        {
            view.filters[0].focus(window, cx);
        }
        self.error = None;
        cx.notify();
    }

    /// @brief 다른 화면에서 가리킨 작업의 실제 위치를 확인한 뒤 상세에 초점을 준다.
    pub(crate) fn open_solver_job(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        self.open_jobs(window, cx);
        if let Some(view) = self.jobs.as_mut()
        {
            view.filter = Filter::All;
        }
        self.select_job(id, window, cx);
    }

    /// @brief 행의 위치가 바뀌어도 선택 당시 식별자가 현재 화면의 범위 안에 있어야 한다.
    pub(super) fn select_job(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.jobs.as_mut() else
        {
            return;
        };
        let jobs = self.project.desktop_job_list();
        let page = Page::read(&jobs, view.filter, view.offset, Some(id));
        if page.selected_row.is_none()
        {
            self.error = Some("목록에서 작업 상태가 바뀌었습니다. 전체에서 다시 선택하십시오.".to_owned());
            cx.notify();
            return;
        }
        view.offset = page.offset;
        view.select(Some(id));
        view.reference = reference::read(&self.project, id);
        view.detail_focus.focus(window, cx);
        self.error = None;
        cx.notify();
    }

    /// @brief 작업이 종료돼 진행 중 목록에서 빠졌으면 전체 목록의 원래 행으로 되돌린다.
    pub(super) fn focus_job_row(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.jobs.as_mut().filter(|view| view.selected == Some(id)) else
        {
            return;
        };
        let jobs = self.project.desktop_job_list();
        let mut page = Page::read(&jobs, view.filter, view.offset, Some(id));
        if page.selected_row.is_none()
        {
            view.filter = Filter::All;
            page = Page::read(&jobs, Filter::All, 0, Some(id));
        }
        view.offset = page.offset;
        if let Some(index) = page.selected_row
        {
            view.rows[index].focus(window, cx);
        }
        else
        {
            view.select(None);
            view.filters[0].focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 선택한 시점의 작업과 실행 상태를 코어의 최신 목록 및 상세에 대조한 뒤 한 번만 취소한다.
    pub(super) fn cancel_job_from_list(&mut self, request: &cancellation::Request, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.jobs.as_ref() else
        {
            return;
        };
        if self.target_departure.is_some() || !request.owns(view.cancel_generation, view.selected)
        {
            return;
        }
        let id = request.job;
        let jobs = self.project.desktop_job_list();
        let Some(row) = jobs.iter().find(|row| identity(&row["id"]) == Some(id)) else
        {
            return;
        };
        if reference::check(&view.reference, row).is_err()
            || !self.project.desktop_job_detail(id).is_ok_and(|detail| request.matches(row, &detail))
        {
            cx.notify();
            return;
        }
        match self.project.cancel_desktop_job(id)
        {
            Ok(_) =>
            {
                if let Some(view) = self.jobs.as_mut()
                {
                    view.filter = Filter::All;
                    view.cancel_notice = Some(id);
                    view.queried = None;
                    view.refresh_focus.focus_after_layout(&self.scroll, window, cx);
                }
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 영구 기록만 다시 읽으며 실행이나 취소 요청을 새로 접수하지 않는다.
    pub(super) fn refresh_job_from_list(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = self.jobs.as_mut().filter(|view| view.selected == Some(id)) else
        {
            return;
        };
        view.cancel_generation = Uuid::new_v4();
        view.queried = None;
        view.reference = reference::read(&self.project, id);
        match self.project.desktop_job_detail(id)
        {
            Ok(_) =>
            {
                view.queried = Some(id);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        view.refresh_focus.focus_after_layout(&self.scroll, window, cx);
        cx.notify();
    }

    /// @brief 이전 행의 명령이 도착해도 현재 선택과 일치하는 완료 산출물만 연다.
    pub(super) fn open_job_source(&mut self, id: Uuid, source: Source, window: &mut Window, cx: &mut Context<Self>)
    {
        let jobs = self.project.desktop_job_list();
        let current = jobs.iter().find(|row| identity(&row["id"]) == Some(id)).and_then(selection::source);
        if current != Some(source) || self.jobs.as_ref().and_then(|view| view.selected) != Some(id)
        {
            self.error = Some("선택한 작업의 원래 결과를 확인할 수 없습니다.".to_owned());
            cx.notify();
            return;
        }
        match source
        {
            Source::Solver(run) => self.open_job_result(run, window, cx),
            Source::Cad(job) => self.open_job_cad(job, window, cx),
            Source::Output(job) => self.open_job_output(job, window, cx),
        }
    }

    /// @brief 선택한 형상 계산의 원래 매니페스트를 코어에서 확인한다.
    fn open_job_cad(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        match self.project.desktop_job_cad_mesh(id).and_then(|mesh| OrbitView::new(mesh, &self.project))
        {
            Ok(orbit) =>
            {
                if let Some(current) = &mut self.orbit
                {
                    if let Err(message) = current.switch_run(orbit, cx)
                    {
                        self.error = Some(message.to_owned());
                        cx.notify();
                        return;
                    }
                }
                else
                {
                    self.orbit = Some(orbit);
                }
                self.mesh_error = None;
                self.error = None;
                self.open_cad_view(window, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 현재 스냅샷을 게시하지 않고 선택한 원래 출력 기록을 연다.
    fn open_job_output(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let output = self.output.get_or_insert_with(|| OutputView::open(&self.project, &self.scroll, window, cx));
        match output.open_job_record(&self.project, id, cx)
        {
            Ok(()) =>
            {
                self.error = None;
                self.pane = Pane::Output;
                self.scroll.set_offset(Default::default());
                if let Some(focus) = self.output_tab_focus.as_ref()
                {
                    focus.focus(window, cx);
                }
                OutputView::watch(self, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 결과의 미적용 편집이 있는 경우 다른 작업을 열어 덮어쓰지 않는다.
    pub(in crate::workspace) fn open_job_result(&mut self, run: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.results.as_deref().is_some_and(ResultView::has_edit_draft)
        {
            self.error = Some("결과 화면의 편집 초안을 저장하거나 취소한 뒤 다른 해석을 여십시오.".to_owned());
            cx.notify();
            return;
        }
        match ResultView::open_completed_job(&self.project, run, &self.scroll, window, cx)
        {
            Ok(results) =>
            {
                let focus = results.opened_job_focus();
                self.results = Some(results);
                self.pane = Pane::Results;
                self.scroll.set_offset(Default::default());
                self.error = None;
                focus.focus(window, cx);
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }
}
