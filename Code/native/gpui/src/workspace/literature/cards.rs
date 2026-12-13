//! @brief 문헌 카드 선택과 원본 대조를 후보 적용과 분리한다.

use super::{LiteratureView, Workspace, control, label, named_control, rows, section_title, string};
use gpui::{App, Context, Div, PathPromptOptions, Role, Window, div, prelude::*, px, relative, rgb};
use serde_json::Value;
use uuid::Uuid;

mod reference;

/// @brief 이름, 식별자, 발행 자료 이름에 여러 검색어가 모두 포함되는지 검사한다.
fn matches_query(card: &Value, query: &str) -> bool
{
    let text = [&card["name"], &card["template_id"], &card["source"]["source_id"],
        &card["evidence"]["geometry_id"]].into_iter().filter_map(Value::as_str)
        .collect::<Vec<_>>().join(" ").to_lowercase();
    let display = super::captions::title(card).to_lowercase();
    query.split_whitespace().all(|word|
    {
        let word = word.to_lowercase();
        text.contains(&word) || display.contains(&word)
    })
}

/// @brief 문헌 기본값을 단위와 함께 표시한다. 입력 사본을 원본으로 사용하지 않는다.
fn dimensions(card: &Value) -> Vec<String>
{
    rows(&card["input_fields"]).iter().filter_map(|field|
    {
        let original = &card["reference_inputs"][string(&field["key"])];
        let value = original["display_value"].as_str()?;
        Some(format!("{}   {} {}", string(&field["label"]), value, string(&field["display_unit"])))
    }).collect()
}

/// @brief PDF와 중첩 CAD 묶음의 위치 및 서로 다른 다이제스트를 구분한다.
fn references(card: &Value, context: &Value) -> Vec<String>
{
    let source = &card["source"];
    let evidence = &card["evidence"];
    let mut lines = vec![format!("출처 ID   {}", string(&source["source_id"])),
        format!("카드 SHA-256   {}", string(&card["content_hash"]))];
    for (key, name) in [("path", "문헌 경로"), ("sha256", "문헌 SHA-256"), ("archive_path", "원본 ZIP"),
        ("archive_sha256", "원본 SHA-256"), ("inner_member", "내부 ZIP"), ("inner_sha256", "내부 SHA-256")]
    {
        if let Some(value) = evidence[key].as_str()
        {
            lines.push(format!("{name}   {value}"));
        }
    }
    for member in rows(&evidence["members"])
    {
        lines.push(format!("{}   {}", string(&member["role"]), string(&member["path"])));
        lines.push(format!("SHA-256   {}", string(&member["sha256"])));
        for span in rows(&member["spans"])
        {
            lines.push(format!("{}행   {}", span["start"], string(&span["lines"])));
        }
    }
    for (items, caption) in [(&source["references"], "원문"), (&card["assumptions"], "가정"),
        (&card["limitations"], "적용 한계"), (&evidence["omitted"], "생략"), (&evidence["unknown"], "미정")]
    {
        for text in rows(items).iter().filter_map(Value::as_str)
        {
            lines.push(format!("{caption}   {text}"));
        }
    }
    let adoptions = rows(&context["instances"]).iter()
        .filter(|entry| entry["template_id"] == card["template_id"]).collect::<Vec<_>>();
    lines.push(format!("이 개정에 보존된 채택 기록   {}건", adoptions.len()));
    for record in adoptions
    {
        lines.push(format!("버전 {} · {} · 생성 후 수정 또는 삭제 {}건", string(&record["version"]),
            string(&record["instance_id"]), rows(&record["changes"]).len()));
        lines.push(format!("생성 기록 SHA-256   {}", string(&record["record_hash"])));
    }
    lines
}

impl LiteratureView
{
    /// @brief 검색에서 제외된 이전 선택은 편집하거나 열 수 없다.
    fn visible_selection(&self, cx: &App) -> bool
    {
        matches_query(self.card(), self.search.read(cx).value())
    }

