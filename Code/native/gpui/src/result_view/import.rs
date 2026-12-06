//! @brief 복소 자료 원문과 CSV 열 대응을 검토하고 저장 개정에 등록한다.

use gpui::{Context, Div, FocusHandle, PathPromptOptions, Role, Stateful, Window, div, prelude::*};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{Error, NetworkFileFormat, Project, SelectedCsvColumns, SelectedNetworkFile};
use uuid::Uuid;

use super::{Scope, Tab, action, action_with_focus, array, status, table};
use super::network::{impedance, sample_state, scalar};
use crate::workspace::{Workspace, control, section_title};

const ROWS_PER_PAGE: usize = 4;

mod csv_editor;

pub(super) struct Draft
{
    file: Rc<SelectedNetworkFile>,
    format: ImportFormat,
    review: Value,
    interpretation: Value,
    command: Uuid,
    offset: usize,
    mapping_offset: usize,
    invalidated: bool,
}

pub(super) struct ImportView
{
    pending: Option<Uuid>,
    draft: Option<Draft>,
    csv_file: Option<Rc<SelectedNetworkFile>>,
    csv_editor: Option<csv_editor::CsvEditor>,
    registered: Option<Value>,
    notice: Option<(String, bool)>,
    file_focus: FocusHandle,
    csv_focus: FocusHandle,
    mapping_focus: FocusHandle,
    mapping_edit_focus: FocusHandle,
    hdf5_focus: FocusHandle,
    measurement_focus: FocusHandle,
    open_focus: FocusHandle,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileChoice
{
    Touchstone,
    Csv,
    Columns,
    Hdf5,
}

enum ImportFormat
{
    Touchstone,
    Csv(SelectedCsvColumns),
    Hdf5,
}

impl ImportFormat
{
    fn core(&self) -> NetworkFileFormat<'_>
    {
        match self
        {
            Self::Touchstone => NetworkFileFormat::Touchstone,
            Self::Csv(columns) => NetworkFileFormat::Csv(columns),
            Self::Hdf5 => NetworkFileFormat::Hdf5,
        }
    }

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
    /// @brief 결과 없음에서 파일 가져오기로 들어갈 때 첫 파일 선택에 초점을 둔다.
    pub(super) fn source_focus(&self) -> FocusHandle
    {
        self.file_focus.clone()
    }

    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {pending:None,draft:None,csv_file:None,csv_editor:None,registered:None,notice:None,
            file_focus:cx.focus_handle().tab_index(40).tab_stop(true),
            csv_focus:cx.focus_handle().tab_index(41).tab_stop(true),
            mapping_focus:cx.focus_handle().tab_index(42).tab_stop(true),
            mapping_edit_focus:cx.focus_handle().tab_index(42).tab_stop(true),
            hdf5_focus:cx.focus_handle().tab_index(43).tab_stop(true),
            measurement_focus:cx.focus_handle().tab_index(45).tab_stop(true),
            open_focus:cx.focus_handle().tab_index(46).tab_stop(true)}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.pending.is_some() || self.draft.is_some() || self.csv_file.is_some()
    }

    pub(super) fn take_measurement_import(&mut self) -> Option<Draft>
    {
        if self.pending.is_none() && self.csv_editor.is_none() && self.draft.as_ref().is_some_and(Draft::eligible)
        {
            self.csv_file = None;
            return self.draft.take();
        }
        None
    }

    pub(super) fn restore_measurement_import(&mut self, draft: Draft) -> FocusHandle
    {
        self.csv_file = matches!(draft.format,ImportFormat::Csv(_)).then(|| draft.file.clone());
        self.draft = Some(draft);
        self.notice = None;
        self.measurement_focus.clone()
    }

