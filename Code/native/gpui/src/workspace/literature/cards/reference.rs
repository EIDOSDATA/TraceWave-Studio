//! @brief 문헌 원문에 기록된 치수만 같은 축척으로 읽어 기판 배치 전의 인쇄 도체 형상을 표시한다.

use super::{dimensions, label, string};
use gpui::{Bounds, Div, Pixels, Role, Window, canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;

/// @brief [왼쪽, 아래쪽, 너비, 높이] 순서의 도체 사각형을 원문의 SI 값에서 얻는다.
fn conductors(card: &Value) -> Option<Vec<[f64; 4]>>
{
    let length = |key: &str|
    {
        let quantity = &card["reference_inputs"][key]["quantity"];
        if quantity["dimension"] != "length"
        {
            return None;
        }
        quantity["value_si"].as_f64().filter(|value| value.is_finite() && *value > 0.)
    };
    match card["template_id"].as_str()?
    {
        "literature.g001_nwp008_monopole" => Some(vec![[0., 0., length("width")?, length("length")?]]),
        "literature.g008_an1088_ifa_62mil" | "literature.g009_an1088_ifa_08mm" =>
        {
            let arm = length("arm_length")?;
            let width = length("arm_width")?;
            let height = length("arm_clearance")?;
            let short = length("short_width")?;
            let feed = length("feed_width")?;
            let start = short + length("inner_gap")?;
            if start + feed >= arm || !(height + width).is_finite()
            {
                return None;
            }
            Some(vec![[0., height, arm, width], [0., 0., short, height + width], [start, 0., feed, height + width]])
        }
        _ => None,
    }
}

/// @brief 입력값이나 기판을 가정하지 않고 실제 부분 도체끼리의 가로·세로 비율만 유지한다.
fn paint(shapes: &[[f64; 4]], bounds: Bounds<Pixels>, window: &mut Window)
{
    let width = shapes.iter().map(|r| r[0] + r[2]).fold(0., f64::max);
    let height = shapes.iter().map(|r| r[1] + r[3]).fold(0., f64::max);
    let scale = (f64::from(bounds.size.width) / width)
        .min(f64::from(bounds.size.height) / height) * 0.84;
    if !scale.is_finite() || scale <= 0.
    {
        return;
    }
    let center = bounds.center();
    let pixels = |value: f64| px((value * scale) as f32);
    let step = pixels(0.001);
    if step >= px(4.)
    {
        let grid = rgb(0xe3ebf3);
        let mut x = center.x - step * (f32::from(bounds.size.width) / (2.0 * f32::from(step))).floor();
        while x < bounds.right()
        {
            window.paint_quad(fill(Bounds::new(point(x, bounds.top()), size(px(0.7), bounds.size.height)), grid));
            x += step;
        }
        let mut y = center.y - step * (f32::from(bounds.size.height) / (2.0 * f32::from(step))).floor();
        while y < bounds.bottom()
        {
            window.paint_quad(fill(Bounds::new(point(bounds.left(), y), size(bounds.size.width, px(0.7))), grid));
            y += step;
        }
    }
    for &[x, y, w, h] in shapes
    {
        let origin = center + point(pixels(x - width / 2.), pixels(height / 2. - y - h));
        window.paint_quad(fill(Bounds::new(origin, size(pixels(w), pixels(h))), rgb(0xcb6618)));
    }
}

/// @brief 참조 그림과 원문 수량을 한 묶음으로 표시하고 도체 원문이 없으면 기존 입력 안내를 사용한다.
pub(super) fn original(card: &Value, compact: bool) -> Div
{
    let values = dimensions(card);
    let mut notes = div().flex().flex_col().flex_1().min_w_0().gap_1()
        .child(label("literature-original-heading", "입력 기준".into()).text_color(rgb(0x20344c)));
    if values.is_empty()
    {
        let count = super::rows(&card["input_fields"]).len();
        return notes.child(label("literature-required", format!("치수 {count}개를 직접 입력합니다.")));
    }
    notes = notes.children(values.iter().enumerate().map(|(index, value)|
    {
        label(format!("literature-original-value-{index}"), value.clone())
    }));
    let Some(shapes) = conductors(card) else
    {
        return notes;
    };
    let name = string(&card["evidence"]["geometry_id"]);
    let count = shapes.len();
    let title = format!("{name} · 원문 도체 {count}개");
    let figure = div().id("literature-reference-sketch").accessibility_id("literature-reference-sketch")
        .role(Role::Image).aria_label(format!("{title} · {}", values.join(" · ")))
        .w_full().h(px(if compact { 129. } else { 212. }))
        .bg(rgb(0xf4f8fc)).border_1().border_color(rgb(0xd5deea))
        .child(canvas(|_, _, _| {}, move |bounds, _, window, _| paint(&shapes, bounds, window)).size_full());
    div().w_full().flex().flex_wrap().gap_2()
        .child(div().flex_1().min_w(px(if compact { 136. } else { 160. })).flex().flex_col().gap_1()
            .child(label("literature-reference-title", title)).child(figure)
            .child(label("literature-reference-scope", "격자 1 mm · 기판·접지·포트 배치 전".into())))
        .child(notes.min_w(px(if compact { 162. } else { 179. })))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 인쇄 문헌의 도체만 읽고 누락된 치수를 사용자 입력으로 대체하지 않는다.
    #[test]
    fn card_sketch_uses_original_printed_dimensions()
    {
        let mut cards: Vec<Value> = serde_json::from_str(include_str!("../../../../../src/project/template/cards.json")).unwrap();
        assert_eq!(conductors(&cards[3]).unwrap(), vec![[0., 0., 0.0015, 0.023]]);
        let ifa = conductors(&cards[5]).unwrap();
        assert_eq!(ifa.len(), 3);
        assert_eq!(ifa[0][2], 0.021844);
        assert!(conductors(&cards[2]).is_none());
        cards[3]["reference_inputs"]["length"] = Value::Null;
        assert!(conductors(&cards[3]).is_none());
    }
}