    /// @brief 검색 결과의 순서와 별개로 원래 카드 식별자를 유지한다.
    pub(super) fn render_cards(&self, cx: &mut Context<Workspace>) -> Div
    {
        let query = self.search.read(cx).value();
        let cards = rows(&self.context["cards"]);
        let filtered: Vec<_> = cards.iter().enumerate().filter(|(_, card)| matches_query(card, query)).collect();
        let visible = self.visible_selection(cx);
        let mut list = div().flex().flex_col().gap_1().child(self.search.clone())
            .child(label("literature-results", format!("카드 {}개 표시 · 총 {}개", filtered.len(), cards.len()))
                .p_2().bg(rgb(0xe8eff7)).text_color(rgb(0x20344c)));
        let empty = filtered.is_empty();
        for (index, card) in filtered
        {
            let title = super::captions::title(card);
            let changed = self.drafts[index].changed(cx);
            let name = if changed
            {
                format!("{title} · 미적용 입력")
            }
            else
            {
                title.to_owned()
            };
            let spoken = if index == self.selected
            {
                format!("{name} · 선택됨")
            }
            else
            {
                name.clone()
            };
            list = list.child(named_control(format!("literature-card-{index}"), name, 33 + index as isize)
                .w_full().aria_label(spoken).text_size(px(13.)).border_color(rgb(0xd5deea))
                .when(index == self.selected, |button| button.bg(rgb(0xdceaf8)).border_color(rgb(0x125ca5)))
                .on_click(cx.listener(move |workspace, _, _, cx|
                {
                    if let Some(view) = &mut workspace.literature
                    {
                        view.selected = index;
                        let details = view.details;
                        view.clear_card_state();
                        view.details = details;
                        cx.notify();
                    }
                })));
        }
        let mut detail = div().flex().flex_col().gap_2().min_w_0().flex_1();
        if visible
        {
            let card = self.card();
            let evidence = &card["evidence"];
            let locator = evidence["locator"].as_str().or_else(|| card["source"]["references"][0].as_str()).unwrap_or("직접 입력");
            let method = if card["support"]["seed_synthesizer"] == true
            {
                "원문 치수 또는 조건부 초기식"
            }
            else if evidence.is_null()
            {
                "직접 치수 입력"
            }
            else
            {
                "원문의 부분 기하"
            };
            detail = detail.child(section_title(super::captions::title(card).to_owned())
                .accessibility_id("literature-card-title").bg(rgb(0xe8eff7)).text_color(rgb(0x20344c)).p_2())
                .child(label("literature-scope", super::captions::scope(card).to_owned()))
                .child(label("literature-source", format!("{} · {}", string(&card["source"]["source_id"]), super::captions::locator(locator))))
                .child(label("literature-method", format!("{method} · 해석 미수행 · 수렴 미확립 · 실측 미검증")))
                .children(rows(&evidence["source_conflicts"]).iter().enumerate().map(|(i, conflict)|
                {
                    label(format!("literature-conflict-{i}"), format!("원문 불일치 · {}", super::captions::note(string(conflict))))
                        .p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x85400d))
                }));
            if self.details
            {
                detail = detail.child(section_title("출처 상세와 채택 이력")
                    .accessibility_id("literature-source-heading").track_focus(&self.source_focus)
                    .border_1().border_color(rgb(0xd5deea)).p_1().focus(|style| style.border_color(rgb(0x1464ce))))
                    .children(references(card, &self.context).into_iter().enumerate().map(|(index, text)|
                    {
                        label(format!("literature-reference-{index}"), text)
                    }));
            }
            else
            {
                detail = detail.child(reference::original(card));
            }
        }
        else
        {
            let prompt = if empty
            {
                "일치하는 카드가 없습니다. 검색어를 줄이거나 지우십시오."
            }
            else
            {
                "검색 결과에서 카드를 선택하십시오."
            };
            detail = detail.child(label("literature-pick", prompt.into()));
        }
        let mut actions = div().flex().flex_wrap().gap_2();
        if visible
        {
            let title = if self.details
            {
                "카드 정보"
            }
            else
            {
                "출처 상세"
            };
            actions = actions.child(control("literature-details", title, 47).track_focus(&self.detail_focus)
                .on_click(cx.listener(|workspace, _, window, cx|
                {
                    if let Some(view) = &mut workspace.literature
                    {
                        view.details = !view.details;
                        view.card_scroll.set_offset(Default::default());
                        let focus = if view.details
                        {
                            &view.source_focus
                        }
                        else
                        {
                            &view.detail_focus
                        };
                        focus.focus(window, cx);
                        window.on_next_frame(|window, _| window.refresh());
                        cx.notify();
                    }
                })));
            if self.details && self.card()["evidence"]["sha256"].is_string() && self.picking.is_none()
            {
                actions = actions.child(control("literature-pdf", "원문 PDF 확인 후 열기", 49)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.open_card_pdf(window, cx))));
            }
            actions = actions.child(control("literature-next", "치수 입력으로", 50)
                .bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))
                .on_click(cx.listener(|workspace, _, window, cx| workspace.edit_card(window, cx))));
        }
        div().flex().flex_col().flex_1().min_h_0().p_3().gap_2()
            .child(section_title("문헌 기반 초기 형상 후보"))
            .child(div().flex().gap_3().flex_1().min_h_0()
                .child(div().id("literature-list").accessibility_id("literature-list").role(Role::Group)
                    .aria_label("문헌 카드와 미적용 입력").w(relative(0.34)).min_w(px(215.)).overflow_y_scroll().child(list))
                .child(div().id("literature-card-detail").accessibility_id("literature-card-detail").role(Role::Group)
                    .aria_label("선택한 카드의 원문과 지원 범위").min_w_0().flex_1().overflow_y_scroll()
                    .track_scroll(&self.card_scroll).child(detail)))
            .child(label("literature-notice", self.notice.clone().unwrap_or_else(||
                "카드 선택과 입력만으로 설계가 변경되지 않습니다.".to_owned())))
            .child(actions.child(control("literature-close", "설계로 돌아가기", 51)
                .on_click(cx.listener(|workspace, _, window, cx| workspace.close_literature(window, cx)))))
    }

    /// @brief 카드 변경 시 읽기 중인 원본 대조와 이전 검토를 무효화한다.
    fn clear_card_state(&mut self)
    {
        self.details = false;
        self.preview = None;
        self.picking = None;
        self.notice = None;
        self.error = None;
        self.card_scroll.set_offset(Default::default());
        self.notes_scroll.set_offset(Default::default());
        self.checked = None;
    }
}

