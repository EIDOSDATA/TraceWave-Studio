//! @brief 복소 자료 원문과 CSV 열 대응을 검토하고 저장 개정에 등록한다.

use gpui::{Context, Div, FocusHandle, PathPromptOptions, Window, div, prelude::*};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{Error, NetworkFileFormat, Project, SelectedCsvColumns, SelectedNetworkFile};
use uuid::Uuid;

use super::{Tab, array, status, table};
use super::network::{impedance, sample_state, scalar};
use crate::workspace::{FocusTarget, Workspace, control, section_title};

const ROWS_PER_PAGE: usize = 4;

mod csv_editor;
mod navigation;
mod panel;
mod ports;
mod properties;
mod preview;
mod review;

#[cfg(test)]
mod tests;

use navigation::Pager;
use review::ReviewState;

/// @brief 함께 등록할 측정 기록에서도 같은 파일·검토 해시·편집 명령을 사용한다.
pub(super) struct Draft
{
    source: Rc<SelectedNetworkFile>,
    file: Rc<SelectedNetworkFile>,
    matrix: tracewave_core::SelectedNetworkReview,
    original: Value,
    links: ports::Links,
    channel: [usize; 2],
    format: ImportFormat,
    review: Value,
    interpretation: Value,
    command: Uuid,
    offset: usize,
    mapping_offset: usize,
    invalidated: bool,
}

/// @brief 결과 원본 선택과 무관하게 가져오기의 대기·검토·등록 상태를 유지한다.
pub(super) struct ImportView
{
    pending: Option<Uuid>,
    draft: Option<Draft>,
    csv_file: Option<Rc<SelectedNetworkFile>>,
    csv_editor: Option<csv_editor::CsvEditor>,
    port_editor: Option<ports::Editor>,
    ports_focus: FocusTarget,
    channel_focus: [FocusTarget; 2],
    registered: Option<Value>,
    notice: Option<(String, bool)>,
    rejected: Option<Value>,
    file_focus: FocusTarget,
    csv_focus: FocusTarget,
    mapping_focus: FocusTarget,
    mapping_edit_focus: FocusTarget,
    hdf5_focus: FocusTarget,
    conditions_focus: FocusTarget,
    review_focus: FocusTarget,
    apply_focus: FocusTarget,
    measurement_focus: FocusTarget,
    reset_focus: FocusTarget,
    open_focus: FocusTarget,
    samples: Pager,
    mappings: Pager,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileChoice
{
    Touchstone,
    Csv,
    Columns,
    Hdf5,
}

#[derive(Clone)]
enum ImportFormat
{
    Touchstone,
    Csv(SelectedCsvColumns),
    Hdf5,
}

impl ImportFormat
{
    /// @brief 화면에서 고른 형식과 열 대응을 코어의 가져오기 계약으로 전달한다.
    fn core(&self) -> NetworkFileFormat<'_>
    {
        match self
        {
            Self::Touchstone => NetworkFileFormat::Touchstone,
            Self::Csv(columns) => NetworkFileFormat::Csv(columns),
            Self::Hdf5 => NetworkFileFormat::Hdf5,
        }
    }

