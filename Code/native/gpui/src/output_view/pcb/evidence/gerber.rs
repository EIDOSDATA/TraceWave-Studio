//! @brief 게시·재검수 보고서가 따로 기록한 각 Gerber 파일의 원본 객체 수와 극성을 표시한다.

use super::*;

/// @brief 원본 객체 수를 그리기 명령 수로 대체하지 않는다.
fn detail(image: &Value) -> String
{
    let path = image["path"].as_str().unwrap_or("파일 미기록");
    let role = image["function"].as_str().unwrap_or("역할 미기록");
    let polarity = match image["polarity"].as_str()
    {
        Some("Positive") => "양 극성",
        Some("Negative") => "음 극성",
        _ => "극성 미기록",
    };
    let count = image["objects"].as_u64().map_or_else(|| "미기록".to_owned(), |n| format!("{n}개"));
    format!("{path} · {role} · {polarity} · 원본 객체 {count}")
}

/// @brief 새 미리보기의 파일 목록은 사용하지 않고 선택한 이력의 검수 근거만 제공한다.
pub(super) fn recorded_images(reader: &Value) -> Option<Div>
{
    let images = rows(&reader["images"]);
    if images.is_empty()
    {
        return None;
    }
    Some(div().min_w_0().flex().flex_col().gap_1()
        .child(section_title("Gerber 독립 읽기").text_sm().p_2().bg(rgb(0xf4f7fb)))
        .children(images.iter().enumerate().map(|(index, image)|
        {
            label(format!("pcb-gerber-record-image-{index}"), detail(image))
        })))
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 보고서의 이미지와 작업에 보존된 판독 내용이 다르면 형식 통과로 표시하지 않는다.
    #[test]
    fn gerber_history_requires_the_original_image_readback()
    {
        let image = json!({"path":"outline.gbr","function":"Profile,NP","polarity":"Positive","objects":4});
        let report = json!({"profile":"rfad.exchange.cam/0.1","status":"passed_profile",
            "reader":{"images":[image]},"recipient_application_verified":false});
        let mut item = json!({"state":"completed","profile":report["profile"],"report":report,"verification":report});
        assert_eq!(verdict(&item), ("파일 독립 읽기 통과", "수신 프로그램 검수 미확립"));
        assert_eq!(detail(&image), "outline.gbr · Profile,NP · 양 극성 · 원본 객체 4개");
        item["report"]["reader"]["images"][0]["objects"] = json!(17);
        assert!(!passed(&item));
        assert!(detail(&Value::Null).contains("원본 객체 미기록"));
    }
}
