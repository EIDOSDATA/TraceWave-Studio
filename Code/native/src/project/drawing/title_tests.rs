//! @brief 시안 49의 표제와 선택 안내문, 이전 도면의 동결 벡터 및 독립 판독을 검증한다.

use super::*;

const CONDITIONS: &str = "제작/측정 조건: 원문 확인, 미기록 값은 미정 / CAD 수치 공차 1e-06 mm";
const LIMITATION: &str = "출력 형식 검사는 RF 성능 또는 제작 적합성 검증이 아닙니다.";

/// @brief 실제 용지 옵션을 읽어 도면 세 쪽에 표제와 안내문을 배치한다.
fn sheets(sheet: &str, orientation: &str, scale: f64, notes: bool) -> Result<(Vec<Value>, Value, Value)>
{
    let options = json!({
        "mode":"drawing", "sheet":sheet, "orientation":orientation, "scale":scale,
        "views":[{"kind":"outline"}], "dimensions":false, "notes":notes
    });
    validate_options(&options, &json!("svg"))?;
    let (paper, _) = drawing_options(&options)?;
    let document = json!({
        "metadata":{"name":"기판 한글 표제"},
        "revision_id":"2d5e1fa3-ff70-4a77-a5a6-bd9b2e3db7d4"
    });
    let snapshot = json!({"content_hash":canonical_hash(&document)?});
    let mut pages = Vec::new();
    for label in ["기판 외곽", "구리 외곽", "홀 표"]
    {
        let primitives = vec![
            text(12.0, 150.0, label, 3.0, "left"),
            rule([16.0, 48.0], [16.0 + 20.0 * scale, 48.0], INK, 0.35),
        ];
        pages.push(page(paper.width, paper.height, Vec::new(), primitives));
    }
    title_pages(&mut pages, &document, &snapshot, &paper, &options)?;
    Ok((pages, options, snapshot))
}

/// @brief 안내문을 꺼도 각 쪽의 표제와 원본 연결은 유지하고, 켜면 두 줄 모두 파일에 한 번씩 남긴다.
#[test]
fn drawing_notes_match_the_printed_text_on_each_sheet() -> Result<()>
{
    for (sheet, orientation, scale, height) in [
        ("A4", "landscape", 1.0, 210.0),
        ("A3", "portrait", 1.5, 420.0),
    ]
    {
        let (pages, _, _) = sheets(sheet, orientation, scale, true)?;
        let (plain, _, _) = sheets(sheet, orientation, scale, false)?;
        for (index, page) in pages.iter().enumerate()
        {
            assert_eq!(page["width_mm"], 297.0);
            assert_eq!(page["height_mm"], height);
            assert_eq!(page["notes"], json!([CONDITIONS, LIMITATION]));
            assert_eq!(plain[index]["notes"], json!([]));
            assert_eq!(page["title_rows"], plain[index]["title_rows"]);
            assert_eq!(rows(&page["title_rows"])?.len(), 4);
            assert_eq!(page["title_rows"][1]["value"],
                format!("축척 {scale}:1 / 단위 mm / {sheet} / {}/3", index + 1));
            let original = rows(&plain[index]["primitives"])?;
            let printed = rows(&page["primitives"])?;
            assert_eq!(printed.len(), original.len() + 2);
            assert_eq!(&printed[..original.len()], original);
            assert_eq!(printed[original.len()], text(12.0, 12.0, CONDITIONS, 2.5, "left"));
            assert_eq!(printed[original.len() + 1], text(12.0, 7.0, LIMITATION, 2.5, "left"));
            for format in [DrawingFormat::Svg, DrawingFormat::Dxf]
            {
                let raw = format.write(&pages, index, None)?;
                let report = format.read(&raw, &pages, index, &Value::Null)?;
                assert_eq!(report["objects"], printed.len());
                let output = std::str::from_utf8(&raw).expect("한글 도면은 UTF-8");
                for notice in [CONDITIONS, LIMITATION]
                {
                    assert_eq!(output.matches(notice).count(), 1);
                }
            }
        }
    }
    Ok(())
}

/// @brief 이전 버전의 안내문 한 줄과 설명 두 줄을 동결하고, 그때의 검토 해시와 도면으로만 재검수한다.
#[test]
fn prior_single_line_artifacts_remain_valid_against_frozen_pages() -> Result<()>
{
    let (current, options, snapshot) = sheets("A4", "landscape", 1.0, true)?;
    let (mut previous, _, _) = sheets("A4", "landscape", 1.0, false)?;
    for page in &mut previous
    {
        page["notes"] = json!([CONDITIONS, LIMITATION]);
        let primitives = page["primitives"].as_array_mut().expect("동결할 도면 벡터");
        primitives.push(text(12.0, 7.0, CONDITIONS, 2.5, "left"));
    }
    for format in [DrawingFormat::Svg, DrawingFormat::Dxf]
    {
        let input = json!({"format":format.name(), "options":options});
        let digest = review_digest(&snapshot, &input, &json!(previous), &Value::Null)?;
        let frozen: Value = serde_json::from_slice(&canonical_bytes(&json!({
            "pages":previous, "review_hash":digest
        }))?)?;
        let restored = review_digest(&snapshot, &input, &frozen["pages"], &Value::Null)?;
        assert_eq!(frozen["review_hash"], restored);
        assert_ne!(restored, review_digest(&snapshot, &input, &json!(current), &Value::Null)?);
        let pages = rows(&frozen["pages"])?;
        for index in 0..format.file_count(pages)
        {
            let raw = format.write(&previous, index, None)?;
            format.read(&raw, pages, index, &Value::Null)?;
            assert!(matches!(format.read(&raw, &current, index, &Value::Null), Err(Error::Integrity(_))));
        }
    }
    Ok(())
}

/// @brief 개별 도형은 같아도 도면 전체의 배율이나 표시 여부가 변한 SVG를 거부한다.
#[test]
fn svg_rejects_sheet_wide_overrides() -> Result<()>
{
    let (pages, _, _) = sheets("A3", "portrait", 1.5, false)?;
    let original = String::from_utf8(svg::write_page(&pages[0])?).expect("한글 SVG는 UTF-8");
    svg_reader::read_page(original.as_bytes(), &pages[0])?;
    for prefix in [
        r#"<svg style="display:none" "#,
        r#"<svg transform="scale(2)" "#,
        r#"<?xml-stylesheet type="text/css" href="paper.css"?><svg "#,
    ]
    {
        let changed = original.replacen("<svg ", prefix, 1);
        assert_ne!(changed, original);
        assert!(matches!(svg_reader::read_page(changed.as_bytes(), &pages[0]), Err(Error::Integrity(_))));
    }
    Ok(())
}

/// @brief Windows에서 실제 한글 글꼴을 포함한 PDF의 세 쪽을 별도 문자 판독기로 확인한다.
#[cfg(windows)]
#[test]
fn pdf_preserves_both_korean_notices_on_all_sheets() -> Result<()>
{
    let (pages, _, _) = sheets("A4", "landscape", 1.0, true)?;
    let font = pdf_font::Font::load()?;
    font.check_text(&pages)?;
    let raw = DrawingFormat::Pdf.write(&pages, 0, Some(&font))?;
    let report = DrawingFormat::Pdf.read(&raw, &pages, 0, &font.identity())?;
    assert_eq!(report["pages"], 3);
    assert_eq!(report["objects"], pages.len() * 9);
    Ok(())
}
