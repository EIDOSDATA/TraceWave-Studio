//! @brief 봉인된 미리보기의 층 대응표와 실제 원본 경계를 같은 선택으로 표시한다.

use super::*;
use crate::workspace::control_frame_base;
use gpui::KeyDownEvent;
use selection::PAGE;

mod gerber;
mod kicad;

/// @brief 같은 이름의 다른 층이나 사용 여부가 미정인 층으로 전환하지 않는다.
pub(super) fn available(review: &Value, id: Uuid) -> bool
{
    rows(&review["pcb_preview"]["layers"]).iter().any(|row|
    {
        uuid(&row["id"]) == Some(id) && row["selected"] == true && row["target_label"].is_string()
    })
}

/// @brief 새 미리보기의 도형과 표시 층만 바뀌어야 하며 빈 검토 둘을 같은 원본으로 보지 않는다.
pub(super) fn same_review(previous: &Value, next: &Value, layer: Uuid) -> bool
{
    let before = &previous["pcb_preview"];
    let after = &next["pcb_preview"];
    previous["review_hash"].as_str().is_some_and(|digest| !digest.is_empty())
        && same_snapshot(&previous["snapshot"], &next["snapshot"])
        && ["project_id", "profile", "format", "options", "review_hash", "can_build", "omissions", "desktop_cam"]
            .into_iter().all(|key| previous[key] == next[key])
        && ["layers", "coordinate_policy", "scale", "footprints"].into_iter().all(|key| before[key] == after[key])
        && uuid(&after["view_layer_id"]) == Some(layer) && available(next, layer)
        && rows(&next["pages"]).first().is_some_and(|page| page["primitives"].is_array())
}

/// @brief 표시 가능한 층만 원문 순서로 찾아 이동하고 양 끝에서 되감지 않는다.
pub(super) fn destination(review: &Value, key: &str) -> Option<(usize, Uuid)>
{
    let meta = &review["pcb_preview"];
    let active = uuid(&meta["view_layer_id"])?;
    let candidates = rows(&meta["layers"]).iter().enumerate().filter_map(|(i, row)|
    {
        if row["selected"] != true || !row["target_label"].is_string()
        {
            return None;
        }
        Some((i, uuid(&row["id"])?))
    }).collect::<Vec<_>>();
    let index = candidates.iter().position(|(_, id)| *id == active)?;
    match key
    {
        "left" | "up" => candidates.get(index.checked_sub(1)?),
        "right" | "down" => candidates.get(index + 1),
        "home" => candidates.first(),
        "end" => candidates.last(),
        _ => None,
    }.copied()
}

/// @brief 그림에 초점이 있을 때만 방향키로 표시 층을 이동한다.
fn layer_key(
    workspace: &mut Workspace, source: &navigation::Source, event: &KeyDownEvent,
    window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift
    {
        return;
    }
    if event.keystroke.key == "enter"
    {
        navigation::locate(workspace, source, window, cx);
        return;
    }
    let scroll = workspace.scroll.clone();
    let changed = workspace.edit_output(|view, project|
    {
        if !view.pcb.picture.handle().is_focused(window) || !source.matches(view)
            || !matches!(view.pcb.tab, Tab::Gerber | Tab::KiCad)
        {
            return false;
        }
        let Some((index, layer)) = destination(&view.preview, event.keystroke.key.as_str()) else
        {
            return false;
        };
        view.error = view.display_pcb_layer(project, layer).err().map(|error| error.to_string());
        if view.error.is_none()
        {
            view.pcb.layers.start = index / PAGE * PAGE;
            if view.pcb.tab == Tab::KiCad
            {
                view.pcb.picture.reveal_after_layout(&scroll);
            }
        }
        true
    });
    if changed == Some(true)
    {
        cx.stop_propagation();
        cx.notify();
    }
}

/// @brief 실제 사용 여부가 미정인 이미지와 사용하지 않기로 한 이미지를 구분한다.
pub(super) fn layer_status(row: &Value) -> &'static str
{
    match row["state"].as_str()
    {
        Some("not_used") => "사용 안 함",
        Some("unknown") => "사용 미정",
        Some("explicit_conductor" | "used") if row["selected"] == true => "포함",
        _ => "대응 미확정",
    }
}

/// @brief KiCad의 단독 풋프린트에서는 매핑된 층이어도 소유하지 않은 넷과 패드를 출력하지 않는다.
fn meaning(row: &Value, footprint: bool) -> &'static str
{
    if row["selected"] != true
    {
        return "파일에서 제외";
    }
    match row["role"].as_str()
    {
        Some("conductor") if footprint => "선택 부품 패드",
        Some("conductor") => "넷 대응 확인",
        Some("solder_mask") => "마스크 개구",
        Some("solder_paste") => "페이스트 개구",
        _ => "원문 확인",
    }
}

