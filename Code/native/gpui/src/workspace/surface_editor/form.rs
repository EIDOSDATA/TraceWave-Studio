//! @brief 저장된 필드 설명에서 표면층 편집과 독립 포함 설정을 구성한다.

use super::departure::Departure;
use super::view::area;
use super::{SurfaceEditor, Workspace, control, label, named_control, rows, section_title, text};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

impl SurfaceEditor
{
    /// @brief 같은 이름의 표면층도 UUID로 구분해 선택한다.
    pub(super) fn records(&self, cx: &mut Context<Workspace>) -> Div
    {
        let records = rows(&self.source.report["records"]["surface"]);
        let stack = &self.source.report["stack_review"];
        let mut list = area().child(section_title("표면층"))
            .child(control("surface-new", "표면층 추가", 1)
                .on_click(cx.listener(|workspace, _, window, cx|
                {
                    workspace.leave_surface(Departure::Select(None), window, cx);
                })));
        for (index, row) in records.iter().enumerate()
        {
            let Ok(id) = text(&row["id"]).parse::<Uuid>() else
            {
                continue;
            };
            let current = self.source.id == Some(id);
            let side = rows(&stack["surfaces"]).iter().find(|surface| surface["id"] == row["id"])
                .map_or("", |surface| match text(&surface["side"])
                {
                    "top" => "상면",
                    "bottom" => "하면",
                    _ => "미정",
                });
            let name = text(&row["name"]);
            let state = if current
            {
                " · 선택됨"
            }
            else
            {
                ""
            };
            list = list.child(named_control(format!("surface-record-{id}"),
                format!("{name} · {side} · {:.8}{state}", id.to_string()), 2 + index as isize)
                .aria_label(format!("{name} · {side} · {id}{state}"))
                .when(current, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    workspace.leave_surface(Departure::Select(Some(id)), window, cx);
                })));
        }
        list.child(self.source_summary())
    }

    /// @brief 종류, 방향, 피복과 재료는 코어에서 받은 선택지로만 바꾼다.
    fn choices(&self, field: &Value, index: isize, cx: &mut Context<Workspace>) -> Div
    {
        let key = text(&field["key"]);
        let title = text(&field["label"]);
        let choices = rows(&field["choices"]).iter().enumerate().map(|(order, choice)|
        {
            let value = text(&choice["value"]);
            let label = text(&choice["label"]);
            let selected = self.draft.fields.values[key] == value;
            let suffix = if value.is_empty()
            {
                "unknown"
            }
            else
            {
                value
            };
            let accessible = if selected
            {
                format!("{title} · {label} 선택됨")
            }
            else
            {
                format!("{title} · {label}")
            };
            let field_key = key.to_owned();
            let selection = choice["value"].clone();
            let target = &self.draft.options[key][order];
            let button = named_control(format!("surface-{key}-{suffix}"), label.to_owned(), index + order as isize)
                .aria_label(accessible).track_focus(&target.focus)
                .when(selected, |button| button.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                .on_click(cx.listener(move |workspace, _, _, cx|
                {
                    workspace.set_surface_field(&field_key, selection.clone(), cx);
                }));
            target.track(&self.scroll, button)
        });
        div().w_full().flex().flex_col().gap_1()
            .child(label(format!("surface-label-{key}"), title.to_owned()))
            .child(div().id(format!("surface-options-{key}")).role(Role::Group)
                .aria_label(title.to_owned()).flex().flex_wrap().gap_1().children(choices))
    }

    /// @brief 사각 피복의 위치와 본드플라이 공급 두께는 해당 조건에서만 편집한다.
    pub(super) fn dimensions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let fields = &self.draft.fields.values;
        let heading = if self.source.id.is_some()
        {
            "피복과 두께"
        }
        else
        {
            "새 표면층"
        };
        let mut panel = area().gap_1().child(section_title(heading));
        for (index, field) in rows(&self.source.report["fields"]).iter().enumerate()
        {
            let key = text(&field["key"]);
            if key == "supply_thickness" && fields["kind"] != "bondply"
            {
                continue;
            }
            if matches!(key, "x" | "y" | "width" | "height") && fields["coverage"] != "rectangle"
            {
                continue;
            }
            if let Some(note) = self.draft.notes.get(key)
            {
                panel = panel.child(note.render());
            }
            else if field["kind"] == "choice"
            {
                panel = panel.child(self.choices(field, 20 + index as isize * 6, cx));
            }
        }
        panel.child(label("surface-missing", "미정 수량은 빈칸으로 두십시오.".to_owned()))
    }

    /// @brief 표시와 STEP 출력, 해석 포함은 서로 영향을 주지 않는 별도 명령으로 제시한다.
    fn inclusion_flags(&self, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let fields = rows(&self.source.report["fields"]);
        let mut flags = div().id("surface-flags").accessibility_id("surface-flags")
            .role(Role::Group).aria_label("표시와 포함 범위").w_full().flex().flex_wrap().gap_1();
        for (index, field) in fields.iter().filter(|field| field["kind"] == "bool").enumerate()
        {
            let key = text(&field["key"]).to_owned();
            let enabled = self.draft.fields.values[&key] == true;
            let state = if enabled
            {
                "켜짐"
            }
            else
            {
                "꺼짐"
            };
            let title = format!("{} · {state}", text(&field["label"]));
            let target = &self.draft.options[&key][0];
            let button = named_control(format!("surface-{key}"), title, 110 + index as isize)
                .track_focus(&target.focus)
                .when(enabled, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |workspace, _, _, cx|
                {
                    workspace.set_surface_field(&key, Value::Bool(!enabled), cx);
                }));
            flags = flags.child(target.track(&self.scroll, button));
        }
        flags
    }

    /// @brief 배치도와 원래 행 번호, 치수와 변경 사유를 같은 열에서 보며 수정한다.
    pub(super) fn options(&self, preview: Div, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = area().gap_1().child(self.inclusion_flags(cx))
            .child(section_title("사각 개구"))
            .child(label("surface-open-guide", "한 줄에 X Y 폭 길이 · mm · 미정은 - · 최대 8개".to_owned()))
            .child(preview);
        for (index, input) in self.draft.openings.iter().enumerate()
        {
            let handle = input.handle();
            let remove = named_control(format!("surface-open-remove-{index}"), "제거", 121 + 2 * index as isize)
                .aria_label(format!("개구 {} 제거", index + 1)).flex_none()
                .on_click(cx.listener(move |workspace, _, window, cx|
                {
                    if let Some(editor) = &workspace.surface_editor
                        && editor.draft.openings.get(index).is_some_and(|row| row.handle() == handle)
                    {
                        workspace.change_surface_openings(Some(index), window, cx);
                    }
                }));
            panel = panel.child(div().id(input.row_id("surface-open-row")).w_full().flex().items_end().gap_1()
                .child(input.render().flex_1()).child(remove));
        }
        panel.when(self.draft.openings.len() < 8, |panel| panel.child(
            control("surface-open-add", "개구 추가", 140)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.change_surface_openings(None, window, cx)))))
            .child(self.draft.reason.render())
    }
}

impl Workspace
{
    /// @brief 선택 속성 또는 표시 상태 하나만 교체한다.
    fn set_surface_field(&mut self, key: &str, value: Value, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.surface_editor
            && editor.review.is_none() && editor.applied.is_none()
        {
            editor.draft.fields.values.insert(key.to_owned(), value);
            editor.invalidate(cx);
        }
    }

    /// @brief 한글 조합 중에는 기존 개구 입력란을 교체하지 않는다.
    fn change_surface_openings(&mut self, remove: Option<usize>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.surface_editor
            && editor.review.is_none() && editor.applied.is_none() && editor.departure.is_none()
        {
            match editor.draft.change_row(remove, &editor.scroll, window, cx)
            {
                Ok(()) => editor.invalidate(cx),
                Err(error) =>
                {
                    editor.error = Some(error.to_string());
                    cx.notify();
                }
            }
        }
    }
}
