//! @brief 봉인 원본, 보존 출력과 별도 재검수의 식별자 및 해시를 표시한다.

use super::*;

impl OutputView
{
    /// @brief 고정할 저장 개정과 목록에서 고른 스냅샷은 서로 다른 명령이다.
    pub(super) fn sources(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        let current = self.context["project_name"].as_str().unwrap_or("현재 프로젝트");
        let dirty = project.saved_revision() != project.head();
        let offset = offset(&self.context,"snapshot_offset");
        let line = |snapshot: &Value|
        {
            let title = snapshot["description"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("봉인 스냅샷");
            let since = date(&snapshot["sealed_at"]);
            format!("{title} · {since}")
        };
        let mut view = div().flex().flex_col().gap_2().child(section_title("출력 원본").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .child(label("output-current",format!("현재 편집 · {current}")))
            .when(dirty,|view| view.child(label("output-dirty","새 원본을 고정하려면 현재 편집 개정을 저장하십시오.".to_owned())))
            .when(!dirty,|view| view.child(self.panels.source_button(28, control("output-seal","저장 개정 고정",28)
                .on_click(drawing_change(cx,|view,project,_| view.freeze(project))))))
            .child(label("output-source-count",format!("봉인 원본 {}건",self.context["snapshot_total"].as_u64().unwrap_or(0))));
        for (index,snapshot) in rows(&self.context["snapshots"]).iter().enumerate()
        {
            let selected = self.snapshot.as_ref().is_some_and(|row| row["snapshot_id"] == snapshot["snapshot_id"]);
            let snapshot = snapshot.clone();
            let order = 29 + index as isize;
            let button = choice(format!("output-snapshot-{index}"), line(&snapshot), selected, order);
            let action = command(button, cx, move |view, project, cx|
            {
                if !view.snapshot.as_ref().is_some_and(|old| same_snapshot(old, &snapshot))
                    && let Some(focus) = view.pending_pin_focus(cx)
                {
                    return Ok(Some(focus));
                }
                view.pick_snapshot(project, snapshot.clone(), offset)?;
                Ok(None)
            });
            view = view.child(self.panels.source_button(order, action));
        }
        view.child(div().flex().flex_wrap().gap_2()
            .when(offset > 0,|line| line.child(self.panels.source_button(54, control("output-snapshot-back","이전 원본",54)
                .on_click(action(cx,move |view,project,_| view.read_context(project,offset.saturating_sub(25)))))))
            .when_some(self.context["snapshot_next_offset"].as_u64(),|line,next| line.child(self.panels.source_button(55,
                control("output-snapshot-more","다음 원본",55).on_click(action(cx,move |view,project,_| view.read_context(project,next as usize)))))))
    }

    /// @brief 현재 형식의 이력을 열 때만 기록을 조회하고 기존 편집 초안은 유지한다.
    pub(super) fn records(&self, cx: &mut Context<Workspace>) -> Div
    {
        let start = offset(&self.history,"offset");
        let mut records = div().flex().flex_col().gap_2().border_t_1().border_color(rgb(0xd3dce5)).pt_2()
            .child(section_title("보존 출력").text_sm().bg(rgb(0xf4f7fb)).p_2())
            .when(rows(&self.history["items"]).is_empty(), |view| view.child(label("output-no-records","보존 출력이 없습니다.".to_owned())));
        for (index,row) in rows(&self.history["items"]).iter().enumerate()
        {
            let id = row["job_id"].as_str().and_then(|value| Uuid::parse_str(value).ok());
            let Some(id) = id else
            {
                continue;
            };
            let name = self.record_title(row);
            let title = format!("{name} · {} · {}",state(&row["state"]),date(&row["created_at"]));
            let order = 80 + index as isize;
            let button = choice(format!("output-record-{index}"), title, row["job_id"] == self.detail["job_id"], order);
            let action = command(button, cx, move |view, project, _|
            {
                let detail = project.export_get(id)?;
                if view.detail["job_id"] != detail["job_id"]
                {
                    view.step.clear();
                }
                view.detail = detail;
                view.details_open = false;
                Ok(Some(view.close_focus.handle()))
            });
            records = records.child(self.panels.source_button(order, action));
        }
        records.child(div().flex().flex_wrap().gap_2()
            .when(start > 0,|line| line.child(self.panels.source_button(106, control("output-record-back","이전 출력",106)
                .on_click(action(cx,move |view,project,_| view.read_history(project,start.saturating_sub(25)))))))
            .when_some(self.history["next_offset"].as_u64(),|line,next| line.child(self.panels.source_button(107,
                control("output-record-more","다음 출력",107).on_click(action(cx,move |view,project,_| view.read_history(project,next as usize)))))))
    }

    /// @brief 제조 출력과 재검수의 동일한 형식 이름을 보존 기록에 표시한다.
    fn record_title(&self, item: &Value) -> String
    {
        if self.mode == Mode::Pcb && let Some(format) = pcb::format_title(self.pcb.format())
        {
            let action = if item["operation_method"] == "export.verify"
            {
                "별도 재검수"
            }
            else
            {
                "출력"
            };
            return format!("{format} {action}");
        }
        item["label"].as_str().unwrap_or("출력").to_owned()
    }

    /// @brief 저장된 검수 범위와 실제 파일 식별자를 표시하며 새 게시를 시작하지 않는다.
    pub(super) fn output_detail(&self, cx: &mut Context<Workspace>) -> Div
    {
        let item = &self.detail;
        let title = self.record_title(item);
        let result = &item["result"];
        let report = &item["report"];
        let step = item["format"] == "step" || result.get("step_schema").is_some();
        let cam = item["profile"] == "rfad.exchange.cam/0.1";
        let drawing = matches!(item["format"].as_str(), Some("svg" | "pdf" | "dxf"))
            || matches!(result["format"].as_str(), Some("svg" | "pdf" | "dxf"));
        let visit = self.visit.id();
        let close = crate::workspace::named_control(format!("output-close-record-{visit}"), "검토 화면으로", 181)
            .accessibility_id("output-close-record");
        let mut view = panel().child(section_title("보존 출력 상세"))
            .child(label("output-detail-state",format!("{title} · {}",state(&item["state"]))))
            .child(self.close_focus.track(command(close, cx, move |view, _, cx|
            {
                if view.visit.id() != visit || view.detail.is_null()
                {
                    return Ok(None);
                }
                view.detail = Value::Null;
                view.details_open = false;
                view.step.clear();
                let focus = if view.mode == Mode::Drawing && view.has_review(cx) && !rows(&view.preview["pages"]).is_empty()
                {
                    Some(view.paper_focus.clone())
                }
                else if view.mode == Mode::Pcb
                {
                    view.pcb_return_focus(cx)
                }
                else if view.snapshot.is_some() && matches!(view.mode, Mode::Drawing | Mode::Step)
                {
                    Some(view.review_focus.handle())
                }
                else
                {
                    None
                };
                Ok(focus)
            })))
            .when_some(self.verify_button(cx),|view,button| view.child(button))
            .when_some(self.pcb_copy_control(cx),|view,controls| view.child(controls));
        if self.mode == Mode::Step
        {
            view = view.child(self.step.record(item, self.details_open, cx));
        }
        if item["state"] == "completed"
        {
            let scope = if step
            {
                if report["verification"]["status"] == "passed_same_kernel"
                {
                    "별도 STEP 형상 재검수 통과 · 동일 OCCT 커널"
                }
                else if report["status"] == "passed_same_kernel"
                {
                    "게시 시 STEP 형상 확인 통과 · 동일 OCCT 커널"
                }
                else
                {
                    "STEP 형상 확인 · 동일 OCCT 커널"
                }
            }
            else if matches!(result["format"].as_str(),Some("kicad_pcb" | "kicad_mod"))
            {
                "KiCad 형상과 프로젝트 원본 대조"
            }
            else if cam
            {
                "Gerber · XNC · Job의 전층 및 완성 치수 대조"
            }
            else if item["format"] == "dxf" || result["format"] == "dxf"
            {
                "DXF 해석형 경계 및 원본 대조"
            }
            else if item["format"] == "pdf" || result["format"] == "pdf"
            {
                "PDF 종이·글꼴·좌표 대조"
            }
            else
            {
                "SVG 좌표 및 원본 대조"
            };
            view = view.child(label("output-detail-scope",scope.to_owned()));
            if drawing
            {
                view = view.child(drawing_evidence(item));
            }
            if cam && report["status"] == "passed_profile"
            {
                let reader = &report["reader"];
                if let (Some(files),Some(holes)) = (reader["files"].as_u64(),reader["holes"].as_u64())
                {
                    view = view.child(label("output-cam-verification",format!("형식 검수 통과 · 제조 파일 {files}개 · 완성 홀과 슬롯 {holes}개")));
                }
            }
            if step && let (Some(bodies), Some(solids)) = (result["body_count"].as_u64(), result["solid_count"].as_u64())
            {
                view = view.child(label("output-step-solids",format!("AP242 · 몸체 {bodies}개 · 솔리드 {solids}개")));
            }
        }
        if let Some(error) = item["error"]["message_ko"].as_str()
        {
            view = view.child(alert("output-record-error",error.to_owned()));
        }
        let artifacts = if let Some(package) = self.job_artifacts()
        {
            view = view.child(package);
            &[][..]
        }
        else
        {
            rows(&result["artifacts"])
        };
        for (index,artifact) in artifacts.iter().enumerate()
        {
            if let Some(name) = artifact["uri"].as_str().and_then(|path| path.rsplit('/').next())
            {
                let bytes = &artifact["bytes"];
                let title = if cam
                {
                    format!("{name} · {} · {bytes} 바이트",pcb::cam_artifact_role(artifact))
                }
                else
                {
                    format!("{name} · {bytes} 바이트")
                };
                view = view.child(label(format!("output-artifact-{index}"),title));
            }
        }
        let bodies = report.get("bodies").unwrap_or(&report["verification"]["bodies"]);
        for (index,body) in rows(bodies).iter().enumerate()
        {
            let count = body["solid_count"].as_u64().map_or_else(|| "미정".to_owned(),|number| number.to_string());
            view = view.child(label(format!("output-step-body-{index}"),format!("{} · 솔리드 {count}",
                body["label"].as_str().unwrap_or("출력 바디"))));
        }
        view.child(omissions(&item["omissions"]))
            .child(self.record_evidence(drawing || step || cam || self.mode == Mode::Pcb, cx))
    }

    /// @brief 같은 보존 기록의 단추에서만 상세를 바꾸고 열린 근거의 처음으로 돌아온다.
    fn record_evidence(&self, show_files: bool, cx: &mut Context<Workspace>) -> Div
    {
        let item = &self.detail;
        let result = &item["result"];
        let report = &item["report"];
        let visit = self.visit.id();
        let open = self.details_open;
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            let scroll = workspace.scroll.clone();
            let focus = workspace.edit_output(|view, _|
            {
                if view.visit.id() != visit || view.detail.is_null() || view.details_open != open
                    || !view.evidence_focus.handle().is_rendered(window)
                {
                    return None;
                }
                view.details_open = !open;
                view.evidence_focus.reveal_after_layout(&scroll);
                Some(view.evidence_focus.handle())
            }).flatten();
            if let Some(handle) = focus
            {
                handle.focus(window, cx);
                cx.notify();
            }
        }));
        let click = activate.clone();
        let expand = activate.clone();
        let action = if open { AccessibleAction::Collapse } else { AccessibleAction::Expand };
        let button = control("output-toggle-evidence", "개정과 해시", 182)
            .aria_expanded(open).track_focus(&self.evidence_focus.handle())
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(action, move |_, window, cx| expand(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx));
        let mut evidence = div().id(format!("output-evidence-{visit}")).min_w_0().flex().flex_col().gap_2()
            .child(div().flex().child(button).when_some(self.job_record_origin(), |row, origin|
            {
                row.flex_wrap().gap_2().items_center().child(label("pcb-job-evidence-origin",origin))
            }))
            .when(open, |view| view
                .child(label("output-record-revision",format!("개정 {}",item["snapshot"]["revision_id"].as_str().unwrap_or("미기록"))))
                .child(label("output-record-manifest",format!("매니페스트 SHA-256 {}",
                    item["manifest_sha256"].as_str().or_else(|| result["source_manifest_sha256"].as_str()).unwrap_or("미기록"))))
                .when_some(result["source_manifest_sha256"].as_str(),|view,digest|
                {
                    view.child(label("output-source-manifest",format!("원래 게시 매니페스트 SHA-256 {digest}")))
                })
                .when_some(item["manifest"]["runtime"]["version"].as_str(),|view,version|
                {
                    view.child(label("output-step-runtime-version",format!("OCCT 작업자 {version}")))
                })
                .when_some(report["verification"]["reader"].as_str(),|view,reader|
                {
                    view.child(label("output-step-reader",format!("별도 읽기 도구 {reader}")))
                }));
        if open && show_files
        {
            for (index, file) in rows(&result["artifacts"]).iter().enumerate()
            {
                if let (Some(uri), Some(hash)) = (file["uri"].as_str(), file["sha256"].as_str())
                {
                    let name = uri.rsplit('/').next().unwrap_or(uri);
                    evidence = evidence.child(label(format!("output-artifact-sha-{index}"), format!("{name} SHA-256 {hash}")));
                }
            }
        }
        self.evidence_focus.track_input(evidence)
    }
}