impl Workspace
{
    /// @brief 카드 선택을 유지한 채 각 카드의 독립된 입력 초안으로 이동한다.
    pub(super) fn edit_card(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.literature
        {
            if !view.visible_selection(cx)
            {
                return;
            }
            view.editing = true;
            view.scroll.set_offset(Default::default());
            view.focus_input(view.preview.as_ref().map(|(_, report, _)| report), window, cx);
            view.clear_card_state();
            cx.notify();
        }
    }

    /// @brief 카드 목록으로 돌아오면 적용 대기 중이던 검토를 해제한다.
    pub(super) fn show_cards(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.literature
        {
            if !view.allow_input_change(cx)
            {
                cx.notify();
                return;
            }
            view.editing = false;
            view.clear_card_state();
            view.search.read(cx).focus.clone().focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 선택 도중 닫거나 다른 카드로 전환하면 늦게 도착한 파일 응답을 버린다.
    fn open_card_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.literature else
        {
            return;
        };
        if view.picking.is_some() || !view.visible_selection(cx)
        {
            return;
        }
        let id = string(&view.card()["template_id"]).to_owned();
        let revision = self.project.head();
        if view.context["expected_revision"] != serde_json::json!(revision)
        {
            view.notice = Some("개정이 변경되었습니다. 문헌 카드를 다시 여십시오.".into());
            cx.notify();
            return;
        }
        let request = Uuid::new_v4();
        view.picking = Some(request);
        let chooser = cx.prompt_for_paths(PathPromptOptions {
            files: true, directories: false, multiple: false, prompt: Some("카드와 대조할 PDF 선택".into()),
        });
        cx.spawn_in(window, async move |entity, cx|
        {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |workspace, cx|
                {
                    let Some(view) = workspace.literature.as_mut().filter(|view| view.picking == Some(request)) else
                    {
                        return;
                    };
                    view.picking = None;
                    view.search.read(cx).focus.clone().focus(window, cx);
                    view.notice = Some(match chosen
                    {
                        Ok(Some(path)) => match workspace.project.verify_desktop_template_source_pdf(revision, &id, &path)
                        {
                            Ok(verified) =>
                            {
                                cx.open_with_system(&verified);
                                "카드 원문 해시를 확인하고 PDF 열기를 요청했습니다.".to_owned()
                            }
                            Err(error) => error.to_string(),
                        },
                        Ok(None) => "원문 선택을 취소했습니다.".to_owned(),
                        Err(error) => error,
                    });
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 실제 카드 여섯 개를 이름, 문헌 ID 및 대소문자를 섞은 복합 조건으로 필터링한다.
    #[test]
    fn card_filter_and_source_boundaries()
    {
        let cards: Vec<Value> = serde_json::from_str(include_str!("../../../../src/project/template/cards.json")).unwrap();
        let count = |query: &str| cards.iter().filter(|c| matches_query(c, query)).count();
        assert_eq!(count(" "), 6);
        assert_eq!(count("미기록"), 0);
        assert_eq!(count("g001 NWP008"), 1);
        assert_eq!(count("G001 · nWP008"), 1);
        assert_eq!(count("G001 / nWP008"), 1);
        assert_eq!(count("명시"), 2);
        assert_eq!(count("an1088"), 2);
        assert_eq!(count("G009 G008"), 0);
        for card in &cards
        {
            let original = card.clone();
            let details = references(card, &json!({"instances":[]})).join("\n");
            assert!(details.contains(string(&card["content_hash"])));
            if card["evidence"]["geometry_id"] == "G031"
            {
                assert!(details.contains("705행"));
                assert!(details.contains(string(&card["evidence"]["inner_sha256"])));
            }
            if card["evidence"]["geometry_id"] == "G001"
            {
                let values = dimensions(card);
                assert!(values[0].ends_with("23 mm") && values[1].ends_with("1.5 mm"));
            }
            assert_eq!(card, &original);
        }
    }
}
