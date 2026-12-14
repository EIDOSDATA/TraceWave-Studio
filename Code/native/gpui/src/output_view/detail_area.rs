//! @brief 봉인한 층과 사용자 상세 영역을 공용 도면 옵션에 추가한다.

use super::{action, drawing_change, choice, control, label, rows, section_title};
use crate::note::Note;
use crate::workspace::Workspace;
use gpui::{App, Context, Div, Entity, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

pub(super) struct Area
{
    open: bool,
    layer: Option<Uuid>,
    name: Entity<Note>,
    bounds: Entity<Note>,
}

impl Area
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {open:false,layer:None,
            name:cx.new(|cx| Note::new("output-detail-name","상세 이름",cx).with_tab_index(172)),
            bounds:cx.new(|cx| Note::new("output-detail-bounds","상세 좌표 (mm) · X 최소, Y 최소, X 최대, Y 최대",cx)
                .with_tab_index(173))}
    }

    pub(super) fn is_open(&self) -> bool
    {
        self.open
    }

    /// @brief 원본을 바꾸면 이전 층 선택을 해제한다.
    pub(super) fn reset_selection(&mut self)
    {
        self.open = false;
        self.layer = None;
    }

    pub(super) fn toggle(&mut self, options: &Value)
    {
        self.open = !self.open;
        if self.open && self.layer.is_none()
        {
            self.layer = rows(&options["views"]).iter().filter(|view| view["kind"] == "layer")
                .find_map(|view| view["layer_id"].as_str().and_then(|id| Uuid::parse_str(id).ok()));
        }
    }

    /// @brief 확정한 이름과 유한한 좌표 사각형만 상세 뷰로 저장한다.
    fn view(&self, cx: &App) -> Result<Value>
    {
        let layer = self.layer.ok_or(Error::Schema("상세를 표시할 봉인 층을 선택하십시오."))?;
        let name = self.name.read(cx).committed_value().ok_or(Error::Schema("상세 이름의 한글 조합을 먼저 확정하십시오."))?;
        if name.trim().is_empty() || name.chars().count() > 120
        {
            return Err(Error::Schema("상세 이름은 1~120자로 입력하십시오."));
        }
        let value = self.bounds.read(cx).committed_value().ok_or(Error::Schema("상세 좌표 입력을 먼저 확정하십시오."))?;
        let invalid = Error::Schema("X 최소, Y 최소, X 최대, Y 최대를 쉼표로 구분해 입력하십시오.");
        let values = value.split(',').take(5).map(|coordinate| coordinate.trim().parse::<f64>().ok()
            .filter(|value| value.is_finite() && value.abs() <= 1e6).ok_or(Error::Schema("상세 좌표는 ±1,000,000 mm 이내의 숫자여야 합니다.")))
            .collect::<Result<Vec<_>>>()?;
        let [left,bottom,right,top] = <[f64;4]>::try_from(values).map_err(|_| invalid)?;
        if left >= right || bottom >= top
        {
            return Err(Error::Schema("상세 영역의 최소 좌표는 최대 좌표보다 작아야 합니다."));
        }
        Ok(json!({"kind":"detail","layer_id":layer,"bounds_mm":[left,bottom,right,top],"label":name}))
    }

    /// @brief 상세 이름과 좌표 초안을 표시하고 추가한 상세의 삭제 버튼을 제공한다.
    pub(super) fn render(&self, layers: &[Value], views: &[Value], cx: &mut Context<Workspace>) -> Div
    {
        let selected = views.iter().filter(|view| view["kind"] == "detail").collect::<Vec<_>>();
        let mut panel = div().flex().flex_col().gap_2().border_1().border_color(rgb(0xd3dce5)).rounded_md().p_2()
            .child(section_title("상세 도면"));
        if self.open
        {
            let mut options = div().flex().flex_wrap().gap_1();
            for (index,layer) in layers.iter().enumerate()
            {
                let Some(id) = layer["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()) else
                {
                    continue;
                };
                let name = layer["name"].as_str().unwrap_or("이름 미기록 층");
                options = options.child(choice(format!("output-detail-layer-{index}"),name.to_owned(),self.layer == Some(id),
                    150+index as isize).on_click(action(cx,move |output,_,_| {
                        output.area.layer = Some(id);
                        Ok(())
                    })));
            }
            panel = panel.child(label("output-detail-layer-label","상세 도면의 층".to_owned()))
                .child(options)
                .child(div().flex().flex_wrap().gap_2()
                    .child(div().flex_1().min_w(px(165.)).child(self.name.clone()))
                    .child(div().flex_1().min_w(px(220.)).child(self.bounds.clone())))
                .child(control("output-detail-add","상세 뷰 추가",174).on_click(drawing_change(cx,|output,_,cx| {
                    let area = output.area.view(cx)?;
                    if rows(&output.options["views"]).contains(&area)
                    {
                        return Err(Error::Conflict("같은 층, 이름과 좌표의 상세 뷰가 이미 있습니다."));
                    }
                    output.update_view(&area)
                })));
        }
        for (index,view) in selected.into_iter().enumerate()
        {
            let name = view["label"].as_str().unwrap_or("상세 영역");
            let target = view.clone();
            panel = panel.child(choice(format!("output-detail-remove-{index}"),format!("상세 제거 · {name}"),false,200+index as isize)
                .on_click(drawing_change(cx,move |output,_,_| output.update_view(&target))));
        }
        panel
    }
}
