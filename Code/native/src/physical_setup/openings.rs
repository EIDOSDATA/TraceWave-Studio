//! @brief 같은 자리에 남은 원본을 모두 확보한 다음 이동한 개구와 수정할 수량을 구분한다.

use super::{RECTANGLE, change_quantity, display_quantity, missing};
use crate::{Error, Result};
use serde_json::{Map, Value, json};

/// @brief 미정 수량은 편집기의 대시와 대응하고 같은 표시값의 매개변수 연결은 유지한다.
fn unchanged(document: &Value, row: &Value, fields: &[&str]) -> Result<bool>
{
    for (key, value) in RECTANGLE.iter().zip(fields)
    {
        let old = display_quantity(document, &row[*key], key)?;
        if *value != old && !(*value == "-" && old.is_empty())
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// @brief 행 삽입·삭제·재정렬 후에도 그대로 남은 개구의 수량과 출처를 우선 보존한다.
pub(super) fn changed_openings(document: &Value, original: &Value, entered: &str, reason: &str) -> Result<Value>
{
    let mut lines = Vec::new();
    for line in entered.lines().filter(|line| !line.trim().is_empty())
    {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() != 4 || lines.len() >= 8
        {
            return Err(Error::Schema("개구는 최대 여덟 줄이며 줄마다 X Y 폭 길이를 mm로 지정합니다."));
        }
        lines.push(fields);
    }
    let previous = original.as_array().map_or(&[][..], Vec::as_slice);
    let mut sources = vec![None; lines.len()];
    let mut used = vec![false; previous.len()];
    for (index, (fields, row)) in lines.iter().zip(previous).enumerate()
    {
        if unchanged(document, row, fields)?
        {
            sources[index] = Some(index);
            used[index] = true;
        }
    }
    for (index, fields) in lines.iter().enumerate()
    {
        if sources[index].is_some()
        {
            continue;
        }
        for (i, row) in previous.iter().enumerate()
        {
            if !used[i] && unchanged(document, row, fields)?
            {
                sources[index] = Some(i);
                used[i] = true;
                break;
            }
        }
    }
    let mut rectangles = Vec::new();
    for (index, fields) in lines.into_iter().enumerate()
    {
        if let Some(i) = sources[index]
        {
            rectangles.push(previous[i].clone());
            continue;
        }
        let source = previous.get(index).filter(|_| !used[index]);
        let mut rectangle = Map::new();
        for (key, value) in RECTANGLE.iter().zip(fields)
        {
            let old = source.and_then(|row| row.get(*key)).cloned().unwrap_or_else(|| missing(key));
            let changed = if value == "-" && display_quantity(document, &old, key)?.is_empty()
            {
                old
            }
            else
            {
                change_quantity(document, &old, key, value, reason)?
            };
            rectangle.insert((*key).to_owned(), changed);
        }
        rectangles.push(Value::Object(rectangle));
    }
    Ok(json!(rectangles))
}
