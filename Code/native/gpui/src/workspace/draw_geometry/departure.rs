//! @brief 새 선과 원호의 입력 원문 및 확정한 점을 이탈 확인에 전달한다.

#[cfg(test)]
mod tests;

use super::{Context, Draft, DraftPoint, Drawing, LayerVisibility, LengthDisplayUnit, Relation, Tool, Uuid, Workspace};
use crate::core_display::unit_caption;
use crate::workspace::input_review::{Comparison, DesignDraft, Editor, Owner, changed};

/// @brief 아직 지정하지 않은 좌표와 이미 지정한 점을 구별하고 마우스 후보는 제외한다.
struct DrawingInput<'a>
{
    tool: Tool,
    layer: Option<Uuid>,
    unit: LengthDisplayUnit,
    width: &'a str,
    x: &'a str,
    y: &'a str,
    points: &'a [DraftPoint],
    constraints: bool,
    clockwise: bool,
}

impl DrawingInput<'_>
{
    /// @brief 검증 전에 단위와 숫자 원문, 같은 이름의 층과 구속 대상까지 구분한다.
    fn comparisons(&self, drawing: &Drawing) -> Vec<Comparison>
    {
        let (symbol, _) = unit_caption(self.unit);
        let mut rows = Vec::new();
        if let Some(id) = self.layer
        {
            let name = drawing.layers.iter().enumerate().find(|(_, layer)| layer.id == id)
                .map_or_else(|| id.to_string(), |(index, layer)| format!("{} · {}", index + 1, layer.name));
            rows.push(("활성 층".to_owned(), "미선택".to_owned(), name));
        }
        rows.extend(changed(&format!("선폭 ({symbol})"), "", self.width));
        if self.constraints
        {
            rows.push(("그리기 구속".to_owned(), "끔".to_owned(), "켬".to_owned()));
        }
        if self.clockwise
        {
            rows.push(("원호 방향".to_owned(), "반시계 방향".to_owned(), "시계 방향".to_owned()));
        }
        for (step, point) in self.tool.steps().iter().zip(self.points)
        {
            let [x, y] = point.position.map(|value| self.unit.from_mm(value));
            let mut text = format!("X {x} · Y {y}");
            if [x, y].map(|value| self.unit.to_mm(value)) != point.position
            {
                let [x_mm, y_mm] = point.position;
                text.push_str(&format!(" (X {x_mm} · Y {y_mm} mm)"));
            }
            if let Some(relation) = point.relation
            {
                text.push_str(" · ");
                text.push_str(&relation.review_label(drawing));
            }
            rows.push((format!("{step} ({symbol})"), "미지정".to_owned(), text));
        }
        rows.extend(changed(&format!("다음 점 X ({symbol})"), "", self.x));
        rows.extend(changed(&format!("다음 점 Y ({symbol})"), "", self.y));
        rows
    }
}

impl Relation
{
    /// @brief 같은 이름의 도체라도 프로젝트 순서와 참조 끝점으로 구속 위치를 구분한다.
    fn review_label(self, drawing: &Drawing) -> String
    {
        let target = |id: Uuid|
        {
            drawing.visible_entities(&LayerVisibility::default()).position(|other| other == id)
                .map_or_else(|| id.to_string(), |index|
                {
                    format!("{} · {}", index + 1, drawing.name(id).unwrap_or("도형"))
                })
        };
        let label = self.label();
        match self
        {
            Self::Coincident { id, anchor, .. } | Self::Tangent { id, anchor } =>
            {
                format!("{label} · {} {}", target(id), anchor.label())
            }
            Self::Midpoint { id, .. } => format!("{label} · {}", target(id)),
            Self::Horizontal | Self::Vertical => label.to_owned(),
        }
    }
}

impl Draft
{
    /// @brief 조합 중인 칸을 우선하고 저장만 남은 도형은 저장 단추로 돌아간다.
    pub(in crate::workspace) fn review_input(&self, drawing: &Drawing, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        let width = self.width.read(cx);
        let x = self.x.read(cx);
        let y = self.y.read(cx);
        let composition = [width, x, y].into_iter().find(|note| note.committed_value().is_none());
        let input = DrawingInput
        {
            tool: self.tool,
            layer: self.layer,
            unit: self.unit,
            width: width.value(),
            x: x.value(),
            y: y.value(),
            points: &self.points,
            constraints: self.constraints,
            clockwise: self.clockwise,
        };
        let comparisons = input.comparisons(drawing);
        if comparisons.is_empty() && composition.is_none() && !self.applied
        {
            return None;
        }
        let focus = if let Some(note) = composition
        {
            note.focus.clone()
        }
        else if self.applied
        {
            self.save_focus.clone()
        }
        else
        {
            [x, y].into_iter().find(|note| !note.value().is_empty()).unwrap_or(width).focus.clone()
        };
        Some(DesignDraft
        {
            owner: Owner
            {
                editor: Editor::Drawing,
                object: self.id,
                command: self.command,
                revision: self.revision,
            },
            title: self.tool.title().to_owned(),
            comparisons,
            focus,
            composing: composition.is_some(),
            applied: self.applied,
        })
    }
}
