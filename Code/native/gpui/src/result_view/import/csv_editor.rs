//! @brief CSV 주파수와 복소 열의 대응을 원본과 분리된 초안으로 편집한다.

use gpui::{Context, Div, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use tracewave_core::{Error, Result, SelectedCsvColumns, SelectedNetworkFile};

use crate::result_view::{array, measurement::editor::Input, status};
use crate::workspace::{Workspace, control, named_control, section_title};

const PAGE: usize = 4;
const HEADER_PAGE: usize = 12;
const CHOICES: [(&str, &str, &[(&str, &str)]); 5] = [
    ("delimiter","구분자",&[(",","쉼표"),(";","세미콜론"),("\t","탭")]),
    ("header","첫 행",&[("true","열 이름 있음"),("false","열 이름 없음")]),
    ("frequency_unit","주파수 단위",&[("Hz","Hz"),("kHz","kHz"),("MHz","MHz"),("GHz","GHz")]),
    ("parameter_kind","회로망 종류",&[("S","S"),("Z","Z"),("Y","Y")]),
    ("complex_format","복소 표현",&[("RI","RI 실수·허수"),("MA","MA 크기·위상"),("DB","DB dB·위상")]),
];

struct Pair
{
    first: Input,
    second: Input,
}

pub(super) struct CsvEditor
{
    seed: Option<SelectedCsvColumns>,
    choices: Map<String, Value>,
    count: Input,
    frequency: Input,
    ignores: Input,
    impedance: Input,
    ports: usize,
    pairs: BTreeMap<(usize, usize), Pair>,
    offset: usize,
    names: Vec<String>,
    names_offset: usize,
    header_error: Option<String>,
    error: Option<String>,
    review: Option<Value>,
}

impl CsvEditor
{
    pub(super) fn new(seed: Option<SelectedCsvColumns>, file: &SelectedNetworkFile, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let mapping = seed.as_ref().map_or(&Value::Null,|seed| seed.description().1);
        let choices = CHOICES.into_iter().filter_map(|(key, _, _)| mapping.get(key)
            .map(|value| (key.to_owned(),value.clone()))).collect();
        let count = Input::new("csv-edit-port-count","파일 포트 수",number_text(&mapping["port_count"]),89,scroll,window,cx);
        let frequency = Input::new("csv-edit-frequency-column","주파수 열 번호",number_text(&mapping["frequency_column"]),91,scroll,window,cx);
        let ignores = Input::new("csv-edit-ignored-columns","무시 열 번호, 쉼표로 구분",joined(&mapping["ignored_columns"]),92,scroll,window,cx);
        let impedance = Input::new("csv-edit-z0","포트 순서의 참조 임피던스 Ω, 비우면 미정",joined(&mapping["z0_ohm"]),93,scroll,window,cx);
        let mut result = Self { seed,choices,count,frequency,ignores,impedance,ports:0,pairs:BTreeMap::new(),
            offset:0,names:Vec::new(),names_offset:0,header_error:None,error:None,review:None };
        result.read_header(file);
        if let Some(ports) = result.seed.as_ref().and_then(|seed| seed.description().1["port_count"].as_u64())
            .and_then(|count| usize::try_from(count).ok()).filter(valid_count)
        {
            result.set_ports(ports,scroll,window,cx);
        }
        result
    }

    /// @brief 바뀐 포트 수의 행렬을 표시하고 기존 행·열의 입력을 유지한다.
    fn set_ports(&mut self, ports: usize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let previous = self.seed.as_ref().map_or(&[][..], |seed| array(&seed.description().1["pairs"]));
        for row in 0..ports
        {
            for column in 0..ports
            {
                self.pairs.entry((row,column)).or_insert_with(|| {
                    let pair = previous.iter().find(|pair| pair["row"] == json!(row) && pair["column"] == json!(column))
                        .unwrap_or(&Value::Null);
                    let input = |suffix, title, tab, value: &Value, window: &mut Window, cx: &mut Context<Workspace>| {
                        Input::new(format!("csv-edit-{row}-{column}-{suffix}"),format!("P{} → P{} {title}",column+1,row+1),
                            number_text(value),tab,scroll,window,cx)
                    };
                    let tab = 100 + 2 * (row * SelectedCsvColumns::MAX_PORTS + column) as isize;
                    Pair {
                        first:input("first","첫 수치 열 번호",tab,&pair["first_column"],window,cx),
                        second:input("second","둘째 수치 열 번호",tab+1,&pair["second_column"],window,cx),
                    }
                });
            }
        }
        self.ports = ports;
        self.offset = 0;
        self.clear_diagnostic();
    }

    fn clear_diagnostic(&mut self)
    {
        self.error = None;
        self.review = None;
    }

    fn read_header(&mut self, file: &SelectedNetworkFile)
    {
        self.names.clear();
        self.names_offset = 0;
        self.header_error = None;
        if self.choices.get("header") == Some(&Value::Bool(true))
            && let Some(delimiter) = self.choices.get("delimiter").and_then(Value::as_str)
        {
            match file.desktop_csv_column_names(delimiter)
            {
                Ok(names) => self.names = names,
                Err(error) => self.header_error = Some(error.to_string()),
            }
        }
    }

    pub(super) fn refocus(&self, cx: &Context<Workspace>) -> FocusHandle
    {
        self.count.handle(cx)
    }

    fn columns(&self, cx: &Context<Workspace>) -> Result<SelectedCsvColumns>
    {
        if self.ports == 0 || self.count.value(cx)?.trim().parse::<usize>().ok() != Some(self.ports)
        {
            return Err(Error::Schema("표시할 포트 수를 입력한 뒤 행렬에 적용하세요."));
        }
        let mut mapping = self.choices.clone();
        mapping.insert("port_count".to_owned(),json!(self.ports));
        mapping.insert("frequency_column".to_owned(),unsigned(self.frequency.value(cx)?));
        let value_unit = match mapping.get("parameter_kind").and_then(Value::as_str)
        {
            Some("S") => "1",
            Some("Z") => "ohm",
            Some("Y") => "S",
            _ => return Err(Error::Schema("회로망 종류를 명시하세요.")),
        };
        mapping.insert("value_unit".to_owned(),json!(value_unit));
        let unsigned_list = pieces(self.ignores.value(cx)?).map(unsigned).collect::<Vec<_>>();
        mapping.insert("ignored_columns".to_owned(),json!(unsigned_list));
        let reference: Vec<_> = pieces(self.impedance.value(cx)?).map(|value| {
            value.parse::<f64>().ok().filter(|value| value.is_finite()).map_or(Value::Null,|value| json!(value))
        }).collect();
        if !reference.is_empty()
        {
            mapping.insert("z0_ohm".to_owned(),json!(reference));
        }
        let pairs = self.pairs.iter().filter(|((row,column),_)| *row < self.ports && *column < self.ports)
            .map(|((row,column),pair)| Ok(json!({"row":row,"column":column,
                "first_column":unsigned(pair.first.value(cx)?),"second_column":unsigned(pair.second.value(cx)?)})))
            .collect::<Result<Vec<_>>>()?;
        mapping.insert("pairs".to_owned(),json!(pairs));
        Ok(SelectedCsvColumns::desktop_mapping(Value::Object(mapping),self.seed.as_ref()))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let common = CHOICES.into_iter().enumerate().map(|(index,(key,label,options))| {
            div().id(format!("csv-edit-{key}-choices")).role(Role::Group).aria_label(label)
                .flex().flex_col().gap_1().child(section_title(label))
                .child(div().flex().flex_wrap().gap_2().children(options.iter().enumerate().map(|(choice,(value,title))| {
                    let selected = choice_value(key,value);
                    let active = self.choices.get(key) == Some(&selected);
                    named_control(format!("csv-edit-{key}-{choice}"),*title,60+index as isize*5+choice as isize)
                        .role(Role::RadioButton).aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(super::action(cx,move |view,_| {
                            if let Some((editor,file)) = view.import.csv_editor.as_mut().zip(view.import.csv_file.as_ref())
                            {
                                editor.choices.insert(key.to_owned(),selected.clone());
                                editor.clear_diagnostic();
                                if matches!(key,"header" | "delimiter")
                                {
                                    editor.read_header(file);
                                }
                            }
                        }))
                })))
        });
        let total = self.ports*self.ports;
        let end = (self.offset+PAGE).min(total);
        let page = self.pairs.iter().filter(|((row,column),_)| *row < self.ports && *column < self.ports)
            .skip(self.offset).take(PAGE);
        div().id("csv-mapping-editor").accessibility_id("csv-mapping-editor").role(Role::Group)
            .aria_label("CSV 열과 포트 대응 편집").flex().flex_col().gap_2()
            .child(section_title("CSV 열과 포트 대응 편집"))
            .child(status("csv-editor-index-base","열 번호는 0부터, 포트 번호는 1부터 입력합니다.".to_owned()))
            .children(common)
            .when_some(self.header_error.as_ref(), |pane, error| pane.child(status("csv-header-error",error.clone())))
            .when(!self.names.is_empty(), |pane| pane.child(self.header_names(cx)))
            .child(div().flex().flex_wrap().items_end().gap_2()
                .child(self.count.render())
                .child(control("csv-edit-set-port-count","포트 수를 행렬에 적용",90)
                    .on_click(cx.listener(|view,_,window,cx| resize(view,window,cx)))))
            .child(self.frequency.render()).child(self.ignores.render()).child(self.impedance.render())
            .when(total > 0, |panel| panel
                .child(status("csv-editor-pair-count",format!("복소 열 쌍 {}–{end} / {total}개", self.offset+1)))
                .children(page.map(|(_,pair)| div().flex().flex_wrap().gap_2().child(pair.first.render()).child(pair.second.render())))
                .child(div().flex().flex_wrap().gap_2()
                    .when(self.offset > 0, |row| row.child(page_button(false,cx)))
                    .when(end < total, |row| row.child(page_button(true,cx)))))
            .when_some(self.error.as_ref(), |panel,error| panel.child(
                div().id("csv-edit-error").accessibility_id("csv-edit-error").role(Role::Alert)
                    .aria_label(error.clone()).child(error.clone())))
            .when_some(self.review.as_ref(), |panel,review| panel.children(super::review_issues(review)))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("csv-edit-review","입력한 열 대응 검토",410)
                    .on_click(cx.listener(|view,_,window,cx| review(view,window,cx))))
                .child(control("csv-edit-cancel","대응 편집 취소",411)
                    .on_click(super::action_with_focus(cx, |view,_| {
                        view.import.csv_editor = None;
                        Some(view.import.mapping_edit_focus.clone())
                    }))))
    }

    /// @brief 파서가 읽은 열 이름을 번호와 함께 페이지 단위로 표시한다.
    fn header_names(&self, cx: &mut Context<Workspace>) -> Div
    {
        let end = (self.names_offset+HEADER_PAGE).min(self.names.len());
        let names = self.names[self.names_offset..end].iter().enumerate().map(|(index,name)| {
            let index = self.names_offset+index;
            let label = if name.is_empty() { "이름 없음" } else { name };
            status(format!("csv-header-column-{index}"),format!("{index} · {label}"))
        });
        div().flex().flex_col().gap_2()
            .child(section_title("파일의 열 이름"))
            .child(div().flex().flex_wrap().gap_2().children(names))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.names_offset > 0, |row| row.child(header_button(false,cx)))
                .when(end < self.names.len(), |row| row.child(header_button(true,cx))))
    }
}

