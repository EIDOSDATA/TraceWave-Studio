//! @brief 원래 부하와 파생 자료, 전력 진단을 같은 고정 개정과 절대 표본 순서로 읽는다.

use super::*;

/// @brief 표본 수가 다른 자료를 단순 병합하여 일부만 정상 결과처럼 보여 주지 않는다.
fn check_pages(load: &Value, result: &Value, diagnostic: &Value, offset: usize) -> Result<()>
{
    let count = number(&result["total"]);
    let size = count.saturating_sub(offset).min(PAGE_SIZE);
    if size == 0 || [load, result, diagnostic].into_iter().any(|page|
    {
        page["offset"] != offset || page["total"] != count
    })
    {
        return Err(Error::Integrity("부하·결합·전력의 표본 범위가 다릅니다."));
    }
    let before = array(&load["samples"]);
    let after = array(&result["samples"]);
    let power = array(&diagnostic["diagnostics"]);
    if [before.len(), after.len(), power.len()] != [size; 3]
    {
        return Err(Error::Integrity("부하·결합·전력의 표시 표본 수가 다릅니다."));
    }
    for index in 0..size
    {
        let frequency = &after[index]["frequency_hz"];
        if before[index]["index"] != offset + index || after[index]["index"] != offset + index
            || !frequency.is_number() || before[index]["frequency_hz"] != *frequency
            || power[index]["frequency_hz"] != *frequency || power[index]["status"] != after[index]["status"]
            || before[index]["z0_ohm"] != after[index]["z0_ohm"]
        {
            return Err(Error::Integrity("결합 표본과 부하 또는 전력 진단의 위치와 조건이 다릅니다."));
        }
    }
    Ok(())
}

impl Stored
{
    /// @brief 목록의 표시 이름으로 추정하지 않고 같은 등록 항목과 원래 부하 해시를 확인한다.
    fn read(matching: &MatchingView, project: &Project, entry: &Value) -> Result<Self>
    {
        if matching.selected.is_null() || entry["circuit_id"] != matching.selected
            || !array(&matching.library["datasets"]).contains(entry)
        {
            return Err(Error::Conflict("선택한 회로의 결합 목록을 새로 조회하십시오."));
        }
        let result = Source::open(project, entry)?;
        let basis = project.desktop_matching_conditions(&result.details["source"], &result.details["pin"])?;
        let original = array(&matching.library["datasets"]).iter()
            .find(|source| source["id"] == entry["inputs"][0])
            .ok_or(Error::Integrity("결합 결과의 원래 부하 참조가 없습니다."))?;
        let load = Source::open(project, original)?;
        if basis["source_hash"] != load.details["pin"]["dataset_sha256"]
            || basis["source_kind"] != load.details["descriptor"]["parameter_kind"]
        {
            return Err(Error::Integrity("고정 부하의 자료 해시 또는 S·Z 종류가 결합 기록과 다릅니다."));
        }
        let diagnostics = diagnostics(project, &result, 0)?;
        check_pages(&load.page, &result.page, &diagnostics, 0)?;
        let mut current = Self { result, load, diagnostics, basis };
        if let Some(prior) = &matching.coupling.stored
        {
            let offset = number(&prior.result.page["offset"]);
            if offset > 0 && prior.result.details["pin"] == current.result.details["pin"]
                && prior.load.details["pin"] == current.load.details["pin"]
            {
                current.page_at(project, offset)?;
            }
        }
        Ok(current)
    }

    /// @brief 세 조회와 대조가 모두 끝나야 한 번에 화면을 넘긴다.
    pub(super) fn page_at(&mut self, project: &Project, offset: usize) -> Result<()>
    {
        let load = samples(project, &self.load.details, offset, PAGE_SIZE)?;
        let result = samples(project, &self.result.details, offset, PAGE_SIZE)?;
        let diagnostics = diagnostics(project, &self.result, offset)?;
        check_pages(&load, &result, &diagnostics, offset)?;
        self.load.page = load;
        self.result.page = result;
        self.diagnostics = diagnostics;
        Ok(())
    }
}

/// @brief 검증에 실패한 항목에는 이전 항목의 곡선과 전력 수지를 남기지 않는다.
pub(in crate::result_view::matching::coupling) fn open_stored(matching: &mut MatchingView, project: &Project, entry: &Value)
{
    match Stored::read(matching, project, entry)
    {
        Ok(stored) =>
        {
            matching.notice = None;
            matching.coupling.stored = Some(stored);
        }
        Err(error) =>
        {
            matching.notice = Some((error.to_string(), true));
            matching.coupling.stored = None;
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 1001번째 표본에서 쪽 내부 순번이나 다른 주파수를 잘못 붙이면 조회를 거부한다.
    #[test]
    fn final_sample_requires_absolute_index_and_frequency()
    {
        let page = json!({"offset":1000, "total":1001, "samples":[{"index":1000,
            "frequency_hz":2e9, "z0_ohm":[[50.0,0.0]], "status":"valid"}]});
        let mut power = json!({"offset":1000, "total":1001, "diagnostics":[{"frequency_hz":2e9,"status":"valid"}]});
        check_pages(&page, &page, &power, 1000).unwrap();
        let mut load = page.clone();
        load["samples"][0]["index"] = json!(0);
        assert!(check_pages(&load, &page, &power, 1000).is_err());
        power["diagnostics"][0]["frequency_hz"] = json!(1e9);
        assert!(check_pages(&page, &page, &power, 1000).is_err());
        power["diagnostics"] = json!([]);
        assert!(check_pages(&page, &page, &power, 1000).is_err());
    }
}
