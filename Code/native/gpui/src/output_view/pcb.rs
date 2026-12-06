//! @brief PCB/CAM의 네 관점에서 같은 봉인 원본과 검토 상태를 표시한다.

use super::*;

#[derive(Clone,Copy,PartialEq,Eq)]
enum Tab
{
    KiCad,
    Gerber,
    Drill,
    Job,
}

const TABS: [(&str,&str,Tab);4] = [("pcb-kicad","KiCad",Tab::KiCad),("pcb-gerber","Gerber",Tab::Gerber),
    ("pcb-drill","드릴",Tab::Drill),("pcb-job","Job / 묶음",Tab::Job)];

/// @brief 제조 형식의 화면 이름을 교환 검토와 보존 기록에 맞춘다.
pub(super) fn format_title(format: &str) -> Option<&'static str>
{
    match format
    {
        "kicad_pcb" => Some("KiCad 보드"),
        "kicad_mod" => Some("KiCad 풋프린트"),
        "gerber_job" => Some("Gerber · XNC · Job"),
        _ => None,
    }
}

pub(super) struct State
{
    tab: Tab,
    footprint_mode: bool,
    footprint: Option<Uuid>,
    display: Option<Uuid>,
    saving: Option<(Uuid,Uuid)>,
    copy_status: Option<(Uuid,String,bool)>,
}

impl State
{
    pub(super) fn new() -> Self
    {
        Self {tab:Tab::KiCad,footprint_mode:false,footprint:None,display:None,saving:None,copy_status:None}
    }

    pub(super) fn format(&self) -> &'static str
    {
        match self.tab
        {
            Tab::KiCad if self.footprint_mode => "kicad_mod",
            Tab::KiCad => "kicad_pcb",
            Tab::Gerber | Tab::Drill | Tab::Job => "gerber_job",
        }
    }

    /// @brief 재실행된 원래 발행의 형식과 보존 출력 목록을 맞춘다.
    pub(super) fn set_work_format(&mut self, format: &str) -> bool
    {
        match format
        {
            "kicad_pcb" | "kicad_mod" =>
            {
                self.tab = Tab::KiCad;
                self.footprint_mode = format == "kicad_mod";
            }
            "gerber_job" if self.tab == Tab::KiCad => self.tab = Tab::Gerber,
            "gerber_job" => (),
            _ => return false,
        }
        true
    }

    pub(super) fn snapshot_changed(&mut self)
    {
        self.footprint = None;
        self.display = None;
    }

    fn ready(&self) -> bool
    {
        self.format() != "kicad_mod" || self.footprint.is_some()
    }

    /// @brief 제조 파일의 대응은 서비스가 반환한 전체 선택 목록으로 고정한다.
    pub(super) fn review(&self, project: &Project, snapshot: &Value, context: &Value) -> Result<Value>
    {
        let format = self.format();
        let options = match format
        {
            "kicad_pcb" => json!({}),
            "kicad_mod" =>
            {
                let footprint = self.footprint.ok_or(Error::Schema("봉인 원본에서 내보낼 풋프린트를 선택하십시오."))?;
                json!({"footprint_id":footprint})
            }
            _ => json!({"layer_ids":context["pcb"]["default_cam_layer_ids"]}),
        };
        project.preview_output_pcb(snapshot,format,&options,self.display)
    }
}

impl OutputView
{
    /// @brief 탭 전환은 출력 형식이 달라질 때만 종전 검토를 닫는다.
    fn select_pcb_tab(&mut self, value: Tab, project: &Project) -> Result<()>
    {
        let before = self.pcb.format();
        self.pcb.tab = value;
        if self.pcb.format() != before
        {
            self.invalidate();
            self.pcb.display = None;
            self.read_history(project,0)?;
        }
        Ok(())
    }

    fn select_footprint_mode(&mut self, project: &Project, enabled: bool) -> Result<()>
    {
        if self.pcb.footprint_mode != enabled
        {
            self.pcb.footprint_mode = enabled;
            self.pcb.display = None;
            self.invalidate();
            self.read_history(project,0)?;
        }
        Ok(())
    }