    /// @brief 실제로 선택한 파서의 이름을 표시한다.
    fn label(&self) -> &'static str
    {
        match self
        {
            Self::Touchstone => "Touchstone",
            Self::Csv(_) => "CSV",
            Self::Hdf5 => "정규 HDF5",
        }
    }
}

enum Chosen
{
    Source(SelectedNetworkFile),
    Columns(SelectedCsvColumns),
}

impl ImportView
{
    /// @brief 활성화한 탭의 조작 순서대로 초점을 만들고 숨은 항목은 표시될 때만 연결한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            pending: None,
            draft: None,
            csv_file: None,
            csv_editor: None,
            port_editor: None,
            ports_focus: FocusTarget::new(47, window, cx),
            channel_focus: [48, 48].map(|index| FocusTarget::new(index, window, cx)),
            registered: None,
            notice: None,
            rejected: None,
            file_focus: FocusTarget::new(40, window, cx),
            csv_focus: FocusTarget::new(41, window, cx),
            mapping_focus: FocusTarget::new(42, window, cx),
            mapping_edit_focus: FocusTarget::new(43, window, cx),
            hdf5_focus: FocusTarget::new(44, window, cx),
            conditions_focus: FocusTarget::new(47, window, cx),
            review_focus: FocusTarget::new(48, window, cx),
            apply_focus: FocusTarget::new(51, window, cx),
            measurement_focus: FocusTarget::new(52, window, cx),
            reset_focus: FocusTarget::new(53, window, cx),
            open_focus: FocusTarget::new(54, window, cx),
            samples: Pager::new(49, window, cx),
            mappings: Pager::new(45, window, cx),
        }
    }

    /// @brief 결과 없음 화면의 바로가기도 열린 CSV 편집기로 돌아간다.
    pub(super) fn source_focus(&self) -> FocusHandle
    {
        self.entry_handle().unwrap_or_else(|| self.file_focus.handle())
    }

    /// @brief 열린 파일 선택창으로 전환된 동안에는 결과 탭에서 초점을 빼앗지 않는다.
    pub(super) fn entry_handle(&self) -> Option<FocusHandle>
    {
        if self.pending.is_some()
        {
            return None;
        }
        if let Some(editor) = &self.port_editor
        {
            return Some(editor.refocus());
        }
        if let Some(editor) = &self.csv_editor
        {
            return Some(editor.refocus());
        }
        if self.registered.is_some() && self.draft.is_none() && self.csv_file.is_none()
        {
            return Some(self.open_focus.handle());
        }
        Some(self.origin_focus())
    }

    /// @brief 검토를 시작한 파일 선택으로 돌아간다.
    fn origin_focus(&self) -> FocusHandle
    {
        match self.draft.as_ref().map(|draft| &draft.format)
        {
            Some(ImportFormat::Hdf5) => self.hdf5_focus.handle(),
            Some(ImportFormat::Csv(_)) => self.csv_focus.handle(),
            None if self.csv_file.is_some() => self.csv_focus.handle(),
            _ => self.file_focus.handle(),
        }
    }

    /// @brief 대기 중인 선택과 열 편집을 포함해 닫기 전 보호할 자료를 확인한다.
    pub(super) fn has_draft(&self) -> bool
    {
        self.pending.is_some() || self.draft.is_some() || self.csv_file.is_some()
    }

    /// @brief 등록 가능한 검토만 시료·교정 기록 편집기로 넘긴다.
    pub(super) fn take_measurement_import(&mut self) -> Option<Draft>
    {
        if self.pending.is_none() && self.csv_editor.is_none() && self.port_editor.is_none() && self.rejected.is_none()
            && self.draft.as_ref().is_some_and(Draft::eligible)
        {
            self.csv_file = None;
            return self.draft.take();
        }
        None
    }

    /// @brief 기록 작성을 취소해도 원문과 대응, 검토 표 위치를 다시 사용한다.
    pub(super) fn restore_measurement_import(&mut self, draft: Draft) -> FocusHandle
    {
        self.csv_file = matches!(draft.format,ImportFormat::Csv(_)).then(|| draft.source.clone());
        self.draft = Some(draft);
        self.notice = None;
        self.measurement_focus.handle()
    }

    /// @brief 측정 기록을 열지 못한 이유를 검토 화면에서 알린다.
    pub(super) fn measurement_import_problem(&mut self, message: String)
    {
        self.notice = Some((message,true));
    }
}

/// @brief 기존 열 대응을 복제한 편집기를 열고 첫 입력 칸에 초점을 둔다.
fn open_csv_editor(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let focus = workspace.update_results(|view,_|
    {
        let import = &mut view.import;
        if view.tab != Tab::Import || import.pending.is_some() || import.csv_editor.is_some()
            || import.port_editor.is_some() || import.csv_file.is_none()
        {
            return None;
        }
        let seed = import.draft.as_ref().and_then(|draft| match &draft.format
        {
            ImportFormat::Csv(columns) => Some(columns.clone()),
            _ => None,
        });
        let editor = csv_editor::CsvEditor::new(seed,import.csv_file.as_ref()?,&scroll,window,cx);
        let focus = editor.refocus();
        import.csv_editor = Some(editor);
        Some(focus)
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window,cx);
    }
    cx.notify();
}