/// @brief 원본 층 이름과 일치할 때만 코어가 덧붙인 좌표와 축척의 구분 기호를 바꾼다.
fn picture_description(layer: &str, caption: &str) -> String
{
    if caption.strip_prefix(layer) == Some(" / 위에서 본 원본 좌표 / 1:1")
    {
        return format!("{layer} · 위에서 본 원본 좌표 · 1:1");
    }
    caption.to_owned()
}

impl OutputView
{
    /// @brief 서비스가 그린 원본 좌표를 사용해 사용 중인 층만 선택 가능하게 표시한다.
    pub(super) fn pcb_picture(&self, cx: &mut Context<Workspace>) -> Div
    {
        let cam = self.pcb.tab == Tab::Gerber;
        let footprint = self.pcb.format() == "kicad_mod";
        let meta = &self.preview["pcb_preview"];
        let layers = rows(&meta["layers"]);
        let active = layers.iter().find(|row| row["id"] == meta["view_layer_id"])
            .and_then(|row| row["name"].as_str()).unwrap_or("미기록");
        let files = rows(&self.preview["desktop_cam"]["job"]["FilesAttributes"]);
        let picture = rows(&self.preview["pages"]).first().map(|page|
        {
            let description = page["viewports"][0]["label"].as_str()
                .filter(|name| !name.trim().is_empty()).unwrap_or("봉인 원본의 PCB 미리보기");
            div().id("pcb-preview-area").accessibility_id("pcb-preview-area")
                .role(Role::Group).aria_label("현재 표시 층의 형상")
                .w_full().min_w_0().pt_1()
                .when_some(navigation::Source::capture(self), |area, source|
                {
                    area.on_key_down(cx.listener(move |view, event, window, cx|
                    {
                        layer_key(view, &source, event, window, cx);
                    }))
                })
                .child(paper::preview_panel(Rc::new(page.clone()), picture_description(active, description),
                    "pcb-preview-image", 196., Some(&self.pcb.picture.handle())))
        });
        let included = layers.iter().filter(|row| row["selected"] == true).count();
        let count = format!("포함 {included}개 · 제외 {}개", layers.len() - included);
        let list = &self.pcb.layers;
        let header = if cam
        {
            ["원본 층", "생성 파일", "포함 상태", "파일 역할과 극성"]
        }
        else
        {
            ["원본 층과 객체", "교환 층과 의미", "지원 상태", "누락과 변경"]
        };
        let spans = if cam
        {
            [1; 4]
        }
        else
        {
            kicad::COLUMNS
        };
        let mut table = div().id("pcb-layer-table").accessibility_id("pcb-layer-table")
            .role(Role::Table).aria_label("기판 원본과 교환 대상 대응").aria_column_count(4)
            .aria_row_count(layers.len().saturating_sub(list.start).min(PAGE) + 1)
            .w_full().min_w_0().border_1().border_color(rgb(0xd5deea))
            .child(div().id("pcb-layer-header").role(Role::Row).aria_row_index(0)
                .grid().grid_cols(spans.iter().sum()).gap_1().bg(rgb(0xe8edf4)).p_2()
                .children(header.into_iter().enumerate().map(|(i, name)|
                {
                    div().id(format!("pcb-layer-head-{i}")).col_span(spans[i]).role(Role::ColumnHeader)
                        .aria_column_index(i).aria_label(name).child(name)
                })));
        let links = navigation::reviewed(&self.preview);
        for (index, row) in layers.iter().enumerate().skip(list.start).take(PAGE)
        {
            let file = links.iter().find(|pair| pair.layer_index == index).and_then(|pair| files.get(pair.file_index));
            table = table.child(self.layer_row(index, row, file, spans, cx));
        }
        let mapping = div().min_w_0().flex().flex_col().gap_1().child(table)
            .when(layers.len() > PAGE, |panel| panel.child(list.navigation(layers.len(), true, cx)));
        if !cam
        {
            return kicad::layout(picture, mapping, active, count, footprint, &self.pcb.picture, &self.pcb.kicad_scope);
        }
        let selected = uuid(&meta["view_layer_id"]);
        let active_file = links.iter().find(|pair| Some(pair.layer) == selected);
        let find = active_file.and_then(|_| self.file_button(cx));
        let correspondence = div().w_full().min_w_0().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().gap_2()
                .child(label("pcb-display-layer", format!("표시 층 {active} · 그림에서 방향키로 전환")))
                .child(label("pcb-layer-count", count)))
            .child(label("pcb-layer-heading", "Gerber 교환 · 원본 층과 제조 파일".to_owned()))
            .child(mapping);
        gerber::layout(correspondence, picture, active_file, files, &self.pcb.picture, find)
    }

    /// @brief 실제 파일 대응과 극성을 원래 항목에 묶고 접근성 이름에 선택 상태를 포함한다.
    fn layer_row(
        &self, index: usize, row: &Value, file: Option<&Value>, spans: [u16; 4], cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let name = row["name"].as_str().unwrap_or("원본 층");
        let cam = self.pcb.tab == Tab::Gerber;
        let fallback = if cam { "생성 파일 없음" } else { "지정 없음" };
        let target = row["target_label"].as_str().unwrap_or(fallback);
        let status = layer_status(row);
        let (mut title, change) = if let Some(file) = file
        {
            let (role, polarity) = cam::cam_file_attributes(file);
            (format!("{name} · {role} · {target} · {polarity} · {status}"), format!("{role} · {polarity}"))
        }
        else
        {
            let change = if cam && row["selected"] == true
            {
                "파일 역할 미정"
            }
            else
            {
                meaning(row, self.pcb.format() == "kicad_mod")
            };
            (format!("{name} · {target} · {status}"), change.to_owned())
        };
        let active = row["selected"] == true && row["id"].is_string()
            && row["id"] == self.preview["pcb_preview"]["view_layer_id"];
        let cell = div().id(format!("pcb-layer-source-{index}")).col_span(spans[0]).role(Role::Cell).aria_column_index(0).min_w_0();
        let cell = if let Some(layer) = uuid(&row["id"]) && row["selected"] == true
            && let Some(source) = navigation::Source::capture(self)
        {
            if active
            {
                title.push_str(" · 선택됨");
            }
            // 같은 행 번호라도 검토 형식이나 표시 층을 바꾸면 이전 단추를 재사용하지 않는다.
            let button = control_frame_base(format!("pcb-layer-{}-{index}", self.visit.id()), title, 220 + (index % PAGE) as isize)
                .accessibility_id(format!("pcb-layer-{index}"))
                .child(name.to_owned()).border_1().border_color(rgb(0xd5deea))
                .when(active, |button| button.bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)))
                .hover(|button| button.bg(rgb(0xf0f5fc)))
                .focus(|button| button.border_color(rgb(0x1464ce)));
            cell.child(self.pcb.layers.track(index, command(button, cx, move |view, project, _|
            {
                if !source.matches(view) || uuid(&view.preview["pcb_preview"]["layers"][index]["id"]) != Some(layer)
                {
                    return Ok(None);
                }
                view.display_pcb_layer(project, layer)?;
                Ok(None)
            })))
        }
        else
        {
            cell.child(label(format!("pcb-layer-unused-{index}"), name.to_owned()).aria_value(title))
        };
        div().id(format!("pcb-layer-row-{index}")).accessibility_id(format!("pcb-layer-row-{index}"))
            .role(Role::Row).aria_row_index(index % PAGE + 1)
            .grid().grid_cols(spans.iter().sum()).items_center().gap_1().p_1()
            .when(index % 2 == 1, |line| line.bg(rgb(0xf4f7fb)))
            .when(active, |line| line.bg(rgb(0xe7f1ff)))
            .when(!cam && row["state"] == "unknown", |line| line.bg(rgb(0xfff6e8)).text_color(rgb(0x794500)))
            .child(cell).children([target.to_owned(), status.to_owned(), change].into_iter().enumerate().map(|(i, text)|
            {
                let id = format!("pcb-layer-cell-{index}-{}", i + 1);
                div().id(id.clone()).accessibility_id(id).col_span(spans[i + 1]).role(Role::Cell).aria_column_index(i + 1)
                    .min_w_0().aria_label(text.clone()).child(text)
            }))
    }
}

#[cfg(test)]
mod tests
{
    use super::picture_description;

    /// @brief 층 이름의 빗금과 다른 좌표 설명은 원문 그대로 둔다.
    #[test]
    fn picture_keeps_the_source_layer_name()
    {
        let mask = "상부 마스크 / 명시 사용";
        let label = format!("{mask} / 위에서 본 원본 좌표 / 1:1");
        assert_eq!(picture_description(mask, &label), "상부 마스크 / 명시 사용 · 위에서 본 원본 좌표 · 1:1");
        assert_eq!(picture_description("상부 마스크", &label), label);
        assert_eq!(picture_description(mask, mask), mask);
        let other = format!("{mask} / 부품 원점 / 2:1");
        assert_eq!(picture_description(mask, &other), other);
    }
}