    pub(super) fn measurement_import_problem(&mut self, message: String)
    {
        self.notice = Some((message,true));
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        if let Some((editor,file)) = self.csv_editor.as_ref().zip(self.csv_file.as_ref())
        {
            let (bytes,digest) = file.source();
            return div().flex().flex_col().gap_2()
                .child(status("csv-source-file",format!("{} · {bytes}바이트",file.name())))
                .child(status("csv-source-sha256",format!("원문 SHA-256 {digest}")))
                .child(editor.render(cx));
        }
        let idle = self.pending.is_none();
        let preview = self.draft.as_ref();
        let buttons = div().flex().flex_wrap().gap_2()
            .child(file_control(cx, FileChoice::Touchstone, "touchstone-file", "Touchstone 파일 선택", 40, &self.file_focus, idle))
            .child(file_control(cx, FileChoice::Csv, "csv-file-select", "CSV 파일 선택", 41, &self.csv_focus, idle))
            .when(self.csv_file.is_some(), |row| {
                row.child(file_control(cx, FileChoice::Columns, "csv-columns-select", "CSV 열 대응 선택", 42, &self.mapping_focus, idle))
                    .when(idle, |row| row.child(control("csv-columns-edit","CSV 열 대응 직접 입력",42)
                        .track_focus(&self.mapping_edit_focus)
                        .on_click(cx.listener(|workspace,_,window,cx| open_csv_editor(workspace,window,cx)))))
            })
            .child(file_control(cx, FileChoice::Hdf5, "hdf5-file-select", "정규 HDF5 파일 선택", 43, &self.hdf5_focus, idle))
            .when(idle && preview.is_some_and(Draft::eligible), |row| {
                row.child(control("touchstone-apply", "검토한 자료 등록", 44).on_click(cx.listener(register)))
                    .child(control("measurement-import-record","시료·교정 기록과 함께 등록",45).track_focus(&self.measurement_focus)
                        .on_click(cx.listener(|workspace, _, window, cx| super::measurement::editor::begin_import(workspace,window,cx))))
            })
            .when(idle && (preview.is_some() || self.csv_file.is_some()), |row| {
                row.child(control("touchstone-reset", "검토 취소", 46).on_click(action_with_focus(cx, |view, _| {
                    let focus = match view.import.draft.as_ref().map(|draft| &draft.format)
                    {
                        Some(ImportFormat::Touchstone) => view.import.file_focus.clone(),
                        Some(ImportFormat::Hdf5) => view.import.hdf5_focus.clone(),
                        _ => view.import.csv_focus.clone(),
                    };
                    view.import.draft = None;
                    view.import.csv_file = None;
                    view.import.notice = None;
                    Some(focus)
                })))
            })
            .when(idle && self.registered.is_some(), |row| {
                row.child(control("touchstone-open-result", "등록한 결과 열기", 46).track_focus(&self.open_focus).on_click(action(cx, |view, project| {
                    if let Some(source) = view.import.registered.clone()
                    {
                        view.tab = Tab::Network;
                        view.open_scope(project, Scope::Current);
                        view.select(project, source);
                    }
                })))
            });
        let mut panel = div().flex().flex_col().gap_2()
            .child(status("import-source-preservation", "등록할 때 원문과 변환 조건을 함께 보존합니다.".to_owned()))
            .child(div().id("import-file-choices").accessibility_id("import-file-choices")
                .role(Role::Group).aria_label("파일과 형식").flex().flex_col().gap_2()
                .child(section_title("파일과 형식")).child(buttons))
            .when_some(self.notice.as_ref(), |panel,(message, failed)| {
                panel.child(div().id("touchstone-notice").accessibility_id("touchstone-notice")
                    .role(if *failed {Role::Alert} else {Role::Status}).aria_label(message.clone()).child(message.clone()))
            });
        if let Some(draft) = preview
        {
            let (bytes, digest) = draft.file.source();
            panel = panel
                .child(status("touchstone-file-info", format!("{} · {} · {bytes}바이트", draft.format.label(), draft.file.name())))
                .child(status("touchstone-source-hash", format!("원문 SHA-256 {digest}")));
            if draft.review["can_apply"] == true
            {
                let revision = draft.review["revision_id"].as_str().unwrap_or_default();
                let reviewed = if draft.invalidated {"이전 검토 · 다시 선택 필요"} else {"검토 완료"};
                panel = panel.child(status("touchstone-review", format!("{reviewed} · 입력 개정 {revision}")))
                    .when(matches!(draft.format, ImportFormat::Touchstone), |panel| {
                        panel.child(draft.touchstone_format())
                    });
                if let ImportFormat::Csv(columns) = &draft.format
                {
                    panel = panel.child(draft.mapping(columns,cx));
                }
                panel = panel.child(section_title("가져오기 검토"))
                    .child(draft.conditions()).child(draft.samples(cx));
            }
            else
            {
                panel = panel.children(review_issues(&draft.review));
            }
        }
        else if let Some(file) = &self.csv_file
        {
            let (bytes,digest) = file.source();
            panel = panel.child(status("csv-source-file", format!("{} · {bytes}바이트",file.name())))
                .child(status("csv-source-sha256",format!("원문 SHA-256 {digest}")))
                .child(status("csv-await-columns", "열 대응을 직접 입력하거나 JSON 또는 교환 조건 파일을 선택하세요.".to_owned()));
        }
        panel
    }
}

