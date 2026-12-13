//! @brief PCB 원문의 파일, 대응, 후보 및 보존 기록 탭을 표시한다.

use super::*;

const FORMATS: &[(&str,&str)] = &[("kicad_pcb","KiCad 보드"),("kicad_mod","KiCad 풋프린트"),
    ("gerber_x2","Gerber X2"),("gerber_job","Gerber Job"),("xnc","XNC 드릴"),
    ("ipc2581_revc","IPC-2581C"),("odbpp_zip","ODB++ ZIP")];

impl ImportView
{
    pub(in crate::workspace) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let tabs = [(Tab::Files,"pcb-import-tab-files","원문 파일"),(Tab::Mapping,"pcb-import-tab-mapping","층과 넷 대응"),
            (Tab::Review,"pcb-import-tab-review","후보와 손실 확인"),(Tab::Source,"pcb-import-tab-source","보존 원문")];
        let mut bar = div().id("pcb-import-tabs").flex().flex_wrap().gap_2().role(Role::TabList);
        for (tab,id,title) in tabs
        {
            bar = bar.child(button(id,title,31,cx,move |workspace,cx| {
                workspace.pcb_import.as_mut().expect("열린 탭").tab(tab);
                workspace.watch_pcb_import(cx);
                Ok(())
            }).role(Role::Tab).aria_selected(self.tab == tab).when(self.tab == tab,|row| row.bg(rgb(0xdceaf8))));
        }
        let content = match self.tab
        {
            Tab::Files => self.files(cx),
            Tab::Mapping => self.mapping(cx),
            Tab::Review => self.review(cx),
            Tab::Source => self.sources(),
        };
        let mut footer = div().w_full().flex().flex_wrap().gap_2()
            .child(button("pcb-import-close","닫고 설계로 돌아가기",90,cx,|workspace,_| {
                workspace.pcb_import = None;
                Ok(())
            }));
        if project.head() != project.saved_revision()
        {
            footer = footer.child(button("pcb-import-save","미저장 개정 저장",89,cx,|workspace,_| workspace.finish_edit()));
        }
        if self.tab == Tab::Review && self.review.as_ref().is_some_and(|review| review.result["can_apply"] == true
            && review.input["expected_revision"] == json!(project.head()))
        {
            footer = footer.child(button("pcb-import-apply","검토한 원문을 설계에 적용",80,cx,|workspace,cx| workspace.apply_pcb_import(cx)));
        }
        div().id("pcb-import-dialog").role(Role::Dialog).aria_label("PCB 및 CAM 원문 가져오기")
            .track_focus(&self.title_focus).w_full().flex().flex_col().flex_1().min_h_0().gap_3().p_3()
            .child(crate::heading("pcb-import-title","PCB 및 CAM 원문 가져오기".into()))
            .child(bar)
            .child(div().id("pcb-import-scroll").role(Role::TabPanel).flex_1().min_h_0().w_full().pr_2()
                .overflow_y_scroll().track_scroll(&self.scroll).child(content))
            .when_some(self.error.clone(),|pane,error| pane.child(alert("pcb-import-error",error)))
            .when(!self.receipt.is_null(),|pane| {
                let state = if project.head() == project.saved_revision() {"저장됨"} else {"미저장"};
                pane.child(label("pcb-import-applied",format!("설계 적용 완료 · {state}")))
            })
            .child(footer)
    }

    fn files(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut formats = div().flex().flex_wrap().gap_2();
        for &(format,title) in FORMATS
        {
            formats = formats.child(self.format_button(format,title,cx));
        }
        let mut panel = section().child(label("pcb-import-format-label","지원 형식".to_owned())).child(formats)
            .child(button("pcb-import-vendor-toggle",if self.show_vendors {"제조사 예제 닫기"} else {"제조사 예제 열기"},39,cx,
                |workspace,_| {
                    let import = workspace.pcb_import.as_mut().expect("열린 형식 보기");
                    import.show_vendors = !import.show_vendors;
                    Ok(())
                }));
        if self.show_vendors
        {
            let mut vendors = div().flex().flex_wrap().gap_2();
            for row in items(&self.context["vendor_patterns"])
            {
                let key = string(&row["format"]);
                let title = crate::core_display::caption(key, string(&row["label"]));
                vendors = vendors.child(self.format_button(key, title, cx));
            }
            panel = panel.child(vendors);
        }
        if let Some(format) = &self.format
        {
            if let Some(card) = items(&self.context["vendor_patterns"]).find(|row| row["format"] == format.as_str())
            {
                let description = crate::core_display::caption(format, string(&card["description"]));
                panel = panel.child(label("pcb-import-vendor-info", description.to_owned()))
                    .child(label("pcb-import-vendor-source",format!("공식 원문 {}",string(&card["source_url"]))));
            }
            if self.choosing.is_none() && !self.parsing()
            {
                panel = panel.child(button("pcb-import-choose-files","원문 파일 선택",42,cx,|workspace,cx| {
                    workspace.choose_pcb_files(cx);
                    Ok(())
                }));
            }
        }
        if self.choosing.is_some()
        {
            panel = panel.child(label("pcb-import-choosing","파일 선택 또는 원문 확인 중".to_owned()));
        }
        let mut history = section().child(label("pcb-import-files-history","이 프로젝트의 원문".to_owned()));
        for (index,row) in items(&self.context["uploads"]).enumerate()
        {
            let id = uuid(&row["upload_id"]);
            let state = if row["applied_revision"].is_string() {"설계 적용"} else {receive_state(&row["status"])};
            let stamp = row["created_at"].as_i64().and_then(Project::output_timestamp).map(|time| format!(" · {time}")).unwrap_or_default();
            let title = format!("{} · {state}{stamp}",string(&row["label"]));
            let Ok(id) = id else {continue;};
            history = history.child(button(format!("pcb-import-upload-{index}"),title,45,cx,move |workspace,cx| {
                workspace.pcb_import.as_mut().expect("열린 원문 보기").select(&workspace.project,id)?;
                workspace.watch_pcb_import(cx);
                Ok(())
            }).aria_selected(self.upload == Some(id)));
        }
        if self.upload.is_some()
        {
            panel = panel.child(self.transfer_status(cx));
        }
        panel.child(history)
    }

    fn format_button(&self, id: &str, name: &str, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let selected = self.format.as_deref() == Some(id);
        let format = id.to_owned();
        button(format!("pcb-import-format-{id}"),name.to_owned(),38,cx,move |workspace,_| {
            let import = workspace.pcb_import.as_mut().expect("열린 형식 보기");
            if import.choosing.is_none()
            {
                import.format = Some(format.clone());
            }
            Ok(())
        }).aria_selected(selected).when(selected,|row| row.bg(rgb(0xdceaf8)))
    }

    fn transfer_status(&self, cx: &mut Context<Workspace>) -> Div
    {
        let state = if self.details["applied_revision"].is_string()
        {
            "설계 적용 완료"
        }
        else
        {
            parse_state(&self.details["parse_state"])
        };
        let mut panel = section().child(label("pcb-import-read-state",state.to_owned()));
        for (index,file) in items(&self.details["files"]).enumerate()
        {
            panel = panel.child(label(format!("pcb-import-file-{index}"),format!("{} · {} B 수신 · 총 {} B",
                string(&file["path"]),file["received"],file["bytes"])));
        }
        if let Some(message) = self.details["error"]["message_ko"].as_str()
        {
            panel = panel.child(alert("pcb-import-read-error", crate::core_display::message(message).to_owned()));
        }
        if self.parsing()
        {
            panel = panel.child(button("pcb-import-cancel-read","읽기 취소",47,cx,|workspace,_| {
                let import = workspace.pcb_import.as_mut().expect("열린 진행 보기");
                if let Some(id) = import.upload
                {
                    import.details = workspace.project.cancel_desktop_pcb_import(id)?;
                }
                Ok(())
            }));
        }
        panel
    }

    fn mapping(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = section();
        if !self.ready()
        {
            return panel.child(label("pcb-import-mapping-required","읽기를 마친 미적용 원문을 원문 파일 탭에서 선택하십시오.".to_owned()));
        }
        let sources = &self.details["mapping_sources"];
        if sources["manufacturing_profile_available"] == true
        {
            let flags = [("outline_only","기판 외곽과 절삭만 대응",true),
                ("include_contacts","패드·관통 홀 포함",count(&sources["contact_count"]) > 0),
                ("adopt_stack","원문 적층 두께 적용",count(&sources["stack_count"]) > 0),
                ("include_components","실장 위치 포함",count(&sources["component_count"]) > 0),
                ("include_regions","채움 동박 포함",count(&sources["region_count"]) > 0)];
            let mut choices = div().flex().flex_wrap().gap_2();
            for (flag,title,available) in flags
            {
                if available
                {
                    choices = choices.child(toggle(format!("pcb-import-option-{flag}"),title,self.flags.contains(flag),51,cx,
                        move |workspace,_| {
                            let import = workspace.pcb_import.as_mut().expect("열린 제조 항목");
                            if !import.flags.remove(flag)
                            {
                                import.flags.insert(flag);
                                if flag == "outline_only"
                                {
                                    import.flags.remove("include_contacts");
                                    import.flags.remove("include_regions");
                                }
                                else if matches!(flag,"include_contacts" | "include_regions")
                                {
                                    import.flags.remove("outline_only");
                                }
                            }
                            import.review = None;
                            Ok(())
                        }));
                }
            }
            panel = panel.child(choices);
        }
        if !self.profile_only()
        {
            panel = panel.child(self.layers(cx)).child(self.nets(cx));
        }
        if self.placement_needed()
        {
            let mut placement = section().child(label("pcb-import-placement-heading","원문 배치".to_owned()));
            for field in &self.position
            {
                placement = placement.child(field.clone());
            }
            if self.details["format"] == "kicad_mod"
            {
                placement = placement.child(toggle("pcb-import-placement-bottom","하면 배치",self.bottom,69,cx,|workspace,_| {
                    let import = workspace.pcb_import.as_mut().expect("열린 원문 배치");
                    import.bottom = !import.bottom;
                    import.review = None;
                    Ok(())
                }));
            }
            panel = panel.child(placement);
        }
        panel
    }

    fn layers(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = section();
        for (index,row) in self.selected_sources("layers").enumerate()
        {
            let source = string(&row["source"]);
            let label_text = string(&row["label"]);
            let role = string(&row["role"]);
            let title = format!("원문 층 {label_text} · {}",if self.layers.contains_key(source) {"대응함"} else {"미대응"});
            let mut choices = div().flex().flex_wrap().gap_2();
            let targets = if role == "conductor" {&self.context["layers"]} else {&self.context["artwork_layers"]};
            for (target_index,target) in items(targets).filter(|target| target["role"] == role && (role == "conductor"
                || target["side"] == row["side"] && target["use_state"] == "used")).enumerate()
            {
                let id = string(&target["id"]).to_owned();
                let selected = self.layers.get(source) == Some(&id);
                let source = source.to_owned();
                let title = format!("{label_text} → {}",string(&target["name"]));
                choices = choices.child(button(format!("pcb-import-layer-{index}-{target_index}"),title,56,cx,move |workspace,_| {
                    let import = workspace.pcb_import.as_mut().expect("열린 층 대응");
                    import.layers.insert(source.clone(),id.clone());
                    import.review = None;
                    Ok(())
                }).aria_selected(selected).when(selected,|row| row.bg(rgb(0xdceaf8))));
            }
            panel = panel.child(label(format!("pcb-import-layer-source-{index}"),title)).child(choices);
        }
        panel
    }

    fn nets(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = section();
        for (index,row) in self.selected_sources("nets").enumerate()
        {
            let source = string(&row["source"]);
            let name = string(&row["label"]);
            let title = format!("원문 넷 {name} · {}",if self.nets.contains_key(source) {"대응함"} else {"미대응"});
            let targets = items(&self.context["nets"]).map(|net| (Some(string(&net["id"])),string(&net["name"])));
            let mut choices = div().flex().flex_wrap().gap_2();
            for (target_index,(target,destination)) in std::iter::once((None,"미연결")).chain(targets).enumerate()
            {
                let target = target.map(str::to_owned);
                let selected = self.nets.get(source) == Some(&target);
                let source = source.to_owned();
                let title = format!("{name} → {destination}");
                choices = choices.child(button(format!("pcb-import-net-{index}-{target_index}"),title,59,cx,move |workspace,_| {
                    let import = workspace.pcb_import.as_mut().expect("열린 넷 대응");
                    import.nets.insert(source.clone(),target.clone());
                    import.review = None;
                    Ok(())
                }).aria_selected(selected).when(selected,|row| row.bg(rgb(0xdceaf8))));
            }
            panel = panel.child(label(format!("pcb-import-net-source-{index}"),title)).child(choices);
        }
        panel
    }

    fn review(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = section();
        if !self.ready()
        {
            return panel.child(label("pcb-import-review-required","읽기를 마친 미적용 원문을 선택하십시오.".to_owned()));
        }
        for (index,loss) in items(&self.details["mapping_sources"]["losses"]).enumerate()
        {
            let id = string(&loss["id"]).to_owned();
            let message = format!("손실 확인 · {}", crate::core_display::message(string(&loss["message"])));
            panel = panel.child(toggle(format!("pcb-import-loss-{index}"),message,self.losses.contains(&id),72,cx,
                move |workspace,_| {
                    let import = workspace.pcb_import.as_mut().expect("열린 손실 확인");
                    if !import.losses.remove(&id)
                    {
                        import.losses.insert(id.clone());
                    }
                    import.review = None;
                    Ok(())
                }));
        }
        panel = panel.child(self.reason.clone())
            .child(button("pcb-import-preview","후보 검토",75,cx,|workspace,cx| workspace.review_pcb_import(cx)));
        if let Some(review) = &self.review
        {
            for (index,issue) in items(&review.result["issues"]).enumerate()
            {
                let message = crate::core_display::message(string(&issue["message_ko"]));
                panel = panel.child(alert(format!("pcb-import-review-issue-{index}"), message.to_owned()));
            }
            if review.result["can_apply"] == true
            {
                panel = panel.child(toggle("pcb-import-before","현재 도형 보기",self.show_before,77,cx,|workspace,_| {
                    let import = workspace.pcb_import.as_mut().expect("열린 후보");
                    import.show_before = !import.show_before;
                    Ok(())
                })).child(crate::board_scene::comparison_drawing_named(&review.result["before_scene"],&review.result["scene"],
                    self.show_before,"pcb-import-candidate-scene"));
                for (index,row) in items(&review.result["changes"]).enumerate()
                {
                    panel = panel.child(label(format!("pcb-import-change-{index}"),format!("{} · {} → {}",
                        string(&row["label"]),string(&row["before_display"]),string(&row["after_display"]))));
                }
                panel = panel.child(label("pcb-import-review-stack",string(&review.result["conditions"]["stackup"]).to_owned()));
            }
        }
        panel
    }

    fn sources(&self) -> Div
    {
        let mut panel = section();
        for (index,source) in items(&self.details["result"]["source_files"]).enumerate()
        {
            let artifact = &source["artifact"];
            panel = panel.child(label(format!("pcb-import-sealed-file-{index}"),format!("{} · {} B · SHA-256 {}",
                string(&source["path"]),artifact["bytes"],string(&artifact["sha256"]))));
        }
        let report = &self.details["result"]["report"];
        if report.is_object()
        {
            panel = panel.child(label("pcb-import-report",format!("봉인 읽기 보고서 · {} B · SHA-256 {}",
                report["bytes"],string(&report["sha256"]))));
        }
        if self.upload.is_some()
        {
            panel = panel.child(label("pcb-import-manufacture-state","제조 검증과 물리 검증 미확립".to_owned()));
        }
        panel
    }
}