/// @brief 저장한 자체 형식 검사와 외부 수신 확인을 별개의 결론으로 표시한다.
pub(super) fn drawing_status(item: &Value) -> (&'static str, &'static str)
{
    let report = if item["report"]["status"].is_string()
    {
        &item["report"]
    }
    else
    {
        &item["verification"]
    };
    let verification = match report["status"].as_str()
    {
        Some("passed_profile") => "저장된 형식 검수 통과",
        Some("failed") => "저장된 형식 검수 실패",
        _ => "형식 검수 통과 근거 미기록",
    };
    let recipient = match report["recipient_application_verified"].as_bool()
    {
        Some(true) => "외부 수신 응용 프로그램 검수 확인",
        Some(false) => "외부 수신 응용 프로그램 미검증",
        None => "외부 수신 응용 프로그램 검수 미기록",
    };
    (verification, recipient)
}

/// @brief 보존한 파일 생산자와 검수 판정은 현재 프로그램 버전으로 덮어쓰지 않는다.
fn drawing_evidence(item: &Value) -> Div
{
    let (verification, recipient) = drawing_status(item);
    let result = &item["result"];
    let producer = rows(&result["artifacts"]).iter().find_map(|artifact| artifact["producer"].as_str());
    div().min_w_0().flex().flex_col().gap_1()
        .child(label("output-drawing-verification", verification.to_owned()))
        .child(label("output-drawing-recipient", recipient.to_owned()).bg(rgb(0xfff6e8)).p_1())
        .when_some(producer, |panel, name| panel.child(label("output-drawing-producer", format!("생성 도구 {name}"))))
        .when_some(result["original_job_id"].as_str(), |panel, id|
        {
            panel.child(label("output-drawing-original", format!("원래 게시 작업 {id}")))
        })
}
