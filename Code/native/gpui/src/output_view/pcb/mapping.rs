//! @brief 봉인된 원본 층과 제조 Job에서 서로 유일하게 대응하는 Gerber만 찾는다.

#[cfg(test)]
mod tests;

use super::{rows, uuid};
use serde_json::Value;
use uuid::Uuid;
use std::collections::BTreeMap;

/// @brief 한 번만 등장한 키의 위치를 보존한다. 세 번째부터도 중복으로 남긴다.
fn positions<T: Ord>(keys: impl Iterator<Item = Option<T>>) -> BTreeMap<T, Option<usize>>
{
    let mut unique = BTreeMap::new();
    for (index, key) in keys.enumerate()
    {
        if let Some(key) = key
        {
            unique.entry(key).and_modify(|position| *position = None).or_insert(Some(index));
        }
    }
    unique
}

/// @brief 원본 표와 Job의 표시 순서를 각각 보존하고 선택은 층 ID로 연결한다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pair
{
    pub(super) layer: Uuid,
    pub(super) layer_index: usize,
    pub(super) file_index: usize,
    pub(super) path: String,
}

/// @brief 원본 동박은 아래부터 쌓이며 Gerber의 동박 번호는 위부터 센다.
fn copper_matches(number: usize, count: usize, function: &Value) -> bool
{
    let side = if number == 1
    {
        "Top"
    }
    else if number < count
    {
        "Inr"
    }
    else
    {
        "Bot"
    };
    function.as_str() == Some(format!("Copper,L{number},{side}").as_str())
}

/// @brief 선택된 원본의 사용 상태와 파일에 명시된 역할·면·극성을 함께 대조한다.
fn corresponds(row: &Value, number: usize, count: usize, file: &Value) -> bool
{
    if row["selected"] != true
    {
        return false;
    }
    let function = &file["FileFunction"];
    let polarity = &file["FilePolarity"];
    match (row["role"].as_str(), row["state"].as_str())
    {
        (Some("conductor"), Some("explicit_conductor")) =>
        {
            polarity == "Positive" && copper_matches(number, count, function)
        }
        (Some("solder_mask" | "solder_paste"), Some("used")) =>
        {
            let side = match row["side"].as_str()
            {
                Some("top") => "Top",
                Some("bottom") => "Bot",
                _ => return false,
            };
            let (kind, expected) = if row["role"] == "solder_mask"
            {
                ("Soldermask", "Negative")
            }
            else
            {
                ("Paste", "Positive")
            };
            polarity == expected && function.as_str() == Some(format!("{kind},{side}").as_str())
        }
        _ => false,
    }
}

/// @brief 파일 순서로 대응표를 만든다. 이름·순번으로 빠진 층을 보충하거나 중복의 첫 항목을 쓰지 않는다.
pub(super) fn pairs(meta: &Value, files: &[Value]) -> Vec<Pair>
{
    let layers = rows(&meta["layers"]);
    let paths = positions(files.iter().map(|file| file["Path"].as_str()));
    let targets = positions(layers.iter().map(|row| row["target_label"].as_str()));
    let ids = positions(layers.iter().map(|row| uuid(&row["id"])));
    let mut count = 0;
    let mut copper = vec![0; layers.len()];
    for (index, row) in layers.iter().enumerate().rev()
    {
        if row["role"] == "conductor"
        {
            count += 1;
            copper[index] = count;
        }
    }
    files.iter().enumerate().filter_map(|(file_index, file)|
    {
        let path = file["Path"].as_str()?;
        let stem = path.strip_suffix(".gbr")?;
        if stem.trim().is_empty() || stem.eq_ignore_ascii_case("outline") || path.contains(['/', '\\'])
            || paths.get(path) != Some(&Some(file_index))
        {
            return None;
        }
        let layer_index = targets.get(path).copied().flatten()?;
        let row = &layers[layer_index];
        let layer = uuid(&row["id"])?;
        if ids.get(&layer) != Some(&Some(layer_index)) || !corresponds(row, copper[layer_index], count, file)
        {
            return None;
        }
        Some(Pair { layer, layer_index, file_index, path: path.to_owned() })
    }).collect()
}
