//! @brief 원래 연구의 예산을 표시 단위로 읽고 입력 오류가 생긴 칸을 찾아낸다.

use serde_json::{Value, json};
use tracewave_core::Project;

pub(super) const COUNT: usize = 6;
pub(super) const FIELDS: [(&str, &str, &str); COUNT] = [
    ("study-new-name", "새 연구 이름", "name"),
    ("study-new-rounds", "반복 상한 · 1~5회", "max_rounds"),
    ("study-new-rules", "회당 규칙 · 1~16개", "max_rules"),
    ("study-new-memory", "메모리 상한 · MiB", "memory_limit_mib"),
    ("study-new-threshold", "변화 기준 분율", "threshold_fraction"),
    ("study-new-delta", "복소 S11 차이 한도", "max_s11_complex_delta"),
];

#[derive(Debug, PartialEq)]
pub(super) struct Values
{
    pub(super) name: String,
    pub(super) limits: Value,
}

/// @brief 같은 이름의 원본을 덮어쓰는 것으로 오해하지 않도록 새 이름을 제안한다.
pub(super) fn defaults(seed: &Value) -> [String; COUNT]
{
    std::array::from_fn(|index|
    {
        if index == 0
        {
            let name = seed["name"].as_str().unwrap_or("전계 연구").chars().take(115).collect::<String>();
            return format!("{name} · 반복");
        }
        seed["limits"][FIELDS[index].2].to_string()
    })
}

/// @brief 부동소수점 한도에서는 0과 음수, 범위 밖 수와 비유한 값을 거절한다.
fn fraction(text: &str, index: usize) -> Result<f64, (usize, String)>
{
    text.trim().parse::<f64>().ok().filter(|value| *value > 0. && *value <= 2.)
        .ok_or_else(|| (index, format!("{} 값은 0보다 크고 2 이하여야 합니다.", FIELDS[index].1)))
}

/// @brief 소수점이 있는 회차나 메모리를 반올림해 등록하지 않는다.
fn integer(text: &str, index: usize, min: u64, max: u64) -> Result<u64, (usize, String)>
{
    text.trim().parse::<u64>().ok().filter(|value| (min..=max).contains(value))
        .ok_or_else(|| (index, format!("{} 값은 {min}~{max} 사이 정수여야 합니다.",
            FIELDS[index].1.split(" · ").next().unwrap_or("입력"))))
}

impl Values
{
    /// @brief 화면의 필드 순서로 잘못된 입력을 찾은 뒤 코어의 등록 규칙도 함께 확인한다.
    pub(super) fn parse(fields: &[String; COUNT]) -> Result<Self, (usize, String)>
    {
        let name = fields[0].trim();
        if !(1..=120).contains(&name.chars().count())
        {
            return Err((0, "새 연구 이름을 1~120자로 입력하세요. 앞뒤 공백은 제외합니다.".into()));
        }
        let rounds = integer(&fields[1], 1, 1, 5)?;
        let rules = integer(&fields[2], 2, 1, 16)?;
        let memory = integer(&fields[3], 3, 128, 16384)?;
        let threshold = fraction(&fields[4], 4)?;
        let delta = fraction(&fields[5], 5)?;
        let limits = json!({
            "max_rounds":rounds, "max_rules":rules, "memory_limit_mib":memory,
            "threshold_fraction":threshold, "max_s11_complex_delta":delta,
        });
        Project::check_desktop_adaptive_limits(name, &limits).map_err(|error| (0, error.to_string()))?;
        Ok(Self { name: name.to_owned(), limits })
    }
}