impl Draft
{
    /// @brief 명시적으로 통과한 검토와 외부 변경을 구별한다.
    fn eligible(&self) -> bool
    {
        self.review["can_apply"] == true && !self.invalidated
    }

    /// @brief 측정 기록 편집기가 검토 개정과 실제 자료를 확인한다.
    pub(super) fn review(&self) -> &Value
    {
        &self.review
    }

    /// @brief 원본의 파일 이름과 바이트 수, 보존 해시를 얻는다.
    pub(super) fn description(&self) -> (String, &str)
    {
        let (bytes,digest) = self.file.source();
        (format!("{} · {} · {bytes}바이트",self.format.label(),self.file.name()),digest)
    }

    /// @brief 원본과 시료·교정 기록의 동시 등록 후보를 검토한다.
    pub(super) fn preview_measurement(&self, project: &Project, input: &Value) -> tracewave_core::Result<Value>
    {
        project.preview_selected_measurement_import(&self.file,self.format.core(),input)
    }

    /// @brief 해시와 명령을 유지해 동시 등록 후보를 한 번 적용한다.
    pub(super) fn apply_measurement(&self, project: &mut Project, input: &Value, hash: &str, command: Uuid) -> tracewave_core::Result<Value>
    {
        project.apply_selected_measurement_import(&self.file,self.format.core(),input,hash,command)
    }

    /// @brief 동시 등록 후보의 원문·정규 자료 참조와 검토에 사용한 CSV 대응을 보여 준다.
    pub(super) fn combined_review(&self, candidate: &Value) -> Div
    {
        let descriptor = &candidate["descriptor"];
        let anchor = &candidate["record"]["data_anchor"];
        let (description,_) = self.description();
        let samples = descriptor["sample_count"].as_u64().map_or_else(
            || "미정".to_owned(), |count| format!("{count}개"));
        let frequency = descriptor["frequency_min_hz"].as_f64().zip(descriptor["frequency_max_hz"].as_f64()).map_or_else(
            || "미정".to_owned(), |(low,high)| format!("{low}–{high} Hz"));
        let digest = |key: &str| anchor[key]["sha256"].as_str().unwrap_or("미정").to_owned();
        let mut values = vec![
            ("source","원본 파일과 형식",description),
            ("raw","보존 원문 SHA-256",digest("raw")),
            ("normalized","정규 HDF5 SHA-256",digest("normalized_hdf5")),
            ("range","주파수와 표본",format!("{frequency} · {samples}")),
        ];
        if let ImportFormat::Csv(columns) = &self.format
        {
            let (_,mapping) = columns.description();
            let unit = mapping["frequency_unit"].as_str().unwrap_or("미정");
            let format = mapping["complex_format"].as_str().unwrap_or("미정");
            values.push(("mapping","입력한 CSV 열과 포트",format!("주파수 열 {} · {unit} · {format} · 복소 열 쌍 {}개",
                mapping["frequency_column"],array(&mapping["pairs"]).len())));
        }
        let rows = values.into_iter().map(|(id,label,value)| (format!("measurement-import-review-{id}"),vec![label.to_owned(),value]))
            .collect();
        div().flex().flex_col().gap_2()
            .child(section_title("보존할 자료와 포트 조건"))
            .child(super::table_with_spans("measurement-import-review-source","동시 등록할 원문과 변환 자료",
                &["검토 항목","읽은 값"],&[2,4],rows))
            .child(self.conditions())
    }
}

