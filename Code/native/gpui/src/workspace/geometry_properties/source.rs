//! @brief 선택 도체의 봉인 출처와 현재 값의 비교를 읽기 전용으로 표시한다.

use gpui::{ClipboardItem, Context, Div, FocusHandle, KeyDownEvent, PathPromptOptions, Role, Window,
    div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

use super::{Workspace, control, label, section_title};

mod history;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page
{
    Values,
    Assumptions,
    History,
}

pub(super) struct SourceView
{
    report: Value,
    revision: Uuid,
    page: Page,
    history: history::View,
    focus: FocusHandle,
    pdf_focus: FocusHandle,
    picking: Option<Uuid>,
    notice: Option<(String,bool)>,
}

impl SourceView
{
    pub(super) fn render(&self, caption: &str, cx: &mut Context<Workspace>) -> Div
    {
        let record = &self.report["adoption"];
        let evidence = &record["evidence"];
        let title = record["label"].as_str().map_or_else(|| caption.to_owned(), |label| format!("{caption} · {label}"));
        let mut panel = div().w_full().flex().flex_col().gap_2().p_3().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("출처와 채택 이력"))
            .child(label("geometry-source-title",title))
            .child(label("geometry-source-current",format!("현재 편집 개정 {}",text(&self.report["revision_id"]))))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("geometry-source-close","속성으로 돌아가기",48).track_focus(&self.focus)
                    .on_click(cx.listener(|workspace,_,window,cx| workspace.close_geometry_source(window,cx))))
                .when(self.picking.is_none() && evidence["path"].as_str().is_some_and(|path| path.to_ascii_lowercase().ends_with(".pdf"))
                    && evidence["sha256"].is_string(), |row| {
                        row.child(control("geometry-source-open-pdf","원문 PDF 선택 및 열기",49)
                            .track_focus(&self.pdf_focus)
                            .on_click(cx.listener(|workspace,_,window,cx| workspace.choose_geometry_source_pdf(window,cx))))
                    })
                .child(control("geometry-source-copy",if self.page == Page::History {"변경 정보 복사"} else {"상세 복사"},50)
                    .on_click(cx.listener(|workspace,_,_,cx| workspace.copy_geometry_source(cx)))))
            .when_some(self.notice.as_ref(),|panel,(message,failed)| panel.child(div().id("geometry-source-notice")
                .accessibility_id("geometry-source-notice").role(if *failed {Role::Alert} else {Role::Status})
                .aria_label(message.clone()).child(message.clone())))
            .on_key_down(cx.listener(|workspace,event: &KeyDownEvent,window,cx| {
                if event.keystroke.key == "escape"
                {
                    workspace.close_geometry_source(window,cx);
                    cx.stop_propagation();
                }
            }));
        let tabs = [("geometry-source-values", "원문 / 채택값", Page::Values),
            ("geometry-source-assumptions", "가정 / 생략", Page::Assumptions), ("geometry-source-history", "변경 이력", Page::History)];
        panel = panel.when(!record.is_null(), |panel| {
            panel.child(label("geometry-source-base",format!("채택 전 개정 {}",text(&record["base_revision"]))))
        }).child(div().id("geometry-source-tabs").accessibility_id("geometry-source-tabs").role(Role::TabList)
                .aria_label("도체 출처 상세").flex().flex_wrap().gap_2()
                .children(tabs.into_iter().enumerate().filter(|(_, (_, _, page))| *page != Page::Assumptions || !record.is_null())
                    .map(|(index, (id, title, page))| {
                    let selected = self.page == page;
                    control(id,title,51 + index as isize).role(Role::Tab).aria_selected(selected)
                        .when(selected, |tab| tab.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |workspace,_,_,cx| {
                            workspace.open_geometry_source_page(page, cx);
                        }))
                })));
        if self.page == Page::History
        {
            return panel.child(self.history.render(record, cx));
        }
        if record.is_null()
        {
            return panel.child(label("geometry-source-ref",format!("저장 출처 · {}",text(&self.report["source_ref"]))))
                .child(label("geometry-source-no-adoption","이 도체에 연결된 템플릿 채택 기록이 없습니다.".to_owned()));
        }
        if self.page == Page::Assumptions
        {
            return panel.child(assumptions(record));
        }
        panel = panel.child(div().bg(rgb(0xe8eff7)).p_2().child(columns(["입력","원문","채택 당시","현재 값","상태"])));
        for (index,row) in rows(&record["values"]).iter().enumerate()
        {
            let values = ["label","original","adopted","current","status"].map(|key| text(&row[key]));
            let accessible = format!("{} · 원문 {} · 채택 당시 {} · 현재 {} · {}",values[0],values[1],values[2],values[3],values[4]);
            let id = format!("geometry-source-value-{index}");
            panel = panel.child(div().id(id.clone()).accessibility_id(id).role(Role::Group).aria_label(accessible)
                .border_b_1().border_color(rgb(0xd0d8e3)).p_2().child(columns(values)));
        }
        panel.child(section_title("보존한 원문 위치와 근거"))
            .children(rows(&record["source"]["references"]).iter().enumerate().map(|(index,reference)| {
                label(format!("geometry-source-reference-{index}"),text(reference).to_owned())
            }))
            .children([("path","보존 경로"),("sha256","원문 SHA-256"),("locator","원문 위치"),("archive_path","원문 묶음"),
                ("archive_sha256","묶음 SHA-256"),("inner_member","내부 원문"),("inner_sha256","내부 원문 SHA-256")]
                .into_iter().filter_map(|(key,title)| {
                    let value = evidence[key].as_str()?;
                    Some(label(format!("geometry-source-{key}"),format!("{title} · {value}")))
                }))
            .child(label("geometry-source-original-digest",format!("보존 사본 SHA-256 {}",text(&record["source_hash"]))))
            .child(label("geometry-source-record-digest",format!("채택 기록 SHA-256 {}",text(&record["record_hash"]))))
            .when_some(record["source"]["scope"].as_str(),|panel,scope| {
                panel.child(label("geometry-source-scope",scope.to_owned()))
            })
            .children(rows(&evidence["source_reported"]).iter().enumerate().map(|(index,item)| {
                label(format!("geometry-source-observation-{index}"),format!("원문 · {}",text(item)))
            }))
    }
}