fn section() -> Div
{
    div().w_full().flex().flex_col().gap_2()
}

fn alert(id: impl Into<SharedString>, message: String) -> Stateful<Div>
{
    let id = id.into();
    div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).text_color(rgb(0xa02824)).child(message)
}

fn toggle(id: impl Into<SharedString>, title: impl Into<SharedString>, selected: bool, index: isize,
    cx: &mut Context<Workspace>, action: impl Fn(&mut Workspace,&mut Context<Workspace>) -> Result<()> + 'static) -> Stateful<Div>
{
    let title: SharedString = title.into();
    let text = if selected {format!("{title} · 선택됨")} else {format!("{title} · 선택 안 됨")};
    button(id,text,index,cx,action).aria_selected(selected).when(selected,|row| row.bg(rgb(0xdceaf8)))
}

fn button(id: impl Into<SharedString>, title: impl Into<SharedString>, index: isize,
    cx: &mut Context<Workspace>, action: impl Fn(&mut Workspace,&mut Context<Workspace>) -> Result<()> + 'static) -> Stateful<Div>
{
    let id = id.into();
    let title = title.into();
    let activate = Rc::new(move |workspace: &mut Workspace,cx: &mut Context<Workspace>| {
        let error = action(workspace,cx).err().map(|error| error.to_string());
        if let Some(import) = &mut workspace.pcb_import
        {
            import.error = error;
        }
        cx.notify();
    });
    let click = activate.clone();
    div().id(id.clone()).accessibility_id(id).role(Role::Button).aria_label(title.clone()).tab_index(index).cursor_pointer()
        .rounded(px(4.)).px_2().py_1().border_1().border_color(rgb(0x8298aa)).bg(rgb(0xf8fafc))
        .focus(|style| style.border_color(rgb(0x125ca5))).hover(|style| style.bg(rgb(0xdceaf8))).child(title)
        .on_click(cx.listener(move |workspace,_,_,cx| click(workspace,cx)))
        .on_key_down(cx.listener(move |workspace,event: &gpui::KeyDownEvent,_,cx| {
            if matches!(event.keystroke.key.as_str(),"enter" | "space")
            {
                cx.stop_propagation();
                activate(workspace,cx);
            }
        }))
}

fn count(value: &Value) -> u64
{
    value.as_u64().unwrap_or(0)
}

fn parse_state(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("queued") => "봉인됨 · 읽기 대기",
        Some("running") => "봉인됨 · 읽는 중",
        Some("cancel_requested") => "읽기 취소 요청됨",
        Some("cancelled") => "읽기 취소 · 원문 보존",
        Some("failed" | "interrupted") => "읽기 중단 · 원문 보존",
        Some("completed") => "읽기 완료 · 설계 미적용",
        _ => "설계 미적용",
    }
}

fn receive_state(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("uploading") => "전송 중",
        Some("sealed") => "원문 봉인",
        Some("abandoned") => "전송 종료",
        _ => "미정",
    }
}
