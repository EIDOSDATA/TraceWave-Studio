//! @brief 채택 당시와 현재 개정에서 같은 목표의 S11 입력 한계를 대조한다.

use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use super::{Value, rows, text};

#[cfg(test)]
mod tests;

pub(super) struct Link
{
    pub(super) detail: String,
    comparison: Option<Comparison>,
}

struct Comparison
{
    name: String,
    limits: String,
    changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Limit
{
    Decibels(f64),
    Missing,
    Unspecified,
    Unavailable,
}

impl Limit
{
    /// @brief 기준 배열 순서와 무관하게 한 개의 유효한 S11 상한만 읽는다.
    fn read(target: &Value) -> Self
    {
        let Some(criteria) = target["criteria"].as_array() else
        {
            return Self::Unavailable;
        };
        if target["physical_mode"] != "radiating_rf"
        {
            return Self::Unavailable;
        }
        let mut matches = criteria.iter().filter(|criterion| criterion["metric"] == "s11_db");
        let Some(row) = matches.next() else
        {
            return Self::Unspecified;
        };
        let limit = &row["limit"];
        if matches.next().is_some() || row["operator"] != "le" || limit["unit"] != "dB"
        {
            return Self::Unavailable;
        }
        match (limit["status"].as_str(), limit.get("value"))
        {
            (Some("missing"), Some(Value::Null)) => Self::Missing,
            (Some("user_entered" | "source_default" | "estimated"), Some(value)) =>
            {
                value.as_f64().filter(|number| number.is_finite() && *number <= 0.0)
                    .map_or(Self::Unavailable, Self::Decibels)
            }
            _ => Self::Unavailable,
        }
    }

    /// @brief 입력 해상도를 줄이지 않고 화면과 접근성 이름에 같은 부호와 단위를 쓴다.
    fn label(self) -> String
    {
        match self
        {
            Self::Decibels(value) => format!("{} dB 이하", value.to_string().replace('-', "−")),
            Self::Missing => "미정".to_owned(),
            Self::Unspecified => "지정 안 함".to_owned(),
            Self::Unavailable => "확인 불가".to_owned(),
        }
    }
}

impl Comparison
{
    /// @brief 한계 수치의 변경과 이름이나 개정만 바뀐 경우를 구별한다.
    fn new(saved: &Value, current: Option<&Value>) -> Self
    {
        let original = Limit::read(saved);
        let now = current.map(Limit::read);
        let before = original.label();
        let changed = now != Some(original);
        let limits = match now
        {
            None => format!("S11 한계 · 채택 당시 {before} · 현재 목표 없음"),
            Some(after) if !changed && after != Limit::Unavailable =>
            {
                format!("S11 한계 유지 · 채택 당시와 현재 {before}")
            }
            Some(after) => format!("S11 한계 · 채택 당시 {before} · 현재 {}", after.label()),
        };
        Self { name: text(&saved["name"]).to_owned(), limits, changed }
    }
}

impl Link
{
    /// @brief 연결 기록이 없을 때 다른 설계 목표를 추정하지 않는다.
    fn message(message: &str) -> Self
    {
        Self { detail: message.to_owned(), comparison: None }
    }

    /// @brief 좁은 창에서는 목표와 한계를 서로 다른 줄로 넘기고 두 값을 한 번에 읽는다.
    pub(super) fn summary(&self, index: usize) -> Option<Stateful<Div>>
    {
        let comparison = self.comparison.as_ref()?;
        let id = format!("geometry-source-s11-{index}");
        let title = format!("채택 목표 · {}", comparison.name);
        Some(div().id(id.clone()).accessibility_id(id).role(Role::Group)
            .aria_label(format!("{title} · {}", comparison.limits))
            .w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap_2()
            .text_sm().px_2().py_1().bg(rgb(0xf1f5fb)).text_color(rgb(0x354860))
            .child(div().min_w_0().child(title))
            .child(div().min_w_0().when(comparison.changed, |line| line.text_color(rgb(0x174d91)))
                .child(comparison.limits.clone())))
    }
}

/// @brief 같은 이름의 별개 목표와 구별하고 중복 ID가 있으면 비교를 보류한다.
pub(super) fn links(item: &Value, document: &Value) -> Vec<Link>
{
    let Some(targets) = item["target_snapshots"].as_array() else
    {
        return vec![Link::message("채택 당시 목표 연결 기록 미제공")];
    };
    if targets.is_empty()
    {
        return vec![Link::message("연결된 채택 목표 없음 · 원문 주파수와 설계 목표는 별도입니다.")];
    }
    targets.iter().map(|saved|
    {
        let (Some(id), Some(revision)) = (saved["id"].as_str(), saved["revision_id"].as_str()) else
        {
            return Link::message("목표 식별자 또는 채택 당시 목표 개정 미제공");
        };
        let mut matches = rows(&document["targets"]).iter().filter(|target| target["id"] == id);
        let current = matches.next();
        let title = format!("채택 목표 {} · {id} · 당시 목표 개정 {revision}", text(&saved["name"]));
        if matches.next().is_some()
        {
            return Link::message(&format!("{title} · 현재 개정의 목표 식별자 중복"));
        }
        let status = match current
        {
            Some(target) if target == saved => "채택 당시 목표 유지".to_owned(),
            Some(target) => format!("현재 {} · 목표 개정 {}", text(&target["name"]), text(&target["revision_id"])),
            None => "현재 개정에 해당 목표 없음".to_owned(),
        };
        Link { detail: format!("{title} · {status}"), comparison: Some(Comparison::new(saved, current)) }
    }).collect()
}