fn review_issues(review: &Value) -> Vec<Stateful<Div>>
{
    array(&review["issues"]).iter().enumerate().map(|(index,issue)| {
        let line = issue["details"]["line"].as_u64().map_or(String::new(), |line| format!(" · {line}행"));
        let message = format!("{} {}{line}", issue["code"].as_str().unwrap_or_default(),
            issue["message"].as_str().unwrap_or_default());
        let id = format!("touchstone-issue-{index}");
        div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone()).child(message)
    }).collect()
}

fn open_csv_editor(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let focus = workspace.update_results(|view,_| {
        let import = &mut view.import;
        if import.pending.is_some() || import.csv_file.is_none()
        {
            return None;
        }
        let seed = import.draft.as_ref().and_then(|draft| match &draft.format
        {
            ImportFormat::Csv(columns) => Some(columns.clone()),
            _ => None,
        });
        let editor = csv_editor::CsvEditor::new(seed,import.csv_file.as_ref()?,&scroll,window,cx);
        let focus = editor.refocus(cx);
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
    fn eligible(&self) -> bool
    {
        self.review["can_apply"] == true && !self.invalidated
    }

    pub(super) fn review(&self) -> &Value
    {
        &self.review
    }

    pub(super) fn description(&self) -> (String, &str)
    {
        let (bytes,digest) = self.file.source();
        (format!("{} · {} · {bytes}바이트",self.format.label(),self.file.name()),digest)
    }

    pub(super) fn preview_measurement(&self, project: &Project, input: &Value) -> tracewave_core::Result<Value>
    {
        project.preview_selected_measurement_import(&self.file,self.format.core(),input)
    }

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

    fn samples(&self, cx: &mut Context<Workspace>) -> Div
    {
        let detail = &self.review["descriptor"];
        let rows = array(&self.review["page"]["samples"]);
        let total = self.review["page"]["total"].as_u64().unwrap_or(0);
        let kind = detail["parameter_kind"].as_str().unwrap_or_default();
        let (magnitude_key, magnitude_label) = match (kind, detail["unit"].as_str())
        {
            ("S", _) => ("magnitude_db","크기 dB"),
            (_, Some("ohm")) => ("magnitude","크기 Ω"),
            (_, Some("S")) => ("magnitude","크기 S"),
            _ => ("magnitude","크기"),
        };
        let variable_reference = detail["z0_frequency_dependent"] == true;
        let (scale, frequency) = frequency_unit(detail["frequency_max_hz"].as_f64().unwrap_or_default());
        let end = (self.offset + ROWS_PER_PAGE).min(rows.len());
        let mut headers = vec![frequency,"실수","허수",magnitude_label,"상태","출처"];
        if variable_reference
        {
            headers.push("P1 기준 Z0");
        }
        let table_rows = rows[self.offset..end].iter().enumerate().map(|(index, row)| {
            let value = |key| row[key].as_f64().map_or("—".to_owned(), scalar);
            let hz = row["frequency_hz"].as_f64().unwrap_or_default();
            let magnitude = if row["magnitude_db_state"] == "negative_infinity" && kind == "S"
            {
                "−∞".to_owned()
            }
            else
            {
                value(magnitude_key)
            };
            let mut cells = vec![format!("{:.9}", hz / scale),value("real"),value("imag"),magnitude,
                sample_state(&row["status"]).to_owned(),sample_origin(&row["origin"]).to_owned()];
            if variable_reference
            {
                cells.push(impedance(&row["z0_ohm"][0]));
            }
            (format!("touchstone-sample-{}",self.offset + index),cells)
        }).collect();
        let frequency_range = format!("{kind}11 검토 표본 {}–{end} / {}개 · 전체 {total}개", self.offset + 1, rows.len());
        let invalid = detail["invalid_value_count"].as_u64().unwrap_or(0);
        div().flex().flex_col().gap_1()
            .child(status("touchstone-sample-count", frequency_range))
            .when(invalid > 0, |panel| panel.child(status("import-invalid-count", format!("전체 행렬의 유효하지 않은 값 {invalid}개"))))
            .child(table("touchstone-preview-table", "가져오기 전 복소 표본과 주파수", &headers, table_rows))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |buttons| buttons.child(control("touchstone-preview-prev", "이전 검토 표본", 47)
                    .on_click(action(cx, |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.offset = draft.offset.saturating_sub(ROWS_PER_PAGE);
                        }
                    }))))
                .when(end < rows.len(), |buttons| buttons.child(control("touchstone-preview-next", "다음 검토 표본", 48)
                    .on_click(action(cx, move |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.offset = end;
                        }
                    })))))
    }

    /// @brief 원문 옵션과 파서가 적용한 기본값을 사용자가 검토한다.
    fn touchstone_format(&self) -> Div
    {
        let options = &self.interpretation["options"];
        let fields = [
            ("frequency_unit", "주파수 단위"),
            ("complex_format", "복소수 표현"),
            ("reference_ohm", "옵션 행의 참조 임피던스"),
        ];
        let defaults = array(&options["defaulted_options"]);
        let rows = fields.into_iter().map(|(key, label)| {
            let value = &options[key];
            let text = value.as_str().map_or_else(|| {
                value.as_f64().map_or("미정".to_owned(), |ohm| format!("{ohm} Ω"))
            }, str::to_owned);
            let origin = if value.is_null()
            {
                "미정"
            }
            else if defaults.iter().any(|value| value == key)
            {
                "기본값 적용"
            }
            else
            {
                "파일에서 읽음"
            };
            (format!("import-format-{key}"), vec![label.to_owned(), text, origin.to_owned()])
        }).collect();
        let version = self.interpretation["format_version"].as_str().unwrap_or("미정");
        div().flex().flex_col().gap_1()
            .child(status("import-format-version", format!("Touchstone {version} · {}포트",
                array(&self.review["descriptor"]["port_ids"]).len())))
            .child(table("import-format-options", "Touchstone 원문 옵션", &["파일 항목", "읽은 값", "값의 출처"], rows))
    }

    fn conditions(&self) -> Div
    {
        let detail = &self.review["descriptor"];
        let ports = array(&detail["port_ids"]);
        let rows = ports.iter().enumerate().map(|(index, _)| {
            let mode = match detail["port_modes"][index].as_str()
            {
                Some("single_ended") => "단일종단",
                Some("rectangular_te10") => "직사각 도파관 TE10",
                Some(mode) if mode.starts_with("mode:") => &mode[5..],
                _ => "미정",
            };
            let orientation = if detail["current_orientation"][index] == "into_dut" {"DUT 안쪽"} else {"미정"};
            (format!("touchstone-port-{index}"), vec![
                format!("P{}",index + 1),detail["port_names"][index].as_str().unwrap_or("미정").to_owned(),
                impedance(&detail["z0_ohm"][index]),detail["reference_planes"][index].as_str().unwrap_or("미정").to_owned(),
                mode.to_owned(),orientation.to_owned(),
            ])
        }).collect();
        let wave = detail["wave_definition"].as_str().filter(|value| *value != "unknown").unwrap_or("미정");
        let phasor = detail["phasor_convention"].as_str().filter(|value| *value != "unknown").unwrap_or("미정");
        let reference = if detail["z0_frequency_dependent"] == true {"첫 주파수 Z0"} else {"Z0"};
        div().flex().flex_col().gap_1()
            .child(status("touchstone-conventions", format!("파 정의 {wave} · 시간 규약 {phasor}")))
            .child(table("touchstone-port-table", "원문 포트 조건", &["순서","기록 이름",reference,"기준면","모드","전류 방향"], rows))
    }

    fn mapping(&self, columns: &SelectedCsvColumns, cx: &mut Context<Workspace>) -> Div
    {
        let (name, values) = columns.description();
        let pairs = array(&values["pairs"]);
        let end = (self.mapping_offset + ROWS_PER_PAGE).min(pairs.len());
        let ignored = array(&values["ignored_columns"]).iter().filter_map(Value::as_u64)
            .map(|column| column.to_string()).collect::<Vec<_>>();
        let ignored = if ignored.is_empty() {"없음".to_owned()} else {ignored.join(", ")};
        let delimiter = match values["delimiter"].as_str()
        {
            Some(";") => "세미콜론",
            Some("\t") => "탭",
            _ => "콤마",
        };
        let header = if values["header"] == true {"있음"} else {"없음"};
        let rows = pairs[self.mapping_offset..end].iter().enumerate().map(|(index,pair)| {
            let port = |key| format!("P{}",pair[key].as_u64().unwrap_or(0) + 1);
            (format!("csv-mapping-pair-{}",self.mapping_offset + index),
                vec![port("row"),port("column"),pair["first_column"].to_string(),pair["second_column"].to_string()])
        }).collect();
        div().flex().flex_col().gap_1()
            .child(status("csv-columns-file", format!("열 대응 {name} · 구분자 {delimiter} · 헤더 {header}")))
            .child(status("csv-columns-detail", format!("주파수 열 {} · 원문 단위 {} · 복소 표현 {} · 무시 열 {ignored}",
                values["frequency_column"],values["frequency_unit"].as_str().unwrap_or_default(),
                values["complex_format"].as_str().unwrap_or_default())))
            .child(status("csv-columns-count", format!("행렬 원소 {}–{end} / {}개 · 열 번호 0부터", self.mapping_offset + 1,pairs.len())))
            .child(table("csv-columns-table","명시한 CSV 열과 포트 대응",&["출력 포트","입력 포트","첫 수치 열","둘째 수치 열"],rows))
            .child(div().flex().gap_2()
                .when(self.mapping_offset > 0, |row| row.child(control("csv-mapping-prev","이전 열 대응",49)
                    .on_click(action(cx, |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.mapping_offset = draft.mapping_offset.saturating_sub(ROWS_PER_PAGE);
                        }
                    }))))
                .when(end < pairs.len(), |row| row.child(control("csv-mapping-next","다음 열 대응",50)
                    .on_click(action(cx, move |view, _| {
                        if let Some(draft) = view.import.draft.as_mut()
                        {
                            draft.mapping_offset = end;
                        }
                    })))))
    }
}

