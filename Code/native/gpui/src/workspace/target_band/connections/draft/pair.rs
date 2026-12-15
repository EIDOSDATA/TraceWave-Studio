//! @brief 연결 양끝의 저장 ID와 표시 이름을 분리하고 바꾼 쪽의 중복을 판정한다.

use super::{SIDES, rows, text};
use serde_json::Value;
use std::collections::HashSet;

pub(super) struct Pair
{
    pub(super) ids: [String; 2],
    last: usize,
    shared: HashSet<String>,
}

impl Pair
{
    /// @brief 전체 목록에서 ID 앞 여덟 자리가 같은 경우는 검색 결과를 좁혀도 전체 ID로 구별한다.
    pub(super) fn new(record: &Value, objects: &[Value]) -> Self
    {
        let mut seen = HashSet::new();
        let mut shared = HashSet::new();
        for object in objects
        {
            if let Some(prefix) = text(&object["value"]).get(..8)
            {
                if !seen.insert(prefix)
                {
                    shared.insert(prefix.to_owned());
                }
            }
        }
        let ids = std::array::from_fn(|side|
        {
            record["endpoints"][side]["id"].as_str().unwrap_or_default().to_owned()
        });
        Self { ids, last: 0, shared }
    }

    /// @brief 같은 항목을 다시 열거나 현재 선택을 유지하면 마지막 변경 위치는 그대로 둔다.
    pub(super) fn select(&mut self, side: usize, id: &str)
    {
        if self.ids[side] != id
        {
            self.ids[side] = id.to_owned();
            self.last = side;
        }
    }

    /// @brief 미정은 별도의 도체를 가리키지 않으므로 양쪽 모두 비워도 중복에 해당하지 않는다.
    pub(super) fn duplicate(&self) -> Option<usize>
    {
        (!self.ids[0].is_empty() && self.ids[0] == self.ids[1]).then_some(self.last)
    }

    /// @brief 편집 단추와 후보 목록의 화면 문구에는 짧은 ID를, 접근성 이름에는 전체 ID를 제공한다.
    fn captions(&self, id: &str, name: &str) -> (String, String)
    {
        if id.is_empty()
        {
            return ("미정".to_owned(), "미정".to_owned());
        }
        let short = id.get(..8).filter(|prefix| !self.shared.contains(*prefix)).unwrap_or(id);
        (format!("{name} · {short}"), format!("{name} · {id}"))
    }

    /// @brief 현재 저장 규칙에서 선택한 대상과 도체 이름을 한 쌍으로 표시한다.
    pub(super) fn endpoint(&self, side: usize, choices: &Value) -> (String, String)
    {
        let id = &self.ids[side];
        let name = rows(&choices["objects"]).iter().find(|row| row["value"] == *id)
            .map_or("이름 없음", |row| text(&row["label"]));
        let (visible, spoken) = self.captions(id, name);
        let title = SIDES[side];
        (format!("{title} · {visible}"), format!("{title} · {spoken}"))
    }

    /// @brief 이미 반대쪽에 지정한 도체와 현재 선택을 색상 없이도 구분할 수 있게 한다.
    pub(super) fn candidate(&self, side: usize, id: &str, name: &str) -> (String, String)
    {
        let (mut visible, mut spoken) = self.captions(id, name);
        if self.ids[side] == id
        {
            visible.push_str(" · 선택됨");
            spoken.push_str(" · 선택됨");
        }
        if self.ids[1 - side] == id
        {
            let other = format!(" · {}와 같음", SIDES[1 - side]);
            visible.push_str(&other);
            spoken.push_str(&other);
        }
        (visible, spoken)
    }
}