    /// @brief 표시 층 변경이 같은 원본·파일 순서의 검토 해시에 결합돼 있는지 확인한다.
    fn display_pcb_layer(&mut self, project: &Project, layer: Uuid) -> Result<()>
    {
        let source = self.snapshot.as_ref().ok_or(Error::Schema("표시할 고정 원본을 선택하십시오."))?;
        let before = self.pcb.display.replace(layer);
        let result = self.pcb.review(project,source,&self.context).and_then(|review| {
            if review["review_hash"] != self.preview["review_hash"] || review["pages"].as_array().is_none_or(Vec::is_empty)
            {
                return Err(Error::Conflict("선택한 층의 화면을 원래 검토와 연결할 수 없습니다."));
            }
            Ok(review)
        });
        match result
        {
            Ok(review) => self.preview = review,
            Err(error) =>
            {
                self.pcb.display = before;
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) fn manufacturing_basis(&self) -> Div
    {
        let coordinate = match self.pcb.format()
        {
            "kicad_mod" => "풋프린트 로컬 원점 · mm",
            _ => "기판 원점 · mm",
        };
        let verified = !self.detail.is_null() && self.detail["verification"]["status"] == "passed_profile";
        let receiver = self.detail["verification"]["recipient_application_verified"] == true;
        div().flex().flex_col().gap_2()
            .when(self.pcb.tab == Tab::Gerber, |basis| basis.child(label(
                "pcb-gerber-profile",
                format!("Gerber X2 · {}", self.preview["profile"].as_str().unwrap_or("검토 전")),
            )))
            .when(self.pcb.tab == Tab::Drill, |basis| basis.child(label(
                "pcb-drill-profile",
                format!("XNC / Excellon · {}", self.preview["profile"].as_str().unwrap_or("검토 전")),
            )))
            .child(label("pcb-origin",coordinate.to_owned()))
            .child(label("pcb-view-direction","위에서 본 실제 좌표 · 1:1".to_owned()))
            .child(label("pcb-profile-status",if verified {"파일 독립 읽기 통과"} else {"파일 독립 읽기 기록 미선택"}.to_owned()))
            .child(label("pcb-recipient-status",if receiver {"수신 프로그램 검수 완료"} else {"수신 프로그램 검수 미확립"}.to_owned()))
    }

    pub(super) fn manufacturing(&self, cx: &mut Context<Workspace>) -> Div
    {
        let title = match self.pcb.tab
        {
            Tab::KiCad => "KiCad 교환",
            Tab::Gerber => "Gerber 교환",
            Tab::Drill => "드릴 교환",
            Tab::Job => "제조 Job",
        };
        let mut contents = panel().child(section_title(title))
            .child(div().flex().flex_wrap().gap_1().children(TABS.into_iter().enumerate().map(|(index,(id,name,item))| {
                tab(id,name,112+index as isize,self.pcb.tab == item)
                    .on_click(action(cx,move |view,project,_| view.select_pcb_tab(item,project)))
            })));
        if self.pcb.tab == Tab::KiCad
        {
            contents = contents.child(self.kicad_selection(cx));
        }
        contents = contents.child(div().flex().flex_wrap().gap_2()
            .when(self.snapshot.is_some() && self.pcb.ready(),|line| line.child(control("output-review","교환 내용 검토",183)
                .on_click(action(cx,|view,project,cx| view.review(project,cx)))))
            .when_some(self.publish_button(cx),|line,button| line.child(button)));
        if !self.has_review(cx)
        {
            let tip = if self.snapshot.is_none() {"출력에 사용할 봉인 원본을 선택하십시오."}
                else if !self.pcb.ready() {"내보낼 풋프린트를 선택하십시오."}
                else {"교환 내용 검토에서 실제 포함과 파일 대응을 확인하십시오."};
            return contents.child(label("pcb-review-required",tip.to_owned()));
        }
        for (index,issue) in rows(&self.preview["issues"]).iter().enumerate()
        {
            if let Some(message) = issue["message_ko"].as_str()
            {
                contents = contents.child(alert(format!("pcb-issue-{index}"),message.to_owned()));
            }
        }
        if self.preview["pcb_preview"].is_null()
        {
            return contents;
        }
        match self.pcb.tab
        {
            Tab::KiCad => contents.child(self.pcb_picture(cx)).child(omissions(&self.preview["omissions"])),
            Tab::Gerber => contents.child(self.pcb_picture(cx))
                .child(label("pcb-gerber-evidence", "외부 파일은 명시 형상과 속성을 담습니다. 급전과 편집 조건은 원본 조건 파일에 보존합니다.".to_owned()))
                .child(omissions(&self.preview["omissions"])),
            Tab::Drill => contents.child(self.drill_rows()),
            Tab::Job => contents.child(self.job_rows()).child(omissions(&self.preview["omissions"])),
        }
    }

    fn kicad_selection(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut section = div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_1()
                .child(tab("pcb-board","KiCad 보드",116,!self.pcb.footprint_mode)
                    .on_click(action(cx,|view,project,_| view.select_footprint_mode(project,false))))
                .child(tab("pcb-footprint","단독 풋프린트",117,self.pcb.footprint_mode)
                    .on_click(action(cx,|view,project,_| view.select_footprint_mode(project,true)))));
        if !self.pcb.footprint_mode || self.snapshot.is_none()
        {
            return section;
        }
        let owners = rows(&self.context["pcb"]["footprints"]);
        if owners.is_empty()
        {
            section = section.child(label("pcb-footprints-empty","고정 원본에 선언된 풋프린트가 없습니다.".to_owned()));
        }
        for (index,row) in owners.iter().enumerate()
        {
            let Some(id) = uuid(&row["id"]) else
            {
                continue;
            };
            let name = row["name"].as_str().unwrap_or("풋프린트");
            section = section.child(choice(format!("pcb-footprint-{index}"),name.to_owned(),self.pcb.footprint == Some(id),118+index as isize)
                .on_click(action(cx,move |view,_,_| {
                    if view.pcb.footprint != Some(id)
                    {
                        view.pcb.footprint = Some(id);
                        view.pcb.display = None;
                        view.invalidate();
                    }
                    Ok(())
                })));
        }
        section
    }

    fn pcb_picture(&self, cx: &mut Context<Workspace>) -> Div
    {
        let meta = &self.preview["pcb_preview"];
        let active = uuid(&meta["view_layer_id"]);
        let cam = self.pcb.tab == Tab::Gerber;
        let files = rows(&self.preview["desktop_cam"]["job"]["FilesAttributes"]);
        let heading = if cam {"원본 층 · 파일 역할 · 생성 파일 · 상태"} else {"원본 층 · 대상 층 · 포함 상태"};
        let mut table = div().flex().flex_col().gap_1().min_w(px(250.)).flex_1()
            .child(label("pcb-layer-heading",heading.to_owned()));
        for (index,row) in rows(&meta["layers"]).iter().enumerate()
        {
            let Some(id) = uuid(&row["id"]) else
            {
                continue;
            };
            let name = row["name"].as_str().unwrap_or("원본 층");
            let target = row["target_label"].as_str().unwrap_or(if cam {"생성 파일 없음"} else {"지정 없음"});
            let status = match row["state"].as_str()
            {
                Some("not_used") => "사용 안 함",
                Some("unknown") => "사용 미정",
                _ => "포함",
            };
            let file = files.iter().find(|file| file["Path"] == target);
            let title = if let Some(file) = file
            {
                let (role, polarity) = cam_file_attributes(file);
                format!("{name} · {role} · {target} · {polarity} · {status}")
            }
            else
            {
                format!("{name} · {target} · {status}")
            };
            if row["selected"] == true
            {
                table = table.child(choice(format!("pcb-layer-{index}"),title,active == Some(id),220+index as isize)
                    .on_click(action(cx,move |view,project,_| view.display_pcb_layer(project,id))));
            }
            else
            {
                table = table.child(label(format!("pcb-layer-unused-{index}"),title));
            }
        }
        if cam && let Some(file) = files.iter().find(|file| file["Path"] == "outline.gbr")
        {
            let (role,polarity) = cam_file_attributes(file);
            table = table.child(label("pcb-gerber-outline",format!("기판 외곽 · {role} · outline.gbr · {polarity} · 포함")));
        }
        let mut result = div().flex().flex_wrap().gap_3().items_start().child(table);
        if let Some(page) = rows(&self.preview["pages"]).first()
        {
            let label = rows(&page["viewports"]).first().and_then(|viewport| viewport["label"].as_str())
                .filter(|name| !name.trim().is_empty()).unwrap_or("봉인 원본의 PCB 미리보기");
            result = result.child(div().id("pcb-preview-area").anchor_scroll(Some(self.paper_anchor.clone()))
                .flex_1().min_w(px(260.))
                .child(paper::preview_panel(Rc::new(page.clone()),label.to_owned(),"pcb-preview-image",238.,
                    Some(&self.paper_focus))));
        }
        result
    }

    fn drill_rows(&self) -> Div
    {
        let drills = rows(&self.preview["desktop_cam"]["drills"]);
        let mut view = div().flex().flex_col().gap_1()
            .child(label("pcb-drill-heading","원본 객체 · 도금 · 공구 · 완성 치수 · 출력 파일 역할".to_owned()))
            .when(drills.is_empty(),|view| view.child(label("pcb-drill-empty","고정 원본에 드릴 객체가 없습니다.".to_owned())));
        for (index,row) in drills.iter().enumerate()
        {
            let name = row["name"].as_str().unwrap_or("홀");
            let state = match row["plating"].as_str()
            {
                Some("plated") => "도금 PTH",
                Some("unplated") => "비도금 NPTH",
                _ => "도금 미정",
            };
            let tool = mm(&row["tool_diameter_mm"]);
            let complete = if row["kind"] == "capsule"
            {
                format!("폭 {}, 전체 길이 {}",mm(&row["finished_width_mm"]),mm(&row["finished_length_mm"]))
            }
            else
            {
                format!("완성 지름 {}",mm(&row["finished_diameter_mm"]))
            };
            let wall = if row["plating"] == "plated" {format!(" · 도금 두께 {}",mm(&row["plating_thickness_mm"]))} else {String::new()};
            let output = &row["output"];
            let file = output["file"].as_str().map_or_else(|| "생성 파일 미확정".to_owned(), |file| {
                let function = output["function"].as_str().unwrap_or("역할 미정");
                let width = mm(&output["finished_width_mm"]);
                format!("{file} · {function} · XNC 치수 {width}")
            });
            view = view.child(label(format!("pcb-drill-row-{index}"),
                format!("{name} · {state} · 공구 {tool} · {complete}{wall} · {file}")));
        }
        view.child(label("pcb-drill-dimensions",
            "XNC에 완성 지름과 슬롯 폭을 기록합니다. 원본의 공구 지름과 도금 두께는 조건 파일에 보존합니다.".to_owned()))
            .child(omissions(&self.preview["omissions"]))
    }


    /// @brief 보존한 원래 발행에서만 검증 사본 저장 동작을 연다.
    pub(super) fn pcb_copy_control(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let id = uuid(&self.detail["job_id"])?;
        if self.mode != Mode::Pcb || self.detail["operation_method"] != "export.build"
            || self.detail["state"] != "completed" || self.detail["verification"]["status"] != "passed_profile"
        {
            return None;
        }
        let mut area = div().flex().flex_col().gap_2();
        if self.pcb.saving.is_none()
        {
            area = area.child(control("pcb-save-copy","검증 사본 ZIP 저장",190)
                .on_click(cx.listener(move |workspace,_,_,cx| begin_pcb_copy(workspace,id,cx))));
        }
        else if self.pcb.saving.is_some_and(|(_,owner)| owner == id)
        {
            area = area.child(label("pcb-save-copy-progress","제조 검증 사본을 저장하는 중입니다.".to_owned()));
        }
        if let Some((_,text,error)) = self.pcb.copy_status.as_ref().filter(|(owner,_,_)| *owner == id)
        {
            if *error
            {
                area = area.child(alert("pcb-save-copy-error",text.clone()));
            }
            else
            {
                area = area.child(div().id("pcb-save-copy-status").accessibility_id("pcb-save-copy-status")
                    .role(Role::Status).aria_label(text.clone()).text_sm().child(text.clone()));
            }
        }
        Some(area)
    }

    fn job_rows(&self) -> Div
    {
        let job = &self.preview["desktop_cam"]["job"];
        let files = rows(&job["FilesAttributes"]);
        let mut section = div().flex().flex_col().gap_1().child(label("pcb-job-heading","파일 · 제조 역할 · 극성".to_owned()));
        if files.is_empty()
        {
            return section.child(label("pcb-job-review-blocked","이 원본의 제조 파일 목록을 확정하지 못했습니다.".to_owned()));
        }
        section = section.child(label("pcb-job-planned",
            format!("생성 전 · 제조 파일 {}개와 검증·원본 자료 3개 예정",files.len()+1)));
        if let (Some(width),Some(height)) = (job["GeneralSpecs"]["Size"]["X"].as_f64(),job["GeneralSpecs"]["Size"]["Y"].as_f64())
        {
            section = section.child(label("pcb-job-board-size",format!("기판 {width} × {height} mm · 도체층 {}개 · 기판 원점",
                job["GeneralSpecs"]["LayerNumber"].as_u64().unwrap_or_default())));
        }
        for (index,row) in files.iter().enumerate()
        {
            let path = row["Path"].as_str().unwrap_or("파일 이름 미정");
            let (role, polarity) = cam_file_attributes(row);
            section = section.child(label(format!("pcb-cam-file-{index}"),format!("{path} · {role} · {polarity}")));
        }
        section.child(label("pcb-cam-job-file","fabrication.gbrjob · 전층 제조 Job과 적층".to_owned()))
            .child(label("pcb-cam-sidecar","sidecar.json · 고정 원본 및 사용자 편집값".to_owned()))
            .child(label("pcb-cam-validation","validation.json · 파일 읽기 검수 기록".to_owned()))
            .child(label("pcb-cam-manifest","manifest.json · 원본과 포함 파일의 해시".to_owned()))
    }
}

/// @brief 파일 등록에 기록된 역할만 제조 묶음의 보존 상세에 표시한다.
pub(super) fn cam_artifact_role(artifact: &Value) -> &'static str
{
    match artifact["role"].as_str()
    {
        Some("fabrication_geometry") => "Gerber 형상",
        Some("drill") => "XNC 드릴",
        Some("job") => "제조 Job",
        Some("source") => "고정 원본",
        Some("verification") => "검수 보고서",
        Some("manifest") => "매니페스트",
        _ => "역할 미기록",
    }
}

/// @brief 같은 Job 자료의 파일 역할과 극성을 Gerber 및 묶음에서 보여 준다.
fn cam_file_attributes(file: &Value) -> (&str,&str)
{
    let role = file["FileFunction"].as_str().unwrap_or("역할 미정");
    let polarity = match file["FilePolarity"].as_str()
    {
        Some("Positive") => "양 극성",
        Some("Negative") => "음 극성",
        _ => "극성 미정",
    };
    (role,polarity)
}

/// @brief 선택한 원래 발행의 검증 바이트를 Windows 저장 선택기로 넘긴다.
fn begin_pcb_copy(workspace: &mut Workspace, owner: Uuid, cx: &mut Context<Workspace>)
{
    let pending = workspace.edit_output(|view,project| {
        if view.pcb.saving.is_some() || uuid(&view.detail["job_id"]) != Some(owner)
        {
            return None;
        }
        let digest = view.detail["manifest_sha256"].as_str()?;
        match project.desktop_pcb_copy(owner,digest)
        {
            Ok(copy) =>
            {
                let token = Uuid::new_v4();
                view.pcb.saving = Some((token,owner));
                view.pcb.copy_status = None;
                Some((token,copy))
            }
            Err(error) =>
            {
                view.pcb.copy_status = Some((owner,error.to_string(),true));
                None
            }
        }
    }).flatten();
    let Some((token,copy)) = pending else
    {
        cx.notify();
        return;
    };
    let receiver = cx.prompt_for_new_path(std::path::Path::new(""),Some(copy.file_name()));
    cx.spawn(async move |entity,cx| {
        let (message,failed) = match receiver.await
        {
            Ok(Ok(Some(path))) => cx.background_executor().spawn(async move {
                match copy.save_to(&path)
                {
                    Ok(()) => (format!("제조 검증 사본을 저장했습니다. {}",path.display()),false),
                    Err(error) => (error.to_string(),true),
                }
            }).await,
            Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"),true),
            _ => ("제조 검증 사본 저장을 취소했습니다.".to_owned(),false),
        };
        let _ = entity.update(cx,|workspace,cx| {
            workspace.edit_output(|view,_| {
                if view.pcb.saving == Some((token,owner))
                {
                    view.pcb.saving = None;
                    view.pcb.copy_status = Some((owner,message,failed));
                }
            });
            cx.notify();
        });
    }).detach();
    cx.notify();
}

fn uuid(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|value| Uuid::parse_str(value).ok())
}

fn mm(value: &Value) -> String
{
    let Some(amount) = value.as_f64() else
    {
        return "미정".to_owned();
    };
    let text = format!("{amount:.6}");
    format!("{} mm",text.trim_end_matches('0').trim_end_matches('.'))
}
