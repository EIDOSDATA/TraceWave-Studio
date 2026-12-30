//! @brief 검사 원문 조회·실행과 선택한 행의 복사·편집·기판 이동을 처리한다.

use super::{ClipboardItem, Context, CopyKind, Entry, PAGE, RULE_INCLUSIONS, RowKey, RuleResults,
    ScrollAnchor, TargetBandView, Uuid, Value, Window, Workspace, check_location, conductors, related_input, report, text};

impl RuleResults
{
    /// @brief 현재 열려 있는 검사 표에서 선택한 원문과 행이 그대로인지 확인한다.
    fn selection(&self, key: &RowKey) -> Option<(Entry<'_>, &Value)>
    {
        if !self.open || self.editor.is_some()
        {
            return None;
        }
        let entry = self.entry()?;
        let page = entry.page(self.include_passed, self.offset, self.selected.as_deref())?;
        entry.matches(page.selected, key).then_some((entry, page.selected))
    }
}

impl Workspace
{
    /// @brief 앱을 다시 열거나 같은 목표에 재진입할 때도 저장 목록을 새로 읽는다.
    pub(in crate::workspace::target_band) fn open_rule_results(&mut self, from_constraints: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != crate::workspace::Pane::TargetBand || self.has_input_review()
            || self.rule_results.as_ref().is_some_and(|results| results.editor.is_some())
        {
            return;
        }
        let target = self.target_band.as_ref().and_then(TargetBandView::selected);
        let results = self.rule_results.get_or_insert_with(|| RuleResults::new(ScrollAnchor::for_handle(self.scroll.clone()), cx));
        results.open = true;
        results.from_constraints = from_constraints;
        results.target = target;
        results.reload(&self.project);
        self.scroll.set_offset(Default::default());
        if self.project.head() == self.project.saved_revision()
        {
            results.run.focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 닫으면 진입한 목표 또는 기판 제약 화면으로 돌아간다.
    pub(super) fn close_rule_results(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != crate::workspace::Pane::TargetBand || self.has_input_review()
        {
            return;
        }
        if let Some(results) = &mut self.rule_results && results.open && results.editor.is_none()
        {
            results.open = false;
            self.scroll.set_offset(Default::default());
            if let Some(band) = &self.target_band
            {
                let focus = band.constraints.as_ref().filter(|_| results.from_constraints)
                    .map_or(&band.rule_results_focus, |rules| &rules.results_focus);
                focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 범위를 바꾸면 해당 범위의 원문만 읽고 검사는 실행하지 않는다.
    pub(super) fn select_rule_results_scope(&mut self, scope: usize, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
            && results.open && results.editor.is_none() && scope < RULE_INCLUSIONS.len()
        {
            results.scope = scope;
            results.reload(&self.project);
            cx.notify();
        }
    }

    /// @brief 저장된 설계만 검사하고 결과를 다시 검증한 뒤 표시한다.
    pub(super) fn run_rule_results(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
            && results.open && results.editor.is_none() && self.project.head() == self.project.saved_revision()
        {
            let saved = self.project.saved_revision();
            let result = self.project.desktop_check_saved_design_rules(saved, results.target, RULE_INCLUSIONS[results.scope].0);
            results.reload(&self.project);
            results.error = result.err().map(|error| error.to_string());
            if results.error.is_none() && results.entry().is_some()
            {
                results.table.focus(window, cx);
                results.reveal(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 보고서가 손상된 경우에도 이웃 검사로 돌아올 수 있도록 탐색 초점을 유지한다.
    pub(super) fn show_rule_report(&mut self, source: &str, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
            && results.open && results.editor.is_none()
            && results.history.move_from(&self.project, source, index)
        {
            let (_, count) = results.history.position();
            results.reset_rows();
            if index == 0
            {
                results.newer.focus(window, cx);
            }
            else if index + 1 == count
            {
                results.older.focus(window, cx);
            }
            results.reveal(window, cx);
            cx.notify();
        }
    }

    /// @brief 이전 보고서나 페이지에서 늦게 도착한 선택은 무시한다.
    pub(super) fn select_rule_row(&mut self, key: &RowKey, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
            && results.open && results.editor.is_none()
            && let Some(entry) = results.entry()
            && let Some(page) = entry.page(results.include_passed, results.offset, results.selected.as_deref())
            && let Some(row) = page.rows.iter().find(|row| entry.matches(row, key))
        {
            // 선택만 바뀌면 현재 행의 키보드 초점을 유지하고 이전 상세 명령만 만료한다.
            let changed = page.selected["id"] != row["id"];
            results.selected = Some(text(&row["id"]).to_owned());
            if changed
            {
                results.selection_request = Uuid::new_v4();
            }
            results.copied = None;
            results.error = None;
            results.reveal(window, cx);
            cx.notify();
        }
    }

    /// @brief 페이지 이동 시 이전 원문의 행 선택이나 복사 성공 표시를 남기지 않는다.
    pub(super) fn page_rule_results(&mut self, key: &RowKey, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
            && results.open && results.editor.is_none()
            && let Some(entry) = results.entry()
            && let Some(page) = entry.page(results.include_passed, results.offset, results.selected.as_deref())
            && entry.matches(page.selected, key)
        {
            let (start, length) = (page.start, page.count);
            if forward && start + PAGE < length
            {
                results.offset = start + PAGE;
            }
            else if !forward && start > 0
            {
                results.offset = start.saturating_sub(PAGE);
            }
            else
            {
                return;
            }
            results.renew_page();
            results.selected = None;
            results.copied = None;
            results.error = None;
            if results.offset == 0
            {
                results.next.focus(window, cx);
            }
            else if results.offset + PAGE >= length
            {
                results.previous.focus(window, cx);
            }
            results.reveal(window, cx);
            cx.notify();
        }
    }

    /// @brief 이전 검사에서 원문을 복사해도 편집 경로와 현재 설계는 바뀌지 않는다.
    pub(super) fn copy_rule_result(&mut self, key: &RowKey, kind: CopyKind, cx: &mut Context<Self>)
    {
        if let Some(results) = &mut self.rule_results
            && let Some((entry, row)) = results.selection(key)
        {
            let value = match kind
            {
                CopyKind::Summary => Ok(report::copy_text(row, &entry)),
                CopyKind::Original => report::original(row),
            };
            results.copied = None;
            match value
            {
                Ok(text) =>
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    results.copied = Some(kind);
                    results.error = None;
                }
                Err(error) => results.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    /// @brief 선택된 행과 현재 저장 개정의 입력 경로를 다시 대조한다.
    pub(super) fn edit_rule_row(&mut self, key: &RowKey, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some((entry, row)) = self.rule_results.as_ref().and_then(|results| results.selection(key))
            && let Some(revision) = entry.current(self.project.saved_revision(), self.project.head())
            && let Some(input) = related_input(row, &entry)
        {
            self.open_rule_result_input(revision, input, window, cx);
        }
    }

    /// @brief 현재 행이 가리키는 도체와 그 행의 검사점만 기판에서 선택한다.
    pub(super) fn locate_rule_result(&mut self, key: &RowKey, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some((entry, row)) = self.rule_results.as_ref().and_then(|results| results.selection(key)) else
        {
            return;
        };
        let Some(revision) = entry.current(self.project.saved_revision(), self.project.head()) else
        {
            return;
        };
        if !conductors(row, entry.report).any(|(candidate, _)| candidate == id)
        {
            return;
        }
        let point = check_location(row);
        let error = self.locate_checked_conductor(revision, id, window, cx);
        if error.is_none()
        {
            self.board_edit.mark_checked_location(revision, id, point);
        }
        if let Some(results) = &mut self.rule_results
        {
            if error.is_none()
            {
                results.renew_page();
            }
            results.error = error;
            if results.error.is_some()
            {
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}
