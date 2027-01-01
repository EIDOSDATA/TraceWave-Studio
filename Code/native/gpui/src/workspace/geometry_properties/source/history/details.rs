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
            .role(Role::Group).aria_label(title.clone()).px_2().py_1().bg(rgb(0xf4f7fb))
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
        let before = &change["before"];
        let after = &change["after"];
        let names = if fields.iter().any(|key| key == "name")
        {
            pair("name", field_title("name"), value(before, "name"), value(after, "name"))
        }
        else
        {
            pair("object-name", "대상 표시 이름", name("before_name"), name("after_name"))
        };
        let centers = fields.iter().any(|key| key == "center")
            .then(|| (center(&before["center"]), center(&after["center"])))
            .filter(|(left, right)| left.is_some() || right.is_some());
        let show_original = centers.is_some();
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
        div().min_w_0().flex().flex_col().gap(gpui::px(4.0))
            .child(self.detail.track_section(heading))
            .child(actions)
            .child(label("geometry-history-command", format!("명령 {} · {}",
                text(&change["command_type"]), text(&change["command_id"]))))
            .when(undo.is_object(), |panel|
            {
                panel.child(label("geometry-history-undo-redo", format!("{action} · 대상 명령 {}",
                    text(&undo["target_command_id"]))))
            })
            .child(names)
            .child(pair("revision", "개정", text(&change["parent_revision_id"]).to_owned(), text(&change["revision_id"]).to_owned()))
            .when_some(centers, |panel, (left, right)|
            {
                panel.child(pair("center", field_title("center"),
                    left.unwrap_or_else(|| value(before, "center")), right.unwrap_or_else(|| value(after, "center"))))
            })
            .child(div().flex().flex_wrap().items_center().gap_2()
                .when_some(context["position"].as_u64(), |line, position|
                {
                    line.child(label("geometry-history-position", format!("최신순 부모 구간 {position}")))
                })
                .child(label("geometry-history-reason", format!("변경 사유 · {reason}"))))
            .children(fields.iter().filter_map(Value::as_str).filter(|key| *key != "name").map(|field|
            {
                if field == "center" && show_original
                {
                    pair("center-raw", "중심 원문", value(before, field), value(after, field))
                }
                else
                {
                    pair(field, field_title(field), value(before, field), value(after, field))
                }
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
            .min_w_0().px_2().py_1().border_1().border_color(rgb(EDGE)).bg(rgb(0xf8fafd))
    };
    div().min_w_0().grid().grid_cols(2).gap_2()
        .child(side("before", "변경 전", before))
        .child(side("after", "변경 후", after))
}

/// @brief 현재 설계로 과거 수식을 다시 계산하지 않고 저장한 SI 길이나 매개변수 식별자를 표시한다.
fn center(point: &Value) -> Option<String>
{
    let axis = |entry: &Value| -> Option<String>
    {
        if let Some(id) = entry["parameter_id"].as_str()
        {
            Uuid::parse_str(id).ok()?;
            return Some(format!("매개변수 {id}"));
        }
        (entry["dimension"] == "length" && entry["value_si"].is_number())
            .then(|| format!("{} m", entry["value_si"]))
    };
    let [x, y] = rows(point) else { return None };
    Some(format!("X {} · Y {}", axis(x)?, axis(y)?))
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

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 원호 중심 한 축이 수식 참조로 바뀌면 전체 식별자와 반대 축의 원래 길이가 함께 남는다.
    #[test]
    fn center_compares_stored_lengths_with_parameter_references()
    {
        let mut row = json!({"center":[{"dimension":"length","value_si":0.011,"display_unit":"mm"},
            {"dimension":"length","value_si":0.006,"source_refs":["saved"]}]});
        assert_eq!(center(&row["center"]).as_deref(), Some("X 0.011 m · Y 0.006 m"));
        let id = "a39b9332-d98d-4760-a388-ef124156c27a";
        row["center"][0] = json!({"parameter_id":id});
        assert_eq!(center(&row["center"]), Some(format!("X 매개변수 {id} · Y 0.006 m")));
        assert_eq!(value(&row, "center"), row["center"].to_string());
    }

    /// @brief 알 수 없는 축, 누락된 값과 원문 대신 남은 지문은 좌표로 추정하지 않는다.
    #[test]
    fn unsupported_center_keeps_original_evidence()
    {
        let row = json!({"center":{"content_sha256":"abc","bytes":400}});
        assert_eq!(center(&row["center"]), None);
        assert_eq!(value(&row, "center"), "400바이트 · SHA-256 abc");
        assert_eq!(value(&Value::Null, "center"), "기록 없음");
        assert_eq!(center(&json!([{"dimension":"angle","value_si":0.25},{"dimension":"length","value_si":1}])), None);
        assert_eq!(center(&json!([{"parameter_id":"invalid"},{"dimension":"length","value_si":1}])), None);
    }
}