/// @brief 문헌 적용 조건, 사용자가 남긴 가정과 생성 당시 미정 항목을 구분한다.
fn assumptions(record: &Value) -> Div
{
    let evidence = &record["evidence"];
    let estimate = &record["estimate"];
    let shape_count = record["generated_geometry_count"].as_u64().unwrap_or(0);
    let port_count = record["generated_port_count"].as_u64().unwrap_or(0);
    div().flex().flex_col().gap_2().child(section_title("생성 당시 조건"))
        .child(label("geometry-source-generated",format!("생성 도체 {shape_count}개 · 생성 포트 {port_count}개")))
        .when(!estimate.is_null(), |panel| {
            let verified = match estimate["conditions_verified"].as_bool()
            {
                Some(true) => "확인 기록 있음",
                Some(false) => "미검증",
                None => "미정",
            };
            panel.child(label("geometry-source-estimate-recipe",text(&estimate["recipe"]["label"]).to_owned()))
                .child(label("geometry-source-estimate-size",format!("주파수 {} · 초기 길이 {}",
                    text(&estimate["frequency"]),text(&estimate["length"]))))
                .child(label("geometry-source-estimate-condition",format!("채택 당시 조건 확인 · {verified}")))
                .children(rows(&estimate["recipe"]["conditions"]).iter().enumerate().map(|(index,item)| {
                    label(format!("geometry-source-estimate-clause-{index}"),text(item).to_owned())
                }))
                .child(label("geometry-source-user-assumption",format!("사용자 가정 · {}",text(&estimate["user_assumption"]))))
        })
        .children([
            ("adoption", "채택 가정", &record["assumptions"]),
            ("omitted", "생성에서 생략", &evidence["omitted"]),
            ("unknown", "생성 당시 미정", &evidence["unknown"]),
            ("scope", "검증 범위", &record["limitations"]),
        ].into_iter().filter(|(_,_,items)| !rows(items).is_empty()).map(|(key,heading,items)| {
            div().flex().flex_col().gap_1().child(section_title(heading))
                .children(rows(items).iter().enumerate().map(move |(index,item)| {
                    label(format!("geometry-source-{key}-{index}"),text(item).to_owned())
                }))
        }))
}

