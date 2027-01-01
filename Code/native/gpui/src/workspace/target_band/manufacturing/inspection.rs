//! @brief 현재 한계 표와 구별해 검사 당시의 자료 개정·한계·표시 단위·출처를 보여 준다.

use super::{Limit, Manufacturing, Workspace, check, field, label, navigation_control, rows, section_title, sources, text, uuid};
use gpui::{Context, Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 한계 입력이 없어도 검사 합계에 포함되는 코어의 두 보조 항목이다.
const ADDITIONAL: [(&str, &str); 2] = [
    ("via_tool_relation", "공구와 완성 홀·도금 관계"),
    ("manufacturing_coverage", "치수 미정·미지원 도체"),
];

/// @brief 이전 범위에서만 존재하는 보조 항목은 현재 범위에 남기지 않는다.
fn additional(report: &Value) -> impl Iterator<Item = (&'static str, &'static str)> + '_
{
    ADDITIONAL.into_iter().filter(|(key, _)| report["rule_counts"][*key].is_object())
}

impl Manufacturing
{
    /// @brief 첫 진입 때와 문제 행 조작 때 같은 기본 항목을 사용한다.
    pub(super) fn selected_key(&self) -> Option<&str>
    {
        let record = rows(&self.report["records"]).iter().find(|row| uuid(&row["id"]) == self.selected)?;
        if let Some(key) = self.limit.as_deref()
            && let Some((report, _)) = self.verification.recorded(self.selected)
            && additional(report).any(|(candidate, _)| candidate == key)
        {
            return Some(key);
        }
        let mut keys = rows(&record["fields"]).iter().filter_map(|field| field["key"].as_str()?.strip_suffix(".value"));
        let first = keys.next()?;
        Some(keys.find(|key| Some(*key) == self.limit.as_deref()).unwrap_or(first))
    }

    /// @brief 검사 원문 수치의 단위와 당시 사용자의 입력 단위를 독립적으로 보존한다.
    pub(super) fn inspection(&self, report: &Value, profile: &Value, key: &str, current: bool, cx: &mut Context<Workspace>)
        -> gpui::Stateful<Div>
    {
        let title = if current
        {
            "현재 검사 상세"
        }
        else
        {
            "이전 검사 상세 · 읽기 전용"
        };
        let panel = div().id("manufacturing-inspection").accessibility_id("manufacturing-inspection")
            .role(Role::Group).aria_label(title).min_w_0().flex_basis(px(390.)).flex_grow(2.).flex().flex_col()
            .gap_2().p_2().border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xffffff)).child(section_title(title))
            .child(label("manufacturing-check-profile", format!("{} · {}", text(&profile["name"]), text(&profile["version"]))))
            .when(additional(report).next().is_some(), |panel|
            {
                panel.child(div().flex().flex_wrap().gap_2().children(additional(report).enumerate().map(|(index, (code, title))|
                {
                    let verdict = check::verdict(Some(report), code, "미기록");
                    navigation_control(format!("manufacturing-extra-{code}"), &format!("{title} · {verdict}"),
                        89 + index as isize, key == code)
                        .on_click(cx.listener(move |view, _, window, cx| view.select_manufacturing_limit(code, None, window, cx)))
                })))
            });
        let fields = &profile["fields"];
        let profile_sources = sources(field(fields, "source_refs"), "검사 당시 규칙 출처", "manufacturing-check-profile-source");
        if let Some((_, title)) = additional(report).find(|(code, _)| *code == key)
        {
            return panel.child(section_title(title))
                .child(self.issues.render(report, key, current, cx)).child(profile_sources);
        }
        let name = format!("{key}.value");
        let Some(descriptor) = rows(fields).iter().find(|row| row["key"] == name) else
        {
            return panel.child(label("manufacturing-limit-unavailable", "검사 당시 이 한계는 기록되지 않았습니다.".to_owned()));
        };
        let limit = Limit::read(fields, descriptor, key);
        let verdict = check::verdict(Some(report), key, "미기록");
        panel.child(label("manufacturing-check-limit",
                format!("검사 당시 {} · {} {} · {verdict}", limit.title, limit.value, limit.unit)))
            .child(self.issues.render(report, key, current, cx))
            .child(sources(limit.sources, "검사 당시 한계 출처", "manufacturing-check-source"))
            .child(profile_sources)
            .when(!limit.note.is_empty(), |panel| panel.child(label("manufacturing-check-note", limit.note.to_owned())))
    }
}

#[cfg(test)]
mod tests
{
    use super::{ADDITIONAL, additional, check};
    use serde_json::json;

    /// @brief 공구 하한 만족이 완성 홀 위반이나 치수 미정 사유를 가리지 않는다.
    #[test]
    fn auxiliary_checks_are_available_only_in_their_report()
    {
        let mut report = json!({"rule_counts":{
            "minimum_tool_hole":{"passed":1},
            "via_tool_relation":{"failed":1},
            "manufacturing_coverage":{"not_evaluated":2}
        }});
        assert_eq!(additional(&report).collect::<Vec<_>>(), ADDITIONAL);
        assert_eq!(check::verdict(Some(&report), "via_tool_relation", "미기록"), "위반");
        assert_eq!(check::verdict(Some(&report), "manufacturing_coverage", "미기록"), "미평가");
        report["rule_counts"] = json!({"minimum_tool_hole":{"not_applicable":1}});
        assert_eq!(additional(&report).count(), 0);
    }
}
