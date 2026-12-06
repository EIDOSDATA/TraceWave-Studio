//! @brief 한 목표의 봉인 출처와 적용 명령의 전후 개정을 읽기 전용으로 표시한다.

use super::{FREQUENCIES, TargetBandView, Workspace, control, field, label, named_control, rows, section_title, source_status, text};
use crate::result_view::table_with_spans;
use gpui::{Context, Div, Role, div, prelude::*};
use serde_json::Value;
use std::collections::BTreeSet;
use tracewave_core::Project;

impl TargetBandView
{
    /// @brief 선택한 저장 목표에 대한 출처와 이력만 읽는다.
    pub(super) fn read_evidence(&mut self, project: &Project)
    {
        self.evidence = self.selected().map(|id| project.desktop_target_evidence(self.revision,id));
    }

    pub(super) fn render_evidence(&self, fields: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().flex().flex_col().gap_2();
        let Some(report) = &self.evidence else
        {
            return panel.child(label("target-history-no-selection","저장한 목표를 선택하십시오.".to_owned()));
        };
        let report = match report
        {
            Ok(report) => report,
            Err(error) =>
            {
                let error = error.to_string();
                return panel.child(div().id("target-history-error").role(Role::Alert).aria_label(error.clone()).child(error));
            }
        };
        let record = &report["records"][0];
        let history = rows(&report["history"]);
        let contexts = rows(&report["history_context"]);
        let count = report["history_total"].as_u64().unwrap_or_default();
        let criteria = rows(&record["values"]);
        let table = history.iter().zip(contexts).enumerate().map(|(index,(row,context))| {
            let action = match row[2].as_str()
            {
                Some("target.set") => "목표 저장",
                Some("target.remove") => "목표 삭제",
                Some("target.constraints.set") => "목표 제약 변경",
                _ => "목표 변경",
            };
            let reason = context["reason"].as_str().filter(|reason| !reason.is_empty()).unwrap_or("사유 미기록");
            let date = context["timestamp"].as_str().filter(|date| !date.is_empty()).unwrap_or("시각 미기록");
            (format!("target-history-row-{index}"),vec![text(&row[0]).to_owned(),text(&row[1]).to_owned(),
                format!("{action}\n{reason}"),date.to_owned()])
        }).collect();
        panel.child(label("target-history-selection",text(&record["label"]).to_owned()))
            .child(label("target-history-saved",format!("출처의 저장 개정 {}",text(&report["saved_revision"]))))
            .when(report["saved_revision"] != report["history_revision"], |panel| panel.child(label(
                "target-history-current",format!("이력은 미저장 편집이 있는 현재 개정 {}까지 표시합니다.",text(&report["history_revision"])),
            )))
            .child(section_title("저장 입력과 성능 기준"))
            .children(FREQUENCIES.into_iter().map(|(key,title)| {
                let value = field(fields,&format!("{key}.value")).as_str().filter(|value| !value.is_empty());
                let value = value.map_or_else(|| "미정".to_owned(), |value| {
                    let unit = text(field(fields,&format!("{key}.unit")));
                    let state = source_status(text(field(fields,&format!("{key}.status"))));
                    format!("{value} {unit} · {state}")
                });
                label(format!("target-history-{key}"),format!("{title} · {value}"))
            }))
            .when(criteria.is_empty(), |panel| panel.child(label("target-history-criteria-empty","저장한 성능 기준이 없습니다.".to_owned())))
            .children(criteria.iter().enumerate().map(|(index,row)| {
                label(format!("target-history-value-{index}"),format!("{} · {}",text(&row[1]),text(&row[3])))
            }))
            .child(control("target-history-source-details",if self.sources {"출처 상세 닫기"} else {"출처 상세 보기"},111)
                .aria_expanded(self.sources).on_click(cx.listener(|workspace,_,_,cx| {
                    if let Some(band) = &mut workspace.target_band
                    {
                        band.sources = !band.sources;
                        cx.notify();
                    }
                })))
            .when(self.sources, |panel| panel.child(source_controls(self,fields)))
            .child(section_title("현재 적용 이력"))
            .when(history.is_empty(), |panel| panel.child(label("target-history-empty","기록된 목표 편집이 없습니다.".to_owned())))
            .when(!history.is_empty(), |panel| panel
                .child(label("target-history-count",format!("최근 {}건 / {count}건",history.len())))
                .child(table_with_spans("target-history-table","목표 변경의 개정과 사유",
                    &["이전 개정","변경 개정","명령과 사유","접수 시각"],&[2,2,3,2],table)))
    }
}

/// @brief 저장 값의 명시 HTTPS 주소만 사용자가 선택할 수 있는 원문 링크로 연결한다.
fn source_controls(view: &TargetBandView, fields: &Value) -> gpui::Stateful<Div>
{
    let mut seen = BTreeSet::new();
    let urls = rows(field(fields,"source_refs")).iter().filter_map(Value::as_str)
        .filter_map(|url| {
            let authority = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
            let allowed = !authority.is_empty() && authority.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'.'|b'-'))
                && !url.chars().any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\');
            (allowed && seen.insert(url)).then_some((url,authority))
        });
    div().id("target-history-sources").accessibility_id("target-history-sources").role(Role::Group).aria_label("저장 목표 원문과 출처")
        .flex().flex_col().gap_1()
        .children(urls.enumerate().map(|(index,(url,authority))| {
            let url = url.to_owned();
            named_control(format!("target-history-open-source-{index}"),format!("원문 열기 · {authority}"),112+index as isize).role(Role::Link)
                .on_click(move |_,_,cx| cx.open_url(&url))
        })).child(view.render_sources(fields))
}