impl Workspace
{
    /// @brief 속성 초안을 유지하면서 같은 도체의 현재 출처 화면을 연다.
    pub(super) fn open_geometry_source(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = self.geometry_properties.as_mut() else
        {
            return;
        };
        let revision = self.project.head();
        match self.project.desktop_geometry_source(revision,editor.geometry)
        {
            Ok(report) =>
            {
                let focus = cx.focus_handle().tab_index(48).tab_stop(true);
                focus.focus(window,cx);
                let pdf_focus = cx.focus_handle().tab_index(49).tab_stop(true);
                editor.source = Some(SourceView {report,revision,page:Page::Values,history:history::View::new(cx),
                    focus,pdf_focus,picking:None,notice:None});
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn open_geometry_source_page(&mut self, page: Page, cx: &mut Context<Self>)
    {
        if let Some(editor) = &mut self.geometry_properties
            && let Some(view) = &mut editor.source
        {
            view.page = page;
            view.notice = None;
            if page == Page::History && view.history.page.is_null()
            {
                match self.project.desktop_geometry_history(view.revision, editor.geometry, 0)
                {
                    Ok(history) => view.history.page = history,
                    Err(error) => view.notice = Some((error.to_string(), true)),
                }
            }
            cx.notify();
        }
    }

    fn close_geometry_source(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(editor) = self.geometry_properties.as_mut()
        {
            editor.source = None;
            editor.source_entry.focus(window,cx);
            cx.notify();
        }
    }

    fn copy_geometry_source(&mut self, cx: &mut Context<Self>)
    {
        let Some(view) = self.geometry_properties.as_mut().and_then(|editor| editor.source.as_mut()) else
        {
            return;
        };
        let (data, notice) = if view.page == Page::History
        {
            let Some(change) = view.history.selected() else
            {
                view.notice = Some(("복사할 변경 정보가 없습니다.".to_owned(), false));
                cx.notify();
                return;
            };
            (change, "변경 정보를 복사했습니다.")
        }
        else
        {
            (&view.report, "출처 상세를 복사했습니다.")
        };
        if let Ok(contents) = serde_json::to_string_pretty(data)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(contents));
            view.notice = Some((notice.to_owned(),false));
            cx.notify();
        }
    }

    /// @brief 파일 선택 뒤 현재 도체의 봉인 해시가 일치할 때만 시스템 뷰어에 전달한다.
    fn choose_geometry_source_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = self.geometry_properties.as_mut() else
        {
            return;
        };
        let Some(view) = editor.source.as_mut().filter(|view| view.picking.is_none()) else
        {
            return;
        };
        let command = editor.command;
        let geometry = editor.geometry;
        let revision = self.project.head();
        let request = Uuid::new_v4();
        view.picking = Some(request);
        let chooser = cx.prompt_for_paths(PathPromptOptions {files:true,directories:false,multiple:false,
            prompt:Some("저장된 출처와 대조할 PDF 선택".into())});
        cx.spawn_in(window, async move |entity,cx| {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|window,cx| {
                let _ = entity.update(cx, |workspace,cx| {
                    let Some(view) = workspace.geometry_properties.as_mut().filter(|editor| editor.command == command)
                        .and_then(|editor| editor.source.as_mut()).filter(|view| view.picking == Some(request)) else
                    {
                        return;
                    };
                    view.picking = None;
                    view.pdf_focus.focus(window,cx);
                    view.notice = Some(match chosen {
                        Ok(Some(path)) => match workspace.project.verify_desktop_geometry_source_pdf(revision,geometry,&path)
                        {
                            Ok(verified) =>
                            {
                                cx.open_with_system(&verified);
                                ("봉인 해시를 확인하고 원문 열기를 요청했습니다.".to_owned(),false)
                            }
                            Err(error) => (error.to_string(),true),
                        },
                        Ok(None) => ("원문 선택을 취소했습니다.".to_owned(),false),
                        Err(error) => (error,true),
                    });
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }
}

fn columns(values: [&str;5]) -> Div
{
    div().flex().gap_2().children(values.into_iter().map(|value| {
        div().flex_1().min_w_0().text_sm().child(value.to_owned())
    }))
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[],Vec::as_slice)
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}