fn valid_count(count: &usize) -> bool
{
    (1..=SelectedCsvColumns::MAX_PORTS).contains(count)
}

fn choice_value(key: &str, value: &str) -> Value
{
    if key == "header" { json!(value == "true") } else { json!(value) }
}

fn number_text(value: &Value) -> String
{
    if value.is_number() { value.to_string() } else { String::new() }
}

fn joined(value: &Value) -> String
{
    array(value).iter().map(number_text).collect::<Vec<_>>().join(", ")
}

fn unsigned(value: &str) -> Value
{
    value.trim().parse::<u64>().ok().map_or(Value::Null, |value| json!(value))
}

fn pieces(value: &str) -> impl Iterator<Item = &str>
{
    (!value.trim().is_empty()).then_some(value).into_iter().flat_map(|input| input.split(',').map(str::trim))
}

fn page_button(next: bool, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
{
    let (id, title, index) = if next { ("csv-edit-next","다음 복소 열 쌍",407) } else { ("csv-edit-prev","이전 복소 열 쌍",406) };
    control(id,title,index).on_click(super::action(cx,move |view,_| {
        if let Some(editor) = view.import.csv_editor.as_mut()
        {
            editor.offset = if next { editor.offset+PAGE } else { editor.offset.saturating_sub(PAGE) };
        }
    }))
}

fn header_button(next: bool, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
{
    let (id,title,index) = if next { ("csv-header-next","다음 열 이름",87) } else { ("csv-header-prev","이전 열 이름",86) };
    control(id,title,index).on_click(super::action(cx,move |view,_| {
        if let Some(editor) = view.import.csv_editor.as_mut()
        {
            editor.names_offset = if next { editor.names_offset+HEADER_PAGE } else { editor.names_offset.saturating_sub(HEADER_PAGE) };
        }
    }))
}

fn resize(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    workspace.update_results(|view,_| {
        if let Some(editor) = view.import.csv_editor.as_mut()
        {
            let count = editor.count.value(cx).ok().and_then(|value| value.trim().parse::<usize>().ok()).filter(valid_count);
            if let Some(count) = count
            {
                editor.set_ports(count,&scroll,window,cx);
                editor.frequency.handle(cx).focus(window,cx);
            }
            else
            {
                editor.error = Some(format!("E_SCHEMA 포트 수는 1~{}의 정수로 입력하세요.",SelectedCsvColumns::MAX_PORTS));
                editor.refocus(cx).focus(window,cx);
            }
        }
    });
    cx.notify();
}

fn review(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let focus = workspace.update_results(|view,project| {
        let file = view.import.csv_file.clone()?;
        let editor = view.import.csv_editor.as_mut()?;
        editor.clear_diagnostic();
        let checked = editor.columns(cx).and_then(|columns| {
            project.preview_selected_network_file_with_interpretation(&file,tracewave_core::NetworkFileFormat::Csv(&columns))
                .map(|(review,interpretation)| (columns,review,interpretation))
        });
        match checked
        {
            Ok((columns,review,interpretation)) if review["can_apply"] == true =>
            {
                view.import.draft = Some(super::Draft {file,format:super::ImportFormat::Csv(columns),review,interpretation,
                    command:uuid::Uuid::new_v4(),offset:0,mapping_offset:0,invalidated:false});
                view.import.csv_editor = None;
                view.import.notice = Some(("입력한 열 대응으로 원문 검토를 완료했습니다.".to_owned(),false));
                Some(view.import.mapping_edit_focus.clone())
            }
            Ok((_,review,_)) =>
            {
                editor.review = Some(review);
                None
            }
            Err(error) =>
            {
                editor.error = Some(error.to_string());
                None
            }
        }
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window,cx);
    }
    cx.notify();
}