fn frequency_unit(max_hz: f64) -> (f64, &'static str)
{
    [(1e9,"주파수 GHz"),(1e6,"주파수 MHz"),(1e3,"주파수 kHz")].into_iter()
        .find(|(scale,_)| max_hz >= *scale).unwrap_or((1.0,"주파수 Hz"))
}

fn sample_origin(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("computed") => "계산",
        Some("measured") => "측정",
        Some("imported") => "가져온 값",
        Some("derived") => "파생",
        Some("interpolated") => "보간",
        _ => "미정",
    }
}

fn file_control(cx: &mut Context<Workspace>, choice: FileChoice, id: &'static str, label: &'static str, index: isize,
    focus: &FocusHandle, active: bool) -> gpui::Stateful<Div>
{
    control(id,label,index).track_focus(focus)
        .when(!active, |button| button.opacity(0.55).tab_stop(false))
        .when(active, |button| button.on_click(cx.listener(move |workspace, _, _, cx| choose_file(workspace,choice,cx))))
}

fn choose_file(workspace: &mut Workspace, choice: FileChoice, cx: &mut Context<Workspace>)
{
    let pending = workspace.update_results(|view, _| {
        if view.import.pending.is_some() || (choice == FileChoice::Columns && view.import.csv_file.is_none())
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
    cx.spawn(async move |entity, cx| {
        let chosen = match chooser.await
        {
            Ok(Ok(Some(paths))) =>
            {
                let mut paths = paths.into_iter();
                match paths.next()
                {
                    Some(path) if paths.next().is_none() => cx.background_executor().spawn(async move {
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
        let _ = entity.update(cx, |workspace, cx| {
            workspace.update_results(|view, project| {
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
                        view.import.registered = None;
                        view.import.draft = None;
                        view.import.csv_file = None;
                        match choice
                        {
                            FileChoice::Csv => view.import.csv_file = Some(file),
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
                    Err(error) => view.import.notice = Some((error, true)),
                }
            });
            cx.notify();
        });
    }).detach();
}

impl ImportView
{
    fn inspect(&mut self, project: &Project, file: Rc<SelectedNetworkFile>, format: ImportFormat)
    {
        self.draft = None;
        match project.preview_selected_network_file_with_interpretation(&file, format.core())
        {
            Ok((review, interpretation)) =>
            {
                self.draft = Some(Draft {file,format,review,interpretation,command:Uuid::new_v4(),offset:0,mapping_offset:0,invalidated:false});
            }
            Err(error) => self.notice = Some((error.to_string(), true)),
        }
    }
}

fn register(workspace: &mut Workspace, _: &gpui::ClickEvent, window: &mut gpui::Window, cx: &mut Context<Workspace>)
{
    let next = workspace.edit_results(|view, project| {
        if view.import.pending.is_some() || view.import.csv_editor.is_some()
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
                Some(view.import.open_focus.clone())
            }
            Err(error) =>
            {
                draft.invalidated = matches!(error, Error::Conflict(_));
                view.import.notice = Some((error.to_string(), true));
                draft.invalidated.then(|| match draft.format
                {
                    ImportFormat::Touchstone => view.import.file_focus.clone(),
                    ImportFormat::Csv(_) => view.import.csv_focus.clone(),
                    ImportFormat::Hdf5 => view.import.hdf5_focus.clone(),
                })
            }
        }
    }).flatten();
    if let Some(focus) = next
    {
        focus.focus(window, cx);
    }
    cx.notify();
}
