//! @brief 설치 조건을 떠나기 전에 이동 목적지와 실제로 바뀐 원문만 보여 준다.

use super::departure::Departure;
use super::draft::caption;
use super::model::{Fields, KEYS, Source};
use crate::workspace::input_review::Comparison;

/// @brief 지운 조건과 사용자가 입력한 ‘미정’이라는 글자를 구분한다.
fn displayed(key: &str, value: &str) -> String
{
    if key != "name"
    {
        match value
        {
            "" => return "미정".to_owned(),
            "미정" => return "“미정” (직접 입력)".to_owned(),
            _ => {}
        }
    }
    value.to_owned()
}

impl Source
{
    /// @brief 같은 이름의 설치 환경도 ID가 다른 경우 이동할 곳을 구별한다.
    pub(super) fn destination(&self, action: Departure) -> String
    {
        match action
        {
            Departure::Select(id) =>
            {
                let name = self.choices.iter().find(|choice| choice.0 == id)
                    .map_or("설치 시나리오", |choice| choice.1.as_str());
                format!("전환할 환경  {name} · {id}")
            }
            Departure::Reset(_) => "현재 설치 조건을 저장값으로 복원".to_owned(),
            Departure::Design => "설계로 돌아가기".to_owned(),
            Departure::Window => "본창 닫기".to_owned(),
        }
    }

    /// @brief 오류가 있는 수치도 정규화하지 않고 사용자 입력과 저장값을 같은 단위로 비교한다.
    pub(super) fn comparisons(&self, fields: &Fields) -> Vec<Comparison>
    {
        let mut rows = Vec::new();
        for key in KEYS
        {
            let before = &self.fields.values[key];
            let entered = &fields.values[key];
            if before != entered
            {
                rows.push((caption(&self.report, key), displayed(key, before), displayed(key, entered)));
            }
        }
        rows
    }
}
