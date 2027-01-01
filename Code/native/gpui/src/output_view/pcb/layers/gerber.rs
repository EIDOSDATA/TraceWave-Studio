//! @brief Gerber 대응표와 실제 벡터 그림에서 같은 파일을 가리키고 XNC 수신 조건을 분리한다.

use super::*;

/// @brief 현재 표시 층의 식별자와 확정 파일명이 모두 맞을 때만 Job에서 역할·극성을 읽는다.
fn describe_file(link: &mapping::Pair, files: &[Value]) -> Option<String>
{
    let name = &link.path;
    let file = files.get(link.file_index)?;
    if file["Path"].as_str() != Some(name.as_str())
    {
        return None;
    }
    let (role, polarity) = cam::cam_file_attributes(file);
    Some(format!("{name} · {role} · {polarity}"))
}

/// @brief 확정한 Job의 XNC 이름을 그대로 표시한다. 개별 파일 열기와 전체 묶음 수신은 별도로 검수한다.
fn receiver_warning(files: &[Value]) -> Option<String>
{
    let drills = files.iter().filter_map(|file| file["Path"].as_str())
        .filter(|name| name.ends_with(".xnc")).collect::<Vec<_>>();
    if drills.is_empty()
    {
        return None;
    }
    Some(format!("GerbView 10.0.8에서 Job을 열면 XNC에 ‘Unexpected char’ 경고가 날 수 있습니다. \
        {} 파일은 Excellon 드릴로 따로 확인하십시오. 전체 묶음 수신은 판정 보류입니다.", drills.join(", ")))
}

