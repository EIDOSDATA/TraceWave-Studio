//! @brief 봉인한 정렬의 생성 개정, 원래 자료와 연산 계보를 다시 확인한다.

use super::*;

pub(super) struct History
{
    reference: Value,
    summary: Value,
    page: Value,
    diagnostics: Option<diagnostics::Diagnostics>,
    show_diagnostics: bool,
    previous: AnchoredControl,
    next: AnchoredControl,
}

impl History
{
    fn current_page(&self) -> &Value
    {
        if let Some(diagnostics) = self.diagnostics.as_ref().filter(|_| self.show_diagnostics)
        {
            return &diagnostics.page;
        }
        &self.page
    }

    pub(super) fn properties(&self) -> Div
    {
        let spec = &self.summary["normalized_specification"];
        let rows = array(&spec["operations"]);
        div().flex().flex_col().gap_2()
            .child(status("measurement-alignment-sealed", format!("정렬 기록 SHA-256 {}", text(&self.reference["sha256"]))))
            .children(rows.iter().enumerate().map(|(index, operation)|
            {
                let label = match operation["kind"].as_str()
                {
                    Some("permute_ports") => "포트 순열",
                    Some("renormalize") => "기준 임피던스 재정규화",
                    Some("linear_ri") => "선형 RI 보간",
                    _ => "연산 미정",
                };
                status(format!("measurement-alignment-operation-{index}"), format!("{}단계 {label}", index + 1))
            }))
            .child(status("measurement-alignment-acceptance", "정렬 계보 보존 · 실측 일치 판정 보류".to_owned()))
    }

    pub(super) fn render(&self, open_focus: &FocusHandle, cx: &mut Context<Workspace>) -> Div
    {
        let source = self.summary["source"].clone();
        let origin = &self.summary["input"]["pin"]["dataset_sha256"];
        let record = &self.summary["input"]["record"];
        let page = self.current_page();
        let offset = page["offset"].as_u64().unwrap_or(0);
        let total = page["total"].as_u64().unwrap_or(0);
        let mut panel = div().flex().flex_col().gap_2().child(section_title("정렬 이력"))
            .child(status("measurement-alignment-summary",format!("{} · 생성 개정 {}",
                text(&self.summary["name"]),text(&self.reference["revision_id"]))))
            .child(status("measurement-alignment-origin",format!("원래 복소 자료 SHA-256 {}",text(origin))))
            .when(!record.is_null(), |panel| panel.child(status("measurement-alignment-original-record",
                format!("원래 측정 기록 {} · SHA-256 {}",text(&record["id"]),text(&record["sha256"])))))
            .child(status("measurement-alignment-reason",
                format!("정렬 사유 {}",text(&self.summary["normalized_specification"]["reason"]))))
            .child(div().flex().flex_wrap().gap_2()
                .child(command(control("measurement-alignment-open", "정렬 파생 결과 열기", 47).track_focus(open_focus),
                    cx, move |view, project|
                    {
                        view.tab = Tab::Network;
                        view.select(project, source.clone());
                        view.chart_handle()
                    }))
                .child(command(control("measurement-alignment-back", "측정 기록으로 돌아가기", 48), cx, |view, _|
                {
                    let records = &mut view.measurement;
                    let history = records.alignment.history.take()?;
                    records.notice = None;
                    if array(&records.page["alignments"]).iter().any(|row| row["record_ref"] == history.reference)
                    {
                        return Some(records.navigation.alignment_history.remember(&history.reference));
                    }
                    records.entry_handle()
                })));
        if self.diagnostics.is_some()
        {
            let mut tabs = div().flex().flex_wrap().gap_2();
            let choices = [("measurement-alignment-show-lineage", "표본 계보"),
                ("measurement-alignment-show-diagnostics", "수치 진단")];
            for (index, (id, title)) in choices.into_iter().enumerate()
            {
                let button = selected(control(id, title, 58 + index as isize), title, self.show_diagnostics == (index == 1));
                tabs = tabs.child(command(button, cx, move |view, _|
                {
                    if let Some(history) = &mut view.measurement.alignment.history
                    {
                        history.show_diagnostics = index == 1 && history.diagnostics.is_some();
                        view.measurement.notice = None;
                    }
                    None
                }));
            }
            panel = panel.child(tabs);
        }
        let (title,rows) = if self.show_diagnostics
        {
            let rows = array(&page["diagnostics"]);
            panel = panel.child(diagnostics::diagnostics_table("measurement-alignment-diagnostics",rows,offset as usize));
            if let Some(digest) = page["artifact"]["sha256"].as_str()
            {
                panel = panel.child(status("measurement-alignment-diagnostics-digest",format!("봉인 진단 SHA-256 {digest}")));
            }
            ("진단",rows.len())
        }
        else
        {
            let rows = array(&page["items"]);
            panel = panel.child(table("measurement-alignment-lineage","봉인한 정렬 표본 계보",
                &["연산","종류","주파수","원래 순번","오른쪽 가중치"],rows.iter().enumerate().map(|(index,row)|
                {
                    let indices = array(&row["source_indices"]).iter().map(Value::to_string).collect::<Vec<_>>().join(", ");
                    (format!("measurement-alignment-lineage-{}",offset as usize + index),vec![number_text(&row["operation"]),
                        text(&row["kind"]).to_owned(),frequency_text(&row["frequency_hz"]),indices,number_text(&row["weight"])])
                }).collect()));
            ("계보",rows.len())
        };
        let start = if rows > 0
        {
            offset + 1
        }
        else
        {
            0
        };
        let (previous, next_label) = if self.show_diagnostics
        {
            ("이전 진단", "다음 진단")
        }
        else
        {
            ("이전 계보", "다음 계보")
        };
        panel.child(status("measurement-alignment-page", format!("{title} {start}~{}행 · 총 {total}행", offset + rows as u64)))
            .child(div().flex().gap_2()
                .when(offset > 0, |row| row.child(control("measurement-alignment-prev",previous,60)
                    .track_focus(&self.previous.focus).anchor_scroll(Some(self.previous.anchor.clone()))
                    .on_click(cx.listener(move |workspace, _, window, cx|
                    {
                        page_lineage(workspace,(offset as usize).saturating_sub(HISTORY_PAGE),false,window,cx);
                    }))))
                .when_some(page["next_offset"].as_u64(), |row, next| row.child(control("measurement-alignment-next",next_label,61)
                    .track_focus(&self.next.focus).anchor_scroll(Some(self.next.anchor.clone()))
                    .on_click(cx.listener(move |workspace, _, window, cx| page_lineage(workspace,next as usize,true,window,cx))))))
    }
}

