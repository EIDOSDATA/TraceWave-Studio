//! @brief 봉인한 PCB의 출력 종류와 미리보기 층을 분리해 관리한다.

mod cam;
mod controls;
mod copy;
mod drill;
mod evidence;
mod job;
mod layers;
mod mapping;
mod navigation;
mod selection;
#[cfg(test)]
mod tests;

use super::*;
use selection::Choices;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab
{
    KiCad,
    Gerber,
    Drill,
    Job,
}

const TABS: [(&str, &str, Tab); 4] = [
    ("pcb-kicad", "KiCad", Tab::KiCad),
    ("pcb-gerber", "Gerber", Tab::Gerber),
    ("pcb-drill", "드릴", Tab::Drill),
    ("pcb-job", "제조 파일 묶음", Tab::Job),
];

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

/// @brief Gerber·드릴·Job은 한 묶음의 서로 다른 관점이므로 검토 형식은 하나다.
fn format_for(tab: Tab, footprint: bool) -> &'static str
{
    match tab
    {
        Tab::KiCad if footprint => "kicad_mod",
        Tab::KiCad => "kicad_pcb",
        Tab::Gerber | Tab::Drill | Tab::Job => "gerber_job",
    }
}

pub(super) struct State
{
    tab: Tab,
    footprint_mode: bool,
    footprint: Option<Uuid>,
    display: Option<Uuid>,
    tabs: [FocusTarget; 4],
    kinds: [FocusTarget; 2],
    picture: FocusTarget,
    kicad_scope: FocusTarget,
    file_row: FocusTarget,
    locate: FocusTarget,
    layers: Choices,
    owners: Choices,
    job: job::Review,
    drill: drill::Selection,
    saving: Option<(Uuid, Uuid)>,
    copy_status: Option<(Uuid, String, bool)>,
}

impl State
{
    /// @brief 작업대에서 다시 그려도 네 탭과 원본 선택 단추가 같은 초점 대상을 쓴다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            tab: Tab::KiCad,
            footprint_mode: false,
            footprint: None,
            display: None,
            tabs: std::array::from_fn(|i| FocusTarget::new(112 + i as isize, window, cx)),
            kinds: std::array::from_fn(|i| FocusTarget::new(116 + i as isize, window, cx)),
            picture: FocusTarget::new(184, window, cx),
            kicad_scope: FocusTarget::new(230, window, cx),
            file_row: FocusTarget::new(204, window, cx),
            locate: FocusTarget::new(185, window, cx),
            layers: Choices::new(220, window, cx),
            owners: Choices::new(118, window, cx),
            job: job::Review::new(window, cx),
            drill: drill::Selection::new(window, cx),
            saving: None,
            copy_status: None,
        }
    }

    /// @brief 제조 형식이 같더라도 검토 화면의 탭을 구분한다.
    pub(super) fn tab(&self) -> Tab
    {
        self.tab
    }

    /// @brief 현재 형식은 게시 요청과 보존 기록 필터에서 함께 사용한다.
    pub(super) fn format(&self) -> &'static str
    {
        format_for(self.tab, self.footprint_mode)
    }

    /// @brief 작업 영수증을 열 때 다른 형식의 표시 층을 다음 검토로 가져가지 않는다.
    pub(super) fn set_work_format(&mut self, format: &str) -> bool
    {
        let previous = self.format();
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
        if previous != self.format()
        {
            self.clear_display();
        }
        true
    }

    /// @brief 새 봉인본에서는 이전 부품 선택과 표시 층을 재사용하지 않는다.
    pub(super) fn snapshot_changed(&mut self)
    {
        self.footprint = None;
        self.owners.start = 0;
        self.clear_display();
    }

    /// @brief 표시 상태는 검토 형식이나 부품을 바꿀 때만 초기화한다.
    fn clear_display(&mut self)
    {
        self.job.reset();
        self.display = None;
        self.layers.start = 0;
        self.drill.reset();
    }

    /// @brief 단독 풋프린트의 소유자가 정해져야 검토할 수 있다.
    fn ready(&self) -> bool
    {
        self.format() != "kicad_mod" || self.footprint.is_some()
    }

    /// @brief 제조 대상 전체와 화면에서 보고 있는 한 층을 별개의 입력으로 전달한다.
    pub(super) fn review(&self, project: &Project, snapshot: &Value, context: &Value) -> Result<Value>
    {
        self.review_layer(project, snapshot, context, self.display)
    }

    /// @brief 서비스에서 반환한 층 순서와 원래 풋프린트 식별자를 유지한다.
    fn review_layer(&self, project: &Project, snapshot: &Value, context: &Value, display: Option<Uuid>) -> Result<Value>
    {
        let format = self.format();
        let options = match format
        {
            "kicad_pcb" => json!({}),
            "kicad_mod" =>
            {
                let id = self.footprint.ok_or(Error::Schema("봉인 원본에서 내보낼 풋프린트를 선택하십시오."))?;
                json!({"footprint_id":id})
            }
            _ => json!({"layer_ids":context["pcb"]["default_cam_layer_ids"]}),
        };
        project.preview_output_pcb(snapshot, format, &options, display)
    }
}

impl OutputView
{
    /// @brief 형식 변경에 필요한 이력을 먼저 읽어 오류가 나면 기존 입력과 검토를 보존한다.
    fn select_pcb_tab(&mut self, tab: Tab, footprint: bool, project: &Project) -> Result<()>
    {
        let format = format_for(tab, footprint);
        if self.pcb.format() != format
        {
            let history = project.export_list(&json!({"offset":0,"format":format}))?;
            self.history = history;
            self.invalidate();
            self.pcb.clear_display();
        }
        self.pcb.tab = tab;
        self.pcb.footprint_mode = footprint;
        Ok(())
    }

    /// @brief 검토와 일치하는 대상의 도형을 받은 뒤에만 표시 층을 바꾼다.
    fn display_pcb_layer(&mut self, project: &Project, layer: Uuid) -> Result<()>
    {
        let source = self.snapshot.as_ref().ok_or(Error::Schema("표시할 고정 원본을 선택하십시오."))?;
        if self.mode != Mode::Pcb || !self.detail.is_null() || self.preview["format"] != self.pcb.format()
            || !same_snapshot(source, &self.preview["snapshot"]) || !layers::available(&self.preview, layer)
        {
            return Err(Error::Conflict("해당 층이 현재 봉인 원본의 교환 검토에 없습니다."));
        }
        if uuid(&self.preview["pcb_preview"]["view_layer_id"]) == Some(layer)
        {
            return Ok(());
        }
        let next = self.pcb.review_layer(project, source, &self.context, Some(layer))?;
        if !layers::same_review(&self.preview, &next, layer)
        {
            return Err(Error::Conflict("표시 층의 원본과 제조 조건이 기존 검토와 다릅니다."));
        }
        self.pcb.display = Some(layer);
        self.preview = next;
        Ok(())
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

/// @brief 원본 UUID가 없으면 임의의 대체 식별자를 만들지 않는다.
fn uuid(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|value| Uuid::parse_str(value).ok())
}
