//! @brief 3D 속성은 생성 당시의 이름과 층을 먼저 보여 주고 긴 식별자는 펼쳐서 확인한다.

use super::*;
use controls::{Controls, action};
use gpui::Div;

/// @brief 현재 도면의 이름을 과거 결과에 덮어씌우지 않고, 평면 투영이 없으면 원본 ID를 남긴다.
pub(super) fn source_names(scene: Option<&Value>) -> BTreeMap<Uuid, String>
{
    scene.and_then(|value| value["shapes"].as_array()).into_iter().flatten().filter_map(|row|
    {
        let id = Uuid::parse_str(row["id"].as_str()?).ok()?;
        let name = row["label"].as_str()?;
        (!name.trim().is_empty()).then(|| (id, name.to_owned()))
    }).collect()
}

impl OrbitView
{
    /// @brief 원본 대조 실패는 다른 몸체나 화면의 경고로 남지 않게 현재 선택에 귀속한다.
    pub(crate) fn set_source_error(&mut self, message: Option<String>)
    {
        self.source_error = message;
    }

    /// @brief 선택한 몸체와 원본의 연결을 사용하기 직전에 봉인 자료와 화면을 다시 대조한다.
    pub(crate) fn verify_source(&self, project: &Project, id: Uuid) -> Result<()>
    {
        let chosen = self.chosen.and_then(|index| self.mesh.bodies.get(index));
        if chosen.is_none_or(|body| body.identity.source_entity_ids.as_slice() != [id])
        {
            return Err(tracewave_core::Error::Conflict("몸체를 다시 선택한 뒤 원본을 찾으십시오."));
        }
        let checked = match &self.manifest
        {
            Some(path) => project.read_cad_mesh(path)?,
            None => project.desktop_cad_mesh_for_run(self.mesh.run_id)?,
        };
        if !self.same_mesh(&checked)
        {
            return Err(tracewave_core::Error::Integrity("표시한 CAD와 원본이 다릅니다. 형상을 다시 여십시오."));
        }
        Ok(())
    }

    /// @brief 동일한 이름이 있어도 몸체 순번과 층을 함께 제시하고 전체 ID는 접근성 이름에 유지한다.
    pub(super) fn selection_text(&self) -> (String, String)
    {
        let Some(index) = self.chosen else
        {
            return ("선택한 몸체 없음".to_owned(), "선택한 몸체 없음".to_owned());
        };
        let identity = &self.mesh.bodies[index].identity;
        let layer = self.layers.iter().find(|(id, _)| *id == identity.layer_id)
            .map_or("레이어 미지정", |(_, name)| name.as_str());
        let name = match identity.source_entity_ids.as_slice()
        {
            [id] => self.source_names.get(id).cloned().unwrap_or_else(|| id.to_string()),
            [] => "연결된 도형 없음".to_owned(),
            ids => format!("원본 도형 {}개", ids.len()),
        };
        let summary = format!("{name} · {layer} · {}번", index + 1);
        let sources = identity.source_entity_ids.iter().map(Uuid::to_string).collect::<Vec<_>>();
        let details = format!("몸체 {} · 원본 {} · 레이어 {}", identity.id, sources.join(", "), identity.layer_id);
        (summary, details)
    }

    /// @brief CAD 생성, 저장 개정과 편집 개정을 구분하고 재검증 범위를 명확하게 표시한다.
    pub(super) fn properties(
        &self, saved: Uuid, head: Uuid, visible: usize, targets: &Controls, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let caption = if saved == self.revision()
        {
            "저장 개정의 CAD"
        }
        else
        {
            "이전 개정의 CAD"
        };
        let relation = if head == self.revision()
        {
            "현재 편집과 일치"
        }
        else
        {
            "현재 편집과 다름"
        };
        let (summary, details) = self.selection_text();
        let triangles: usize = self.mesh.bodies.iter().map(|body| body.triangles.len()).sum();
        let title = if self.show_ids
        {
            "식별자 접기"
        }
        else
        {
            "전체 식별자 보기"
        };
        let button = action(control("cad-identifiers", title, 79), cx, |workspace, _, cx|
        {
            if let Some(view) = &mut workspace.orbit
            {
                view.show_ids = !view.show_ids;
                cx.notify();
            }
        });
        let reference = |id: &'static str, title: &str, value: Uuid|
        {
            let full = format!("{title} · {value}");
            let text = if self.show_ids
            {
                full.clone()
            }
            else
            {
                format!("{title} · {:08x}", value.as_fields().0)
            };
            label(id, text).aria_value(full)
        };
        div().flex().flex_col().min_w_0().gap_2().p_2().bg(rgb(0xffffff)).border_1().border_color(rgb(0xd5deea))
            .child(section_title("표시 상태").text_sm())
            .child(label("cad-count", format!("몸체 {}개 중 {visible}개 표시", self.mesh.bodies.len())))
            .child(div().id("cad-picked").accessibility_id("cad-picked").role(Role::Status)
                .aria_label(format!("{summary} · {details}")).p_2().bg(rgb(0xeaf3ff))
                .child(summary)
                .when(self.show_ids && self.chosen.is_some(), |panel| panel.child(div().text_sm().child(details))))
            .child(section_title("봉인한 원본").text_sm())
            .child(reference("cad-revision", caption, self.revision()))
            .child(reference("cad-current", relation, head))
            .child(reference("cad-run", "CAD 실행", self.mesh.run_id))
            .child(targets.details.track(button))
            .child(section_title("검증 상태").text_sm())
            .child(label("cad-faces", format!("표시 메시 · 삼각형 {triangles}개 · mm")))
            .child(label("cad-status", "형상 생성됨 · 독립 수신과 제작·측정은 별도 검수".to_owned()))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 봉인한 이름의 기호는 사용자 원문으로 유지하고 이름이 없는 항목을 임의로 추정하지 않는다.
    #[test]
    fn labels_come_only_from_supplied_scene()
    {
        let id = Uuid::new_v4();
        let source = serde_json::json!({"shapes":[
            {"id":id, "label":"기준선 A/B"},
            {"id":Uuid::new_v4(), "label":""},
            {"id":"unknown", "label":"실행"}
        ]});
        let names = source_names(Some(&source));
        assert_eq!(names.len(), 1);
        assert_eq!(names[&id], "기준선 A/B");
        assert!(source_names(None).is_empty());
    }
}