/// @brief 목록의 고정 참조로만 이력을 열고 실패 시 원래 목록을 유지한다.
pub(super) fn list(items: &Value, navigation: &Navigation, cx: &mut Context<Workspace>) -> Div
{
    let rows = array(items);
    let mut buttons = div().flex().flex_wrap().gap_2();
    for (index, row) in rows.iter().enumerate()
    {
        let reference = row["record_ref"].clone();
        let title = format!("{} 정렬 계보 열기", text(&row["name"]));
        let button = named_control(format!("measurement-alignment-history-{index}"), title, 100 + index as isize);
        let button = trigger(button, cx, move |workspace, window, cx|
        {
            let scroll = workspace.scroll.clone();
            let next = workspace.update_results(|view, project|
            {
                let measurement = &mut view.measurement;
                measurement.alignment.history = open_history(project, &reference, &mut measurement.notice, &scroll, window, cx);
                measurement.alignment.history.as_ref().map(|_| measurement.alignment.open_focus.clone())
            }).flatten();
            if next.is_some()
            {
                workspace.scroll.set_offset(Default::default());
            }
            focus(next, window, cx);
        });
        buttons = buttons.child(navigation.alignment_history.attach(&row["record_ref"], button));
    }
    div().flex().flex_col().gap_2().when(!rows.is_empty(), |panel|
    {
        panel.child(section_title("측정 정렬 이력")).child(buttons)
    })
}

pub(super) fn open_history(project: &Project, reference: &Value, notice: &mut Option<(String,bool)>, scroll: &ScrollHandle,
    window: &mut Window, cx: &mut Context<Workspace>) -> Option<History>
{
    let outcome: Result<History> = (||
    {
        let summary = section(project,reference,"summary",0)?;
        let diagnostics = diagnostics::Diagnostics::open(project,&summary)?;
        Ok(History {reference:reference.clone(),summary,page:section(project,reference,"lineage",0)?,diagnostics,show_diagnostics:false,
            previous:AnchoredControl::new(60,scroll,window,cx),next:AnchoredControl::new(61,scroll,window,cx)})
    })();
    match outcome
    {
        Ok(history) =>
        {
            *notice = None;
            Some(history)
        }
        Err(error) =>
        {
            *notice = Some((error.to_string(),true));
            None
        }
    }
}

fn page_lineage(workspace: &mut Workspace, offset: usize, forward: bool, window: &mut Window, cx: &mut Context<Workspace>)
{
    let next = workspace.update_results(|view, project|
    {
        let measurement = &mut view.measurement;
        let history = measurement.alignment.history.as_mut()?;
        let diagnosis = history.diagnostics.as_mut().filter(|_| history.show_diagnostics);
        let outcome = if let Some(diagnostics) = diagnosis.as_ref()
        {
            diagnostics.read(project,offset)
        }
        else
        {
            section(project,&history.reference,"lineage",offset)
        };
        match outcome
        {
            Ok(page) =>
            {
                let button = if page["next_offset"].is_number() && (forward || offset == 0)
                {
                    &history.next
                }
                else
                {
                    &history.previous
                };
                if let Some(diagnostics) = diagnosis
                {
                    diagnostics.page = page;
                }
                else
                {
                    history.page = page;
                }
                measurement.notice = None;
                Some((button.focus.clone(),button.anchor.clone()))
            }
            Err(error) =>
            {
                measurement.notice = Some((error.to_string(),true));
                None
            }
        }
    }).flatten();
    if let Some((handle,anchor)) = next
    {
        reveal_focus(handle.clone(),anchor,window,cx);
        focus(Some(handle),window,cx);
    }
    else
    {
        cx.notify();
    }
}

fn section(project: &Project, reference: &Value, section: &str, offset: usize) -> Result<Value>
{
    let revision = identity(&reference["revision_id"])?;
    let id = identity(&reference["id"])?;
    let digest = reference["sha256"].as_str().ok_or(Error::Integrity("정렬 이력의 SHA-256이 없습니다."))?;
    project.read_measurement_history(revision,id,digest,&json!({"collection":"alignments","section":section,"offset":offset,"limit":HISTORY_PAGE}))
}
