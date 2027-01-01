//! @brief 봉인 원본 단위로 근거를 탐색하고 작업 식별자가 일치하는 사본만 선택한다.

use super::*;

impl OutputView
{
    /// @brief 페이지 이동은 선택을 유지하고 새 기록이 생긴 경우 검토와 공유 확인만 해제한다.
    pub(in crate::output_view) fn refresh_handoff_evidence(&mut self, project: &Project, start: usize) -> Result<()>
    {
        let form = &mut self.handoff;
        if form.kind == Kind::Handoff && let Some(snapshot) = &self.snapshot
        {
            let page = project.handoff_evidence_query(&json!({"snapshot": pin(snapshot), "kinds": [],
                "records": [], "offset": start, "limit": PAGE}))?;
            if !form.evidence.is_null() && form.evidence["index_hash"] != page["index_hash"]
            {
                if form.request.is_some()
                {
                    return Err(Error::Conflict("근거가 변경됐습니다. 원래 발행 요청을 먼저 확인하십시오."));
                }
                form.rights = false;
                form.invalidate();
                form.notice = Some(("근거 목록이 변경됐습니다. 사본 선택을 다시 확인하십시오.".to_owned(), true));
            }
            form.inspected = None;
            form.evidence = page;
        }
        Ok(())
    }

    /// @brief 근거 선택과 상세 열기는 서로 다른 명령이며 목록 끝에서 페이지를 바꿀 수 있다.
    pub(super) fn render_handoff_evidence(&self, cx: &mut Context<Workspace>) -> Div
    {
        let form = &self.handoff;
        if self.snapshot.is_none()
        {
            return div().child(label("handoff-source-required", "보고서에 사용할 고정 원본을 먼저 선택하십시오.".to_owned()));
        }
        let start = offset(&form.evidence, "offset");
        let total = offset(&form.evidence, "total");
        let entries = rows(&form.evidence["items"]);
        let title = format!("인계 근거 {}~{}번 · 총 {total}건", (start + 1).min(total), start + entries.len());
        let heading = group("handoff-evidence-list", title.clone()).child(section_title(title).text_sm());
        let mut list = div().min_w_0().flex().flex_col().gap_1().child(form.focus.evidence.track_section(heading));
        for (index, row) in entries.iter().take(PAGE).enumerate()
        {
            list = list.child(form.evidence_row(index, row, cx));
        }
        let buttons = div().flex().flex_wrap().gap_1()
            .when(start > 0, |buttons| buttons.child(page_button(
                control("handoff-evidence-back", "이전 근거", 148), start.saturating_sub(PAGE), cx)))
            .when_some(form.evidence["next_offset"].as_u64(), |buttons, next| buttons.child(page_button(
                control("handoff-evidence-more", "다음 근거", 149), next as usize, cx)));
        div().min_w_0().flex().flex_col().gap_1()
            .child(list.child(buttons))
            .when_some(form.inspected.as_ref(), |panel, detail| panel.child(detail.render(form, cx)))
    }
}

impl HandoffView
{
    /// @brief 화면의 순번으로 원문을 찾지 않고 종류와 식별자를 함께 비교한다.
    fn evidence_row(&self, index: usize, row: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let identity = json!({"kind": row["kind"], "id": row["id"]});
        let included = self.selected.contains(&identity);
        let name = exchange::name(row);
        let registered = row["kind"] != "snapshot"
            && (row["artifact"].is_object() || !rows(&row["detail"]["artifacts"]).is_empty());
        let output = row["kind"] == "output" && matches!(row["name"].as_str(), Some("export.build" | "export.verify"));
        let mut item = div().min_w_0().flex().items_center().flex_wrap().gap_1().text_sm()
            .border_b_1().border_color(rgb(0xd5deea)).pb_1()
            .child(div().w(px(78.)).child(kind_label(&row["kind"]).to_owned()))
            .child(label(format!("handoff-evidence-name-{index}"), name.clone()).flex_1().min_w(px(110.)))
            .child(div().child(evidence_status(&row["status"]).to_owned()));
        if registered && self.ready().is_ok()
        {
            let title = if included
            {
                "포함 해제"
            }
            else
            {
                "사본 포함"
            };
            let button = choice(format!("handoff-evidence-{index}"), title.to_owned(), included, 124 + 2 * index as isize)
                .aria_label(format!("{name} {title}"));
            let key = identity.clone();
            item = item.child(self.buttons.include[index].track(command(button, cx, move |view, _, _|
            {
                view.require_draft(Kind::Handoff)?;
                let form = &mut view.handoff;
                form.ready()?;
                form.find_evidence(index, &key)?;
                toggle(&mut form.selected, &key)?;
                form.rights = false;
                form.invalidate();
                form.buttons.include[index].reveal_after_layout(&form.buttons.page);
                Ok(None)
            })));
        }
        if output
        {
            let open = self.inspected.as_ref().is_some_and(|detail| detail.index == index);
            let button = choice(format!("handoff-evidence-detail-{index}"), "출처".to_owned(), open, 125 + 2 * index as isize)
                .aria_label(format!("{name} · 작업 {} 출처", text_value(&row["id"]))).aria_expanded(open);
            item = item.child(self.focus.detail[index].track(command(button, cx, move |view, project, _|
            {
                view.require_draft(Kind::Handoff)?;
                let form = &mut view.handoff;
                form.inspected = None;
                let row = form.find_evidence(index, &identity)?;
                form.inspected = Some(exchange::Exchange::load(project, index, row, &form.evidence)?);
                Ok(Some(form.focus.inspector.handle()))
            })));
        }
        item
    }

    /// @brief 이전 페이지의 늦게 도착한 명령이 같은 위치의 다른 자료를 변경하지 못하게 한다.
    fn find_evidence(&self, index: usize, identity: &Value) -> Result<&Value>
    {
        rows(&self.evidence["items"]).get(index)
            .filter(|row| row["kind"] == identity["kind"] && row["id"] == identity["id"])
            .ok_or(Error::Conflict("인계 근거 행이 달라졌습니다. 다시 선택하십시오."))
    }
}

/// @brief 다른 페이지의 기존 선택을 보존하고 계약의 항목 상한을 넘기지 않는다.
pub(super) fn toggle(selected: &mut Vec<Value>, identity: &Value) -> Result<()>
{
    if let Some(index) = selected.iter().position(|item| item == identity)
    {
        selected.remove(index);
    }
    else
    {
        if selected.len() >= 64
        {
            return Err(Error::Resource("인계 근거 사본은 최대 64개입니다."));
        }
        selected.push(identity.clone());
    }
    Ok(())
}

/// @brief 다음 또는 이전 페이지를 성공적으로 읽은 뒤 새 목록의 처음에 초점을 둔다.
fn page_button(button: Stateful<Div>, start: usize, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    command(button, cx, move |view, project, _|
    {
        view.require_draft(Kind::Handoff)?;
        view.refresh_handoff_evidence(project, start)?;
        Ok(Some(view.handoff.focus.evidence.handle()))
    })
}

/// @brief 보고서의 종류별 한글 이름을 표시한다.
pub(super) fn kind_label(value: &Value) -> &str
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

/// @brief 완료한 작업과 제작·실측의 검증 결과를 구분한다.
pub(super) fn evidence_status(value: &Value) -> &str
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
