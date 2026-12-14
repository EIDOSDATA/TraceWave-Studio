//! @brief 파일 포트와 프로젝트 급전, 설계·교정 기준면의 출처를 확인하는 대응 편집기다.

use super::{Draft, Editor, array};
use super::editor::review;
use super::super::{Tab, Workspace, control, impedance, section_title, status};
use super::super::visit::Visit;
use gpui::{Context, Div, Role, div, prelude::*, rgb};

impl Editor
{
    /// @brief 입력 중인 포트와 원문이 일치할 때만 선택을 변경한다.
    fn choose(
        &self, visit: Visit, id: &'static str, text: &'static str, position: usize, cx: &mut Context<Workspace>,
        action: impl Fn(&mut Self) + 'static,
    ) -> Div
    {
        let token = self.source;
        let selected = self.index;
        self.focus[position].track(visit.command(control(id, text, 80 + position as isize), cx, move |view, _|
        {
            if view.tab != Tab::Import
            {
                return None;
            }
            let editor = view.import.port_editor.as_mut()?;
            if editor.source != token || editor.index != selected
            {
                return None;
            }
            editor.error = None;
            action(editor);
            Some(editor.focus[position].handle())
        }))
    }

    /// @brief 선택을 한 칸씩 옮겨도 다른 파일 포트의 직접 입력과 원문 순서를 그대로 둔다.
    fn selection(&self, visit: Visit, cx: &mut Context<Workspace>) -> Div
    {
        let last = self.feeds.last().is_some_and(|feed| self.items[self.index].id == Some(feed.id));
        let title = if last
        {
            "급전 연결 해제"
        }
        else
        {
            "다음 프로젝트 급전"
        };
        div().flex().flex_wrap().gap_2()
            .when(self.items.len() > 1, |row| row
                .child(self.choose(visit, "import-port-prev", "이전 파일 포트", 1, cx, |editor|
                {
                    editor.index = (editor.index + editor.items.len() - 1) % editor.items.len();
                }))
                .child(self.choose(visit, "import-port-next", "다음 파일 포트", 2, cx, |editor|
                {
                    editor.index = (editor.index + 1) % editor.items.len();
                })))
            .when(!self.feeds.is_empty(), |row| row.child(self.choose(
                visit, "import-port-feed", title, 3, cx, |editor|
                {
                    let item = &mut editor.items[editor.index];
                    let next = editor.feeds.iter().position(|feed| Some(feed.id) == item.id)
                        .map_or(0, |offset| offset + 1);
                    item.id = editor.feeds.get(next).map(|feed| feed.id);
                    item.use_design = false;
                })))
    }

    /// @brief 각 포트의 원문 참조값과 직접 지정한 조건을 분리하고 검토와 등록을 구별한다.
    pub(in crate::result_view::import) fn render(&self, draft: &Draft, visit: Visit, cx: &mut Context<Workspace>) -> Div
    {
        let index = self.index;
        let port = &self.items[index];
        let feed = self.feed(index);
        let source = &draft.original;
        let recorded = source["reference_planes"][index].as_str().unwrap_or("미정");
        let name = source["port_names"][index].as_str().unwrap_or("미정");
        let title = format!("파일 포트 P{} · 총 {}개 · {name} · {}", index + 1, self.items.len(), impedance(&source["z0_ohm"][index]));
        let selected = match (port.id, feed)
        {
            (_, Some(feed)) => format!("{} · {}", feed.name, feed.id),
            (Some(id), None) => format!("{id} · 현재 개정에서 찾을 수 없음"),
            (None, _) => "미지정 · 파일 포트 유지".to_owned(),
        };
        let design = feed.and_then(|feed| feed.plane.as_deref());
        let plane_action = if port.use_design
        {
            "직접 입력으로 복귀"
        }
        else
        {
            "설계 기준면 사용"
        };
        let heading = div().id("import-port-source").accessibility_id("import-port-source")
            .role(Role::Group).aria_label(title.clone()).p_2().bg(rgb(0xe7f1ff))
            .focus(|style| style.bg(rgb(0xd3e6ff))).child(title);
        let token = self.source;
        div().flex().flex_col().gap_2().min_w_0()
            .child(section_title("열과 포트 대응"))
            .child(status("import-port-file", format!("{} · 편집 개정 {}", draft.source.name(), self.revision)))
            .child(self.focus[0].track(heading))
            .when_some(self.error.as_ref(), |panel, message| panel.child(div().id("import-port-error")
                .accessibility_id("import-port-error").role(Role::Alert).aria_label(message.clone())
                .bg(rgb(0xffefed)).p_2().child(message.clone())))
            .child(self.selection(visit, cx))
            .child(status("import-port-choice", format!("프로젝트 급전 · {selected}")))
            .child(status("import-port-count", format!("프로젝트 급전 {}개 · 한 급전을 여러 파일 포트에 연결할 수 없습니다.", self.feeds.len())))
            .child(status("import-port-original-plane", format!("원문 기준면 · {recorded}")))
            .child(status("import-port-design-plane", format!("설계 기준면 · {}", design.unwrap_or("미정"))))
            .when(design.is_some(), |panel| panel.child(self.choose(
                visit, "import-port-use-design", plane_action, 4, cx, |editor|
                {
                    let item = &mut editor.items[editor.index];
                    item.use_design = !item.use_design;
                })))
            .when(!port.use_design, |panel| panel.child(div().flex().min_w_0().child(port.plane.render())))
            .when(port.use_design, |panel| panel.child(status("import-port-design-used",
                "사용자 선택으로 설계 기준면을 명시합니다. 직접 입력은 편집 중에 보존됩니다.".to_owned())))
            .child(status("import-port-warning",
                "기준면은 대응 정보입니다. 교정·정렬·임피던스 변환은 실행하지 않습니다.".to_owned())
                .p_2().bg(rgb(0xfff6e8)))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.focus[5].track(visit.command(control("import-port-cancel", "대응 편집 취소", 86), cx, move |view, _|
                {
                    if view.tab != Tab::Import || view.import.port_editor.as_ref()?.source != token
                    {
                        return None;
                    }
                    view.import.port_editor = None;
                    Some(view.import.ports_focus.handle())
                })))
                .child(self.focus[6].track(visit.invoke(control("import-port-confirm", "대응 다시 검토", 87), cx, review))))
    }
}

impl Draft
{
    /// @brief 직접 지정한 급전과 기준면을 가져오기 전의 원래 기준면과 나란히 표시한다.
    pub(in crate::result_view::import) fn port_summary(&self) -> Div
    {
        let mut panel = div().flex().flex_col().gap_1();
        for (index, _) in array(&self.original["port_ids"]).iter().enumerate()
        {
            let feed = self.links.ids.get(index).copied().flatten();
            let plane = self.links.planes.get(index).and_then(Option::as_deref);
            if feed.is_some() || plane.is_some()
            {
                let original = self.original["reference_planes"][index].as_str().unwrap_or("미정");
                let feed = feed.map_or_else(|| "미지정".to_owned(), |id| id.to_string());
                panel = panel.child(status(format!("import-port-link-{index}"),
                    format!("P{} · 급전 {feed} · 원문 기준면 {original} · 명시 기준면 {}",
                        index + 1, plane.unwrap_or("원문 유지"))));
            }
        }
        panel
    }
}
