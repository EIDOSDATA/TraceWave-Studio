//! @brief 선택한 개정의 변경 전후 값과 같은 명령의 사유, 이름과 채택 사본을 나란히 보여 준다.

use super::*;

impl View
{
    /// @brief 원래 명령과 실행 취소 대상은 서로 다른 식별자로 표시하고 재실행은 제공하지 않는다.
    pub(super) fn details(&self, change: &Value, target: Change, frame: Frame, cx: &mut Context<Workspace>) -> Div
    {
        let token = self.records.selection.token;
        let revision = target.revision.to_string();
        let short = &revision[..8];
        let context = &change["desktop"];
        let action = values::action(change);
        let title = format!("선택한 변경 · {action} · 개정 {short}");
        let heading = div().id("geometry-history-detail").accessibility_id("geometry-history-detail")
            .role(Role::Group).aria_label(title.clone()).p_2().bg(rgb(0xf4f7fb))
            .border_1().border_color(rgb(EDGE)).focus(|style| style.border_color(rgb(ACCENT)))
            .child(section_title(title));
        let back = frame.bind(control("geometry-history-return", "선택한 변경으로", 70), cx,
            move |workspace, window, cx| workspace.return_to_change(token, target, window, cx));
        let copy = frame.bind(control("geometry-source-copy", "변경 정보 복사", 71)
            .aria_label(format!("변경 정보 복사 · 개정 {revision}")), cx,
            move |workspace, window, cx| workspace.copy_change(token, target, window, cx));
        let reason = context["reason"].as_str().unwrap_or("미기록");
        let name = |key: &str| context[key].as_str().unwrap_or("기록 없음").to_owned();
        let undo = &change["history_action"];
        let fields = rows(&change["fields"]);
        let actions = div().id(format!("history-change-{token}")).min_w_0()
            .flex().flex_wrap().items_center().gap_2()
            .child(self.back.track(back))
            .child(self.copy.track(copy))
            .when(self.records.selection.copied, |line|
            {
                let message = format!("변경 정보를 복사했습니다. 개정 {short}");
                line.child(div().id("geometry-history-copied").accessibility_id("geometry-history-copied")
                    .role(Role::Status).aria_label(message.clone()).child(message).text_color(rgb(ACCENT)))
            });
        div().min_w_0().flex().flex_col().gap_2()
            .child(self.detail.track_section(heading))
            .child(actions)
            .child(div().flex().flex_wrap().items_center().gap_2()
                .when_some(context["position"].as_u64(), |line, position|
                {
                    line.child(label("geometry-history-position", format!("최신순 부모 구간 {position}")))
                })
                .child(label("geometry-history-reason", format!("변경 사유 · {reason}"))))
            .child(pair("revision", "개정", text(&change["parent_revision_id"]).to_owned(), text(&change["revision_id"]).to_owned()))
            .when(!fields.iter().any(|key| key == "name"), |panel|
            {
                panel.child(pair("object-name", "대상 표시 이름", name("before_name"), name("after_name")))
            })
            .child(label("geometry-history-command", format!("명령 {} · {}",
                text(&change["command_type"]), text(&change["command_id"]))))
            .when(undo.is_object(), |panel|
            {
                panel.child(label("geometry-history-undo-redo", format!("{action} · 대상 명령 {}",
                    text(&undo["target_command_id"]))))
            })
            .children(fields.iter().filter_map(Value::as_str).map(|field|
            {
                pair(field, field_title(field), value(&change["before"], field), value(&change["after"], field))
            }))
            .child(label("geometry-history-object", format!("도체 {} · 변경 시각 {}",
                text(&context["geometry_id"]), text(&context["modified_at"]))))
            .child(label("geometry-history-adoption", format!("최초 출처 사본 · {}", values::origin(change))))
            .when(context["before_origin_hash"].is_string() || context["after_origin_hash"].is_string(), |panel|
            {
                panel.child(pair("origin", "채택 SHA-256", name("before_origin_hash"), name("after_origin_hash")))
            })
    }
}

/// @brief 같은 열 구조와 접근성 식별자로 변경 전후 값을 보여 준다.
fn pair(key: &str, title: &str, before: String, after: String) -> Div
{
    let side = |prefix: &str, caption: &str, content: String|
    {
        label(format!("geometry-history-{prefix}-{key}"), format!("{caption} {title} · {content}"))
            .min_w_0().p_2().border_1().border_color(rgb(EDGE)).bg(rgb(0xf8fafd))
    };
    div().min_w_0().grid().grid_cols(2).gap_2()
        .child(side("before", "변경 전", before))
        .child(side("after", "변경 후", after))
}

/// @brief 도체 필드의 의미가 분명한 경우에만 익숙한 한국어 이름을 붙인다.
fn field_title(key: &str) -> &str
{
    match key
    {
        "name" => "표시 이름",
        "id" => "도체 ID",
        "kind" => "도체 종류",
        "source_ref" => "출처",
        "include_in_export" => "내보내기 포함",
        "include_in_em" => "EM 포함",
        "layer_id" => "층 ID",
        "center" => "중심",
        "width" => "선폭",
        "start" => "시작점",
        "end" => "끝점",
        _ => key,
    }
}

/// @brief 좌표와 매개변수는 원문대로 남기고 큰 값은 코어가 반환한 지문과 바이트 수로 표시한다.
fn value(row: &Value, field: &str) -> String
{
    let Some(value) = row.get(field) else
    {
        return "기록 없음".to_owned();
    };
    if let (Some(hash), Some(bytes)) = (value["content_sha256"].as_str(), value["bytes"].as_u64())
    {
        return format!("{bytes}바이트 · SHA-256 {hash}");
    }
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}
