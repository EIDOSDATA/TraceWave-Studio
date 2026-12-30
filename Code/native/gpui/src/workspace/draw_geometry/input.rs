//! @brief 도면에 점을 남기기 전에 축과 선폭을 표시 단위에서 확인하고 잘못된 칸으로 돌아간다.

use super::*;
use crate::core_display::unit_caption;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field
{
    X,
    Y,
    Width,
}

impl Field
{
    fn label(self) -> &'static str
    {
        match self
        {
            Self::X => "다음 점 X",
            Self::Y => "다음 점 Y",
            Self::Width => "선폭",
        }
    }

    /// @brief 부호나 미완성 지수를 0으로 바꾸지 않는다. 좌표만 음수와 0을 허용한다.
    fn millimeters(self, value: Option<&str>, unit: LengthDisplayUnit) -> Result<f64>
    {
        let value = value.and_then(|text| text.trim().parse::<f64>().ok())
            .map(|number| unit.to_mm(number)).filter(|number| number.is_finite())
            .ok_or(Error::Unit("유한한 숫자를 입력하세요."))?;
        if self == Self::Width && value <= 0.0
        {
            return Err(Error::Unit("0보다 큰 값을 입력하세요."));
        }
        if self != Self::Width && value.abs() > 1e9
        {
            return Err(Error::Geometry("2D 표시 범위 안의 좌표를 입력하세요."));
        }
        Ok(value)
    }
}

impl Draft
{
    /// @brief 처음 실패한 입력의 원문과 다른 칸을 유지한다. 확정에 성공할 때 해당 오류를 지운다.
    pub(super) fn read_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Workspace>) -> Option<f64>
    {
        let input = match field
        {
            Field::X => &self.x,
            Field::Y => &self.y,
            Field::Width => &self.width,
        };
        let value = input.read(cx).committed_value();
        match field.millimeters(value, self.unit)
        {
            Ok(number) =>
            {
                if self.invalid.as_ref().is_some_and(|(active, _)| *active == field)
                {
                    self.invalid = None;
                }
                Some(number)
            }
            Err(error) =>
            {
                let (symbol, _) = unit_caption(self.unit);
                let message = error.to_string();
                let text = match message.split_once(' ')
                {
                    Some((code, hint)) => format!("{} ({symbol}) · {code}\n{hint}", field.label()),
                    None => format!("{} ({symbol}) · {message}", field.label()),
                };
                self.invalid = Some((field, text));
                input.read(cx).focus.clone().focus(window, cx);
                cx.notify();
                None
            }
        }
    }

    /// @brief 아래 작업 표시줄에 가리지 않게 입력과 같은 속성 영역에 안내를 둔다.
    pub(super) fn input_alert(&self, width: bool) -> Option<gpui::Stateful<Div>>
    {
        let (field, message) = self.invalid.as_ref()?;
        ((*field == Field::Width) == width).then(||
        {
            div().id("draw-error").accessibility_id("draw-error").role(gpui::Role::Alert)
                .aria_label(message.clone()).w_full().flex_none().p_1().text_sm()
                .text_color(rgb(0x842b12)).bg(rgb(0xfff2eb)).child(message.clone())
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn unfinished_coordinates_and_zero_width_do_not_commit()
    {
        let unit = LengthDisplayUnit::Micrometer;
        for text in [None, Some("-"), Some("8500.500123450e"), Some("NaN"), Some("inf")]
        {
            assert!(Field::Y.millimeters(text, unit).is_err());
        }
        assert!(Field::Width.millimeters(Some("0.0000"), unit).is_err());
        assert!(Field::Width.millimeters(Some("-1"), unit).is_err());
        assert_eq!(Field::X.millimeters(Some("-250"), unit).unwrap(), -0.25);
        assert_eq!(Field::Y.millimeters(Some("0"), unit).unwrap(), 0.0);
        assert_eq!(Field::Width.millimeters(Some("2e2"), unit).unwrap(), 0.2);
    }
}
