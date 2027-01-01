//! @brief CSV 주파수와 복소 열의 대응을 원본과 분리된 초안으로 편집한다.

use gpui::{Context, Div, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use tracewave_core::{Error, Result, SelectedCsvColumns, SelectedNetworkFile};

use super::{FocusTarget, Uuid, navigation::{Page, Pager}, visit::Visit};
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

/// @brief 하나의 복소 행렬 원소에 대응하는 원문 수치 열이다.
struct Pair
{
    first: Input,
    second: Input,
}

/// @brief 코어가 지정한 입력에만 진단을 붙이고, 거절 당시의 원문과 달라지면 그 진단을 만료한다.
struct Rejection
{
    review: Value,
    impedance: Option<String>,
}

impl Rejection
{
    fn new(review: Value, text: Option<&str>) -> Self
    {
        let impedance = text.filter(|_| review["issues"][0]["details"]["field_path"] == "mapping.z0_ohm")
            .map(str::to_owned);
        Self { review, impedance }
    }

    fn impedance_changed(&self, committed: Option<&str>) -> bool
    {
        self.impedance.as_deref().zip(committed).is_some_and(|(before, now)| before != now)
    }
}

/// @brief 원래 대응과 분리된 직접 입력값과 페이지 위치를 보존한다.
pub(super) struct CsvEditor
{
    pub(super) generation: Uuid,
    seed: Option<SelectedCsvColumns>,
    choices: Map<String, Value>,
    entry: FocusHandle,
    choice_focus: [Vec<FocusTarget>; CHOICES.len()],
    review_focus: FocusTarget,
    cancel_focus: FocusTarget,
    header_pages: Pager,
    pair_pages: Pager,
    count: Input,
    count_error: bool,
    _count_watch: gpui::Subscription,
    frequency: Input,
    ignores: Input,
    impedance: Input,
    _impedance_watch: gpui::Subscription,
    ports: usize,
    pairs: BTreeMap<(usize, usize), Pair>,
    offset: usize,
    names: Vec<String>,
    names_offset: usize,
    header_error: Option<String>,
    error: Option<String>,
    rejection: Option<Rejection>,
}

impl CsvEditor
{
    /// @brief 원문 열 제목과 이전 사용자 대응을 별도 입력에 채운다.
    pub(super) fn new(seed: Option<SelectedCsvColumns>, file: &SelectedNetworkFile, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        let mapping = seed.as_ref().map_or(&Value::Null,|seed| seed.description().1);
        let choices = CHOICES.into_iter().filter_map(|(key, _, _)| mapping.get(key)
            .map(|value| (key.to_owned(),value.clone()))).collect();
        let count = Input::new("csv-edit-port-count","파일 포트 수",number_text(&mapping["port_count"]),89,scroll,window,cx);
        let frequency = Input::new("csv-edit-frequency-column","주파수 열 번호",number_text(&mapping["frequency_column"]),91,scroll,window,cx);
        let ignores = Input::new("csv-edit-ignored-columns","무시 열 번호, 쉼표로 구분",joined(&mapping["ignored_columns"]),92,scroll,window,cx);
        let impedance = Input::new("csv-edit-z0","포트별 참조 임피던스 Z0(Ω) · 쉼표로 구분, 비우면 미정",
            joined(&mapping["z0_ohm"]),93,scroll,window,cx);
        let mut result = Self
        {
            generation: Uuid::new_v4(),
            seed,
            choices,
            entry: count.handle(cx),
            choice_focus: std::array::from_fn(|index|
            {
                (0..CHOICES[index].2.len())
                    .map(|choice| FocusTarget::new(choice_order(index, choice), window, cx)).collect()
            }),
            review_focus: FocusTarget::new(410, window, cx),
            cancel_focus: FocusTarget::new(411, window, cx),
            header_pages: Pager::new(86, window, cx),
            pair_pages: Pager::new(406, window, cx),
            count_error: false,
            _count_watch: count.observe_change(cx, |workspace, cx|
            {
                let corrected = workspace.update_results(|view, _|
                {
                    if let Some(editor) = &mut view.import.csv_editor
                        && editor.count_error && editor.count.value(cx).is_ok_and(|value| port_count(value).is_some())
                    {
                        editor.count_error = false;
                        return true;
                    }
                    false
                });
                if corrected == Some(true)
                {
                    cx.notify();
                }
            }),
            count,
            frequency,
            ignores,
            _impedance_watch: impedance.observe_change(cx, |workspace, cx|
            {
                let changed = workspace.update_results(|view, _|
                {
                    if let Some(editor) = &mut view.import.csv_editor
                        && let Some(rejected) = &editor.rejection
                        && rejected.impedance_changed(editor.impedance.value(cx).ok())
                    {
                        editor.begin_update();
                        return true;
                    }
                    false
                });
                if changed == Some(true)
                {
                    cx.notify();
                }
            }),
            impedance,
            ports: 0,
            pairs: BTreeMap::new(),
            offset: 0,
            names: Vec::new(),
            names_offset: 0,
            header_error: None,
            error: None,
            rejection: None,
        };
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
                self.pairs.entry((row,column)).or_insert_with(||
                {
                    let pair = previous.iter().find(|pair| pair["row"] == json!(row) && pair["column"] == json!(column))
                        .unwrap_or(&Value::Null);
                    let input = |suffix, title, tab, value: &Value, window: &mut Window, cx: &mut Context<Workspace>|
                    {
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
        self.count_error = false;
        self.ports = ports;
        self.offset = 0;
        self.begin_update();
    }

    /// @brief 행렬·형식을 바꾸거나 다시 검토하면 기존 진단과 이전 단추를 함께 만료한다.
    fn begin_update(&mut self)
    {
        self.generation = Uuid::new_v4();
        self.error = None;
        self.rejection = None;
    }

    /// @brief 사용자가 선택한 구분자와 첫 행 조건으로만 열 이름을 해석한다.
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

    /// @brief 편집기 재진입에서 실제로 열린 입력으로 돌아간다.
    pub(super) fn refocus(&self) -> FocusHandle
    {
        self.entry.clone()
    }

    /// @brief 열 머리글과 복소 열 쌍의 페이지 위치를 별도로 관리한다.
    pub(super) fn move_page(&mut self, table: Page, next: bool) -> Option<FocusHandle>
    {
        match table
        {
            Page::Pair => self.pair_pages.shift(&mut self.offset, self.ports * self.ports, PAGE, next),
            Page::Header => self.header_pages.shift(&mut self.names_offset, self.names.len(), HEADER_PAGE, next),
            _ => None,
        }
    }

    /// @brief 적용한 포트 수와 현재의 대응만 코어에 전달한다.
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
        let reference: Vec<_> = pieces(self.impedance.value(cx)?).map(|value|
        {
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

    /// @brief 입력 오류가 있으면 편집기를 유지하고 대응을 고칠 수 있도록 한다.
    pub(super) fn render(&self, visit: Visit, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let common = CHOICES.into_iter().enumerate().map(|(index,(key,label,options))|
        {
            div().id(format!("csv-edit-{key}-choices")).role(Role::Group).aria_label(label)
                .flex().flex_col().gap_1().child(section_title(label))
                .child(div().flex().flex_wrap().gap_2().children(options.iter().enumerate().map(|(choice,(value,title))|
                {
                    let selected = choice_value(key,value);
                    let active = self.choices.get(key) == Some(&selected);
                    let button = named_control(format!("csv-edit-{key}-{choice}"),*title,choice_order(index, choice))
                        .role(Role::RadioButton).aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)));
                    self.choice_focus[index][choice].track(visit.command(button, cx, move |view, _|
                    {
                        if let Some((editor,file)) = view.import.csv_editor.as_mut().zip(view.import.csv_file.as_ref())
                        {
                            editor.choices.insert(key.to_owned(),selected.clone());
                            editor.begin_update();
                            if matches!(key,"header" | "delimiter")
                            {
                                editor.read_header(file);
                            }
                            return Some(editor.choice_focus[index][choice].handle());
                        }
                        None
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
                .child(self.count.render().when(self.count_error, |input|
                {
                    let message = format!("E_SCHEMA 포트 수는 1~{}의 정수로 입력하세요.", SelectedCsvColumns::MAX_PORTS);
                    input.child(div().id("csv-edit-error").mt_1().accessibility_id("csv-edit-error").role(Role::Alert)
                        .aria_label(message.clone()).text_sm().p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message))
                }))
                .child(visit.invoke(control("csv-edit-set-port-count", "포트 수를 행렬에 적용", 90), cx, resize)))
            .child(self.frequency.render()).child(self.ignores.render())
            .child(self.impedance.render().when_some(self.rejection.as_ref().filter(|item| item.impedance.is_some()), |input, item|
            {
                input.child(div().mt_1().text_sm().p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                    .children(super::preview::review_issues(&item.review)))
            }))
            .when(total > 0, |panel| panel
                .child(status("csv-editor-pair-count",format!("복소 열 쌍 {}~{end}번 · 총 {total}개", self.offset+1)))
                .children(page.map(|(_,pair)| div().flex().flex_wrap().gap_2().child(pair.first.render()).child(pair.second.render())))
                .child(self.pair_pages.buttons(Page::Pair, self.offset, total, PAGE, cx)))
            .child(self.review_actions(visit, cx))
    }

    /// @brief 이전 명령을 만료해도 오류와 현재 검토 단추를 함께 드러내고 Tab 순서를 유지한다.
    fn review_actions(&self, visit: Visit, cx: &mut Context<Workspace>) -> Div
    {
        let check = control("csv-edit-review", "입력한 열 대응 검토", 410).track_focus(&self.review_focus.handle());
        let cancel = visit.command(control("csv-edit-cancel", "대응 편집 취소", 411), cx, |view, _|
        {
            view.import.csv_editor = None;
            Some(view.import.mapping_edit_focus.handle())
        });
        self.review_focus.track_input(div().flex().flex_col().gap_2()
            .when_some(self.error.as_ref(), |panel, error| panel.child(
                div().id("csv-edit-error").accessibility_id("csv-edit-error").role(Role::Alert)
                    .aria_label(error.clone()).child(error.clone())))
            .when_some(self.rejection.as_ref().filter(|item| item.impedance.is_none()),
                |panel, item| panel.children(super::preview::review_issues(&item.review)))
            .child(div().flex().flex_wrap().gap_2()
                .child(visit.invoke(check, cx, review))
                .child(self.cancel_focus.track(cancel))))
    }

    /// @brief 파서가 읽은 열 이름을 번호와 함께 페이지 단위로 표시한다.
    fn header_names(&self, cx: &mut Context<Workspace>) -> Div
    {
        let end = (self.names_offset+HEADER_PAGE).min(self.names.len());
        let names = self.names[self.names_offset..end].iter().enumerate().map(|(index,name)|
        {
            let index = self.names_offset+index;
            let label = if name.is_empty()
            {
                "이름 없음"
            }
            else
            {
                name
            };
            status(format!("csv-header-column-{index}"),format!("{index} · {label}"))
        });
        div().flex().flex_col().gap_2()
            .child(section_title("파일의 열 이름"))
            .child(div().flex().flex_wrap().gap_2().children(names))
            .child(self.header_pages.buttons(Page::Header, self.names_offset, self.names.len(), HEADER_PAGE, cx))
    }
}

/// @brief 지원하는 범위의 포트 수만 허용한다.
fn valid_count(count: &usize) -> bool
{
    (1..=SelectedCsvColumns::MAX_PORTS).contains(count)
}

/// @brief 행렬 적용과 수정 안내에서 주어진 파일 포트 수의 허용 범위를 동일하게 검사한다.
fn port_count(text: &str) -> Option<usize>
{
    text.trim().parse::<usize>().ok().filter(valid_count)
}

#[test]
fn csv_matrix_rejects_invalid_counts_until_the_input_is_corrected()
{
    for value in ["", "0", "1.5", "13", "-2"]
    {
        assert_eq!(port_count(value), None);
    }
    assert_eq!(port_count(" 2 "), Some(2));
    assert_eq!(port_count("12"), Some(12));
}

/// @brief 첫 행 여부는 문자열 대신 실제 논릿값으로 저장한다.
fn choice_value(key: &str, value: &str) -> Value
{
    if key == "header"
    {
        json!(value == "true")
    }
    else
    {
        json!(value)
    }
}

/// @brief 미지정 숫자는 0으로 채우지 않는다.
fn number_text(value: &Value) -> String
{
    if value.is_number()
    {
        value.to_string()
    }
    else
    {
        String::new()
    }
}

/// @brief 원래 순서대로 열 번호와 임피던스를 입력 문자열로 복구한다.
fn joined(value: &Value) -> String
{
    array(value).iter().map(number_text).collect::<Vec<_>>().join(", ")
}

/// @brief 각 형식 선택에는 표시 순서대로 독립적인 탭 순서를 지정한다.
fn choice_order(index: usize, choice: usize) -> isize
{
    60 + index as isize * 5 + choice as isize
}

/// @brief 부호 없는 정수가 아니면 유효하지 않은 입력으로 전달한다.
fn unsigned(value: &str) -> Value
{
    value.trim().parse::<u64>().ok().map_or(Value::Null, |value| json!(value))
}

/// @brief 전체 공란과 목록 사이의 공란을 구별한다.
fn pieces(value: &str) -> impl Iterator<Item = &str>
{
    (!value.trim().is_empty()).then_some(value).into_iter().flat_map(|input| input.split(',').map(str::trim))
}

/// @brief 실제 지원하는 포트 수를 확인한 뒤 주파수 입력으로 이동한다.
fn resize(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    workspace.update_results(|view,_|
    {
        if let Some(editor) = view.import.csv_editor.as_mut()
        {
            let Ok(text) = editor.count.value(cx) else { return; };
            let count = port_count(text);
            if let Some(count) = count
            {
                editor.set_ports(count,&scroll,window,cx);
                editor.frequency.handle(cx).focus(window,cx);
            }
            else
            {
                editor.begin_update();
                editor.count_error = true;
                if let Some(handle) = editor.count.select_for_correction(window, cx)
                {
                    handle.focus(window, cx);
                }
            }
        }
    });
    cx.notify();
}

/// @brief 검토에 성공한 경우에만 기존 열 대응을 바꾸고 편집 진입점으로 돌아간다.
fn review(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let scroll = workspace.scroll.clone();
    let focus = workspace.update_results(|view,project|
    {
        let file = view.import.csv_file.clone()?;
        let links = view.import.draft.as_ref().filter(|draft| std::rc::Rc::ptr_eq(&file, &draft.source))
            .map(|draft| draft.links.clone()).unwrap_or_default();
        let editor = view.import.csv_editor.as_mut()?;
        editor.begin_update();
        editor.count_error = false;
        let checked = editor.columns(cx).and_then(|columns|
        {
            super::Draft::checked(project, file, super::ImportFormat::Csv(columns), links)
        });
        match checked
        {
            Ok(draft) if draft.eligible() =>
            {
                view.import.draft = Some(draft);
                view.import.csv_editor = None;
                view.import.rejected = None;
                view.import.notice = Some(("입력한 열 대응으로 원문 검토를 완료했습니다.".to_owned(),false));
                return Some(view.import.mapping_edit_focus.handle());
            }
            Ok(draft) =>
            {
                let rejected = Rejection::new(draft.review, editor.impedance.value(cx).ok());
                let correct_impedance = rejected.impedance.is_some();
                editor.rejection = Some(rejected);
                if correct_impedance
                {
                    return editor.impedance.select_for_correction(window, cx);
                }
            }
            Err(error) => editor.error = Some(error.to_string()),
        }
        editor.review_focus.reveal_after_layout(&scroll);
        Some(editor.review_focus.handle())
    }).flatten();
    if let Some(focus) = focus
    {
        focus.focus(window,cx);
    }
    cx.notify();
}

/// @brief 텍스트 선택과 한글 조합은 이전 Z0 진단을 지우지 않으며, 실제 입력을 바꾸면 재검토가 필요하다.
#[test]
fn csv_impedance_correction_preserves_exact_rejected_text_until_edited()
{
    for text in ["50.00", "50.00, 0"]
    {
        let review = json!({"issues":[{"code":"E_SCHEMA","details":{"field_path":"mapping.z0_ohm"}}]});
        let rejected = Rejection::new(review, Some(text));
        assert_eq!(rejected.impedance.as_deref(), Some(text));
        assert!(!rejected.impedance_changed(None));
        assert!(!rejected.impedance_changed(Some(text)));
        assert!(rejected.impedance_changed(Some("50.00, 75.000")));
        assert!(rejected.impedance_changed(Some("")));
    }
}

/// @brief 제목이나 오류 문구에 Z0가 있어도 코어가 다른 열을 지목한 경우에는 검토 위치에 남긴다.
#[test]
fn csv_unrelated_diagnostics_do_not_follow_the_impedance_input()
{
    let review = json!({"issues":[{"code":"E_SCHEMA","message":"Z0","details":{"field_path":"mapping.pairs"}}]});
    let rejected = Rejection::new(review, Some("50,75"));
    assert!(rejected.impedance.is_none());
    assert!(!rejected.impedance_changed(Some("50")));
    assert!(Rejection::new(json!({"issues":[]}), Some("50")).impedance.is_none());
}