/// @brief 비동기 선택 결과를 요청과 대조한 뒤 취소와 실패에서는 기존 대응을 지킨다.
fn choose_file(workspace: &mut Workspace, choice: FileChoice, cx: &mut Context<Workspace>)
{
    let pending = workspace.update_results(|view, _|
    {
        if view.tab != Tab::Import || view.import.pending.is_some() || view.import.csv_editor.is_some() || view.import.port_editor.is_some()
            || view.measurement.has_import_draft() || (choice == FileChoice::Columns && view.import.csv_file.is_none())
        {
            return None;
        }
        let request = Uuid::new_v4();
        view.import.pending = Some(request);
        view.import.notice = None;
        Some(request)
    }).flatten();
    let Some(request) = pending else
    {
        return;
    };
    cx.notify();
    let prompt = match choice
    {
        FileChoice::Touchstone => "Touchstone 원문 선택",
        FileChoice::Csv => "CSV 원문 선택",
        FileChoice::Columns => "CSV 열 대응 JSON 선택",
        FileChoice::Hdf5 => "정규 HDF5 원문 선택",
    };
    let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,prompt:Some(prompt.into())});
    cx.spawn(async move |entity, cx|
    {
        let chosen = match chooser.await
        {
            Ok(Ok(Some(paths))) =>
            {
                let mut paths = paths.into_iter();
                match paths.next()
                {
                    Some(path) if paths.next().is_none() => cx.background_executor().spawn(async move
                    {
                        let opened = if choice == FileChoice::Columns
                        {
                            SelectedCsvColumns::open(path).map(Chosen::Columns)
                        }
                        else
                        {
                            SelectedNetworkFile::open(path).map(Chosen::Source)
                        };
                        opened.map(Some).map_err(|error| error.to_string())
                    }).await,
                    _ => Err("원본 파일 하나를 선택하세요.".to_owned()),
                }
            }
            Ok(Ok(None)) | Err(_) => Ok(None),
            Ok(Err(error)) => Err(format!("원문 선택을 열 수 없습니다. {error}")),
        };
        let _ = entity.update(cx, |workspace, cx|
        {
            workspace.update_results(|view, project|
            {
                if view.import.pending != Some(request)
                {
                    return;
                }
                view.import.pending = None;
                match chosen
                {
                    Ok(Some(Chosen::Source(file))) =>
                    {
                        let file = Rc::new(file);
                        match choice
                        {
                            FileChoice::Csv => view.import.select_csv(project, file),
                            FileChoice::Touchstone => view.import.inspect(project, file, ImportFormat::Touchstone),
                            FileChoice::Hdf5 => view.import.inspect(project, file, ImportFormat::Hdf5),
                            FileChoice::Columns => (),
                        }
                    }
                    Ok(Some(Chosen::Columns(columns))) =>
                    {
                        if let Some(file) = view.import.csv_file.clone()
                        {
                            view.import.inspect(project, file, ImportFormat::Csv(columns));
                        }
                    }
                    Ok(None) => view.import.notice = Some(("파일 선택을 취소했습니다.".to_owned(), false)),
                    Err(error) => view.import.reject(None, error),
                }
            });
            cx.notify();
        });
    }).detach();
}

/// @brief 실제 등록 시점에도 최신 검토인지 확인하고 같은 초안에는 같은 명령을 사용한다.
fn register(workspace: &mut Workspace, window: &mut gpui::Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project|
    {
        if view.tab != Tab::Import || view.import.state(project) != ReviewState::Ready
        {
            return None;
        }
        let draft = view.import.draft.as_mut().filter(|draft| !draft.invalidated)?;
        let applied = project.apply_selected_network_file(&draft.file, draft.format.core(), &draft.review, draft.command);
        match applied
        {
            Ok(source) =>
            {
                let format = draft.format.label();
                view.import.draft = None;
                view.import.csv_file = None;
                view.import.registered = Some(source);
                view.import.notice = Some((format!("{format} 자료를 새 편집 개정에 등록했습니다."), false));
                Some(view.import.open_focus.handle())
            }
            Err(error) =>
            {
                draft.invalidated = matches!(error, Error::Conflict(_));
                view.import.notice = Some((error.to_string(), true));
                let invalidated = draft.invalidated;
                invalidated.then(|| view.import.origin_focus())
            }
        }
    }).flatten();
    if let Some(focus) = next
    {
        focus.focus(window, cx);
    }
    cx.notify();
}
