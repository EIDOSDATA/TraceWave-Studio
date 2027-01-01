//! @brief 검토한 제조 목록과 같은 표시 층의 그림 사이에서만 초점을 옮긴다.

use super::mapping::{Pair, pairs};
use super::selection::PAGE;
use super::*;
use gpui::KeyDownEvent;

#[cfg(test)]
mod tests;

/// @brief 표시 층은 검토 해시에 포함되지 않으므로 입력을 시작한 화면과 층도 묶는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Source
{
    hash: String,
    visit: Uuid,
    tab: Tab,
    active: Uuid,
}

impl Source
{
    /// @brief 검토 전이거나 원본이 바뀐 화면에는 이동 명령을 붙이지 않는다.
    pub(super) fn capture(view: &OutputView) -> Option<Self>
    {
        if view.mode != Mode::Pcb || !view.detail.is_null() || view.preview["format"] != view.pcb.format()
            || !same_snapshot(view.snapshot.as_ref()?, &view.preview["snapshot"])
        {
            return None;
        }
        Self::read(&view.preview, view.pcb.tab, view.visit.id())
    }

    /// @brief 같은 해시를 공유하는 세 탭에서 지연된 명령을 구별한다.
    fn read(review: &Value, tab: Tab, visit: Uuid) -> Option<Self>
    {
        let hash = review["review_hash"].as_str().filter(|hash| !hash.is_empty())?;
        Some(Self
        {
            hash: hash.to_owned(),
            visit,
            tab,
            active: uuid(&review["pcb_preview"]["view_layer_id"])?,
        })
    }

    /// @brief 이미 다른 층이나 보존 기록으로 넘어간 뒤에는 예전 단추를 무시한다.
    pub(super) fn matches(&self, view: &OutputView) -> bool
    {
        Self::capture(view).as_ref() == Some(self)
    }
}

/// @brief 게시 가능한 같은 검토에서 유일하게 대응하는 원본 층과 파일만 연결한다.
pub(super) fn reviewed(review: &Value) -> Vec<Pair>
{
    if review["format"] != "gerber_job" || review["can_build"] != true
    {
        return Vec::new();
    }
    pairs(&review["pcb_preview"], rows(&review["desktop_cam"]["job"]["FilesAttributes"]))
}

/// @brief 전층 제조 순서로 연결된 행만 이동하며 외곽·드릴과 등록 자료는 건너뛴다.
fn destination<'a>(links: &'a [Pair], current: Uuid, key: &str) -> Option<&'a Pair>
{
    let at = links.iter().position(|pair| pair.layer == current)?;
    match key
    {
        "up" => links.get(at.checked_sub(1)?),
        "down" => links.get(at + 1),
        "home" => links.first(),
        "end" => links.last(),
        _ => None,
    }
}

impl OutputView
{
    /// @brief 그림에서 목록을 열 때 현재 표시 층을 유지하고 대응 파일에 초점을 둔다.
    fn locate_file(&mut self, source: &Source) -> Option<FocusHandle>
    {
        if source.tab != Tab::Gerber || !source.matches(self)
            || !reviewed(&self.preview).iter().any(|pair| pair.layer == source.active)
        {
            return None;
        }
        self.pcb.tab = Tab::Job;
        Some(self.pcb.file_row.handle())
    }

    /// @brief 화면에 보이는 단추와 그림의 Enter 명령이 같은 파일 행을 찾는다.
    pub(super) fn file_button(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let source = Source::capture(self)?;
        if source.tab != Tab::Gerber
        {
            return None;
        }
        let button = crate::workspace::named_control(format!("pcb-find-file-{}", source.visit), "제조 목록에서 찾기", 185)
            .accessibility_id("pcb-find-file");
        let action = command(button, cx, move |view, _, _| Ok(view.locate_file(&source)));
        Some(div().flex().flex_wrap().items_center().gap_2()
            .child(self.pcb.locate.track(action))
            .child(label("pcb-find-key", "← → 층 전환 · Enter 찾기".to_owned()))
            .child(label("pcb-gerber-scope", "출력 대상 · 검토한 전층".to_owned())
                .text_color(rgb(0x133d72)).font_weight(gpui::FontWeight::SEMIBOLD)))
    }

    /// @brief 표시를 바꾼 뒤에도 기존 출력 조건과 원본 층 목록의 쪽을 맞춘다.
    fn show_pair(&mut self, project: &Project, pair: &Pair) -> Result<()>
    {
        self.display_pcb_layer(project, pair.layer)?;
        self.pcb.layers.start = pair.layer_index / PAGE * PAGE;
        Ok(())
    }

    /// @brief 생성 전 파일을 선택하면 해당 층의 그림으로 돌아가며 게시 요청은 만들지 않는다.
    pub(super) fn file_action(
        &self, button: Stateful<Div>, pair: &Pair, source: &Source, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let selected = pair.layer == source.active;
        let pair = pair.clone();
        let target = source.clone();
        let button = command(button, cx, move |view, project, _|
        {
            if target.tab != Tab::Job || !target.matches(view) || !reviewed(&view.preview).contains(&pair)
            {
                return Ok(None);
            }
            view.show_pair(project, &pair)?;
            view.pcb.tab = Tab::Gerber;
            Ok(Some(view.pcb.picture.handle()))
        });
        if selected
        {
            let cursor = source.clone();
            // 배치 뒤의 스크롤은 앞의 파일과 현재 행을 함께 측정하는 표에 맡긴다.
            return div().min_w_0().child(button.track_focus(&self.pcb.file_row.handle())
                .on_key_down(cx.listener(move |view, event, window, cx|
                {
                    file_key(view, &cursor, event, window, cx);
                })));
        }
        div().min_w_0().child(button)
    }
}

/// @brief 그림이 초점을 가진 동안에만 현재 파일 찾기를 실행한다.
pub(super) fn locate(workspace: &mut Workspace, source: &Source, window: &mut Window, cx: &mut Context<Workspace>)
{
    let handle = workspace.edit_output(|view, _|
    {
        if !view.pcb.picture.handle().is_focused(window)
        {
            return None;
        }
        view.locate_file(source)
    }).flatten();
    if let Some(handle) = handle
    {
        handle.focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }
}

/// @brief 목록의 방향키는 현재 층과 오른쪽 속성만 바꾸며 선택한 파일 행을 가리지 않는다.
fn file_key(
    workspace: &mut Workspace, source: &Source, event: &KeyDownEvent,
    window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift
    {
        return;
    }
    let scroll = workspace.scroll.clone();
    let handled = workspace.edit_output(|view, project|
    {
        if source.tab != Tab::Job || !source.matches(view) || !view.pcb.file_row.handle().is_focused(window)
        {
            return None;
        }
        let links = reviewed(&view.preview);
        let pair = destination(&links, source.active, &event.keystroke.key)?;
        view.error = view.show_pair(project, pair).err().map(|error| error.to_string());
        view.pcb.file_row.reveal_after_layout(&scroll);
        Some(())
    });
    if handled.flatten().is_some()
    {
        cx.stop_propagation();
        cx.notify();
    }
}