/// @brief 폭이 충분하면 왼쪽에 대응표, 오른쪽에 현재 층을 두고 좁은 창에서는 행을 나눈다.
pub(super) fn layout(
    mut mapping: Div, picture: Option<Stateful<Div>>, layer: &str, active: Option<&mapping::Pair>, files: &[Value],
    focus: &FocusTarget, find: Option<Div>,
) -> Div
{
    let display = || label("pcb-display-layer", format!("표시 층 {layer}"));
    if picture.is_none()
    {
        mapping = mapping.child(display());
    }
    if let Some(file) = files.iter().find(|file| file["Path"] == "outline.gbr")
    {
        let (role, polarity) = cam::cam_file_attributes(file);
        mapping = mapping.child(label("pcb-gerber-outline",
            format!("기판 외곽 · {role} · outline.gbr · {polarity} · 포함")));
    }
    let panel = div().w_full().min_w_0().flex().flex_wrap().gap_2()
        .child(mapping.flex_basis(px(496.)).flex_grow(3.))
        .when_some(picture, |row, picture|
        {
            let file = active.and_then(|pair| describe_file(pair, files))
                .unwrap_or_else(|| "표시 층의 파일 대응 미확정".to_owned());
            // 대응표가 그림 위로 넘어가는 작은 창에서도 층 이름과 파일의 역할·극성을 함께 읽는다.
            let caption = div().min_w_0().flex().flex_wrap().items_center().justify_between()
                .gap_x_2().gap_y_1().px_1().bg(rgb(0xe7f1ff))
                .child(display().font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(0x133d72)))
                .child(label("pcb-gerber-active-file", file).text_color(rgb(0x1157b3)));
            let preview = div().min_w_0().flex().flex_col().gap_1()
                .child(picture)
                .child(caption)
                .when_some(find, |column, button| column.child(button));
            row.child(preview.flex_basis(px(272.)).flex_grow(2.))
        });
    div().w_full().min_w_0().flex().flex_col().gap_2()
        .child(focus.track_trailing_preview(panel))
        .child(label("pcb-gerber-evidence",
            "Gerber의 명시 형상과 속성만 대조합니다. 급전과 RF 조건은 sidecar.json에 보존합니다.".to_owned()))
        .when_some(receiver_warning(files), |body, message|
        {
            body.child(label("pcb-gerber-xnc-warning", message)
                .p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x85450b)))
        })
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 실제 표시층에 대한 연결과 설명을 함께 검사한다.
    fn current_file(meta: &Value, files: &[Value]) -> Option<String>
    {
        let active = uuid(&meta["view_layer_id"])?;
        let links = mapping::pairs(meta, files);
        describe_file(links.iter().find(|pair| pair.layer == active)?, files)
    }

    /// @brief 이름이 같은 도체층과 마스크를 이름이나 순번으로 바꿔 연결하지 않는다.
    #[test]
    fn gerber_selection_uses_the_reviewed_layer_id_and_file_name()
    {
        let bottom = Uuid::from_u128(1);
        let mask = Uuid::from_u128(2);
        let mut meta = json!({"view_layer_id":mask,"layers":[
            {"id":bottom,"name":"중복","role":"conductor","state":"explicit_conductor","selected":true,"target_label":"bottom.gbr"},
            {"id":Uuid::from_u128(3),"name":"상부","role":"conductor","state":"explicit_conductor","selected":false},
            {"id":mask,"name":"중복","role":"solder_mask","side":"top","state":"used","selected":true,"target_label":"mask.gbr"}
        ]});
        let files = [json!({"Path":"mask.gbr","FileFunction":"Soldermask,Top","FilePolarity":"Negative"}),
            json!({"Path":"bottom.gbr","FileFunction":"Copper,L2,Bot","FilePolarity":"Positive"})];
        assert_eq!(current_file(&meta,&files).as_deref(),Some("mask.gbr · Soldermask,Top · 음 극성"));
        assert_eq!(current_file(&meta,&files[1..]),None);
        meta["layers"][2]["selected"] = json!(false);
        assert_eq!(current_file(&meta,&files),None);
        meta["view_layer_id"] = json!(bottom);
        assert_eq!(current_file(&meta,&files).as_deref(),Some("bottom.gbr · Copper,L2,Bot · 양 극성"));
    }

    /// @brief 선택된 파일 이름이 바뀌면 같은 순번의 다른 역할과 극성을 현재 그림에 붙이지 않는다.
    #[test]
    fn preview_rejects_a_replaced_file_at_the_same_position()
    {
        let link = mapping::Pair
        {
            layer: Uuid::from_u128(1), layer_index: 2, file_index: 0, path: "mask.gbr".to_owned(),
        };
        let replacement = json!({"Path":"top.gbr","FileFunction":"Copper,L1,Top","FilePolarity":"Positive"});
        assert_eq!(describe_file(&link, &[replacement]), None);
        assert_eq!(describe_file(&link, &[]), None);
    }

    /// @brief 144 DPI, 앱 125%의 세로 배치에서 그림, 층과 파일 한 줄, 찾기와 전층 범위 한 줄을 함께 노출한다.
    #[test]
    fn gerber_preview_and_both_caption_rows_fit_above_the_dock()
    {
        let available = px(435. - 2. * 9.);
        let rows = px(42. + 58. + 2. * 8.);
        assert!(px(PREVIEW_HEIGHT) * 1.5 + rows <= available);
        assert!(px(PREVIEW_HEIGHT) * 1.5 + rows + px(2. * 7.) > available);
    }

    /// @brief XNC 없는 기판에는 드릴 파일을 만들어 표시하지 않고 묶음 판정도 추정하지 않는다.
    #[test]
    fn gerber_receiver_notice_names_only_the_reviewed_xnc_files()
    {
        let files = [json!({"Path":"top.gbr"}), json!({"Path":"plated.xnc"}), json!({"Path":"nonplated.xnc"})];
        assert!(receiver_warning(&files[..1]).is_none());
        let partial = receiver_warning(&files[..2]).unwrap();
        assert!(partial.contains("plated.xnc"));
        assert!(!partial.contains("nonplated.xnc"));
        let complete = receiver_warning(&files).unwrap();
        assert!(complete.contains("Unexpected char"));
        assert!(complete.contains("plated.xnc, nonplated.xnc"));
        assert!(complete.contains("판정 보류"));
    }
}
