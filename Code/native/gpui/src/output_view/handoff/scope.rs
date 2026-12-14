//! @brief 선택한 근거와 실제 포함된 파일을 구별하고 발행 당시의 복원 범위를 표시한다.

use super::*;

#[cfg(test)]
mod tests;

/// @brief 대조한 발행과 같은 ZIP에서 검증한 요약만 한 쌍으로 유지한다.
pub(super) struct Verified
{
    record: Value,
    scope: Value,
}

impl Verified
{
    /// @brief 현재 개정이 아닌 발행 당시 프로젝트와 개정, 읽기 전용이면 봉인 원본까지 일치해야 한다.
    pub(super) fn new(record: Value, scope: Value) -> Result<Self>
    {
        for key in ["profile", "project_id", "revision_id"]
        {
            if !record[key].is_string() || scope[key] != record[key]
            {
                return Err(Error::Integrity("보존 ZIP의 형식, 프로젝트 또는 발행 개정이 다릅니다."));
            }
        }
        if (!record["snapshot_id"].is_string() && !record["snapshot_id"].is_null())
            || record["snapshot_id"] != scope["snapshot_id"] || offset(&scope, "zip_entries") == 0
            || !scope["content_hash"].as_str().is_some_and(digest)
            || (record["snapshot_id"].is_string() && !scope["items"].is_array())
            || (record["snapshot_id"].is_null() && (scope["items"].is_array() || !scope["omitted"].is_array()
                || !scope["saved_revision"].is_string()
                || scope["scope"]["sessions_and_jobs"] != "omitted" || scope["scope"]["execution_on_restore"] != false))
        {
            return Err(Error::Integrity("보존 ZIP의 봉인 원본 또는 복원 범위가 다릅니다."));
        }
        Ok(Self {record, scope})
    }

    /// @brief 이름이 같더라도 출처나 해시가 다른 발행에는 대조 결과를 재사용하지 않는다.
    pub(super) fn matches(&self, item: &Value) -> bool
    {
        &self.record == item
    }

    /// @brief 실제 ZIP 항목 수에는 매니페스트가 포함된다. 개정과 스냅샷 수는 복원 색인에서 읽는다.
    pub(super) fn render(&self) -> Div
    {
        let scope = &self.scope;
        let count = offset(scope, "zip_entries");
        let panel = div().flex().flex_col().gap_1().min_w_0().text_sm();
        if let Some(items) = scope["items"].as_array()
        {
            return panel.child(label("handoff-verified-scope", format!("읽기 전용 · ZIP {count}개 항목 · 편집 복원 불가")))
                .child(label("handoff-verified-copies", coverage(items, items.len())));
        }
        let omitted = rows(&scope["omitted"]);
        let counts = format!("편집 복원용 · ZIP {count}개 항목 · 개정 {}개 · 스냅샷 {}개",
            scope["revision_count"], scope["snapshot_count"]);
        panel.child(label("handoff-verified-scope", counts))
            .child(label("handoff-verified-saved", format!("저장 개정 {}", text_value(&scope["saved_revision"]))))
            .child(label("handoff-verified-limits", format!("제외·누락 {}건 · 세션과 작업 기록 제외 · 자동 실행 없음", omitted.len())))
            .child(omissions(omitted, omitted.len()))
    }
}

/// @brief 공유 확인이 필요한 원문을 선택하면 색과 함께 상태를 문장으로 설명한다.
pub(super) fn sharing(form: &HandoffView) -> String
{
    let subject = match form.kind
    {
        Kind::Archive if !form.include_sources => return "등록 원문 제외 · 설계 이력과 스냅샷 보존".to_owned(),
        Kind::Archive => "등록 원문 포함 요청".to_owned(),
        Kind::Handoff if form.selected.is_empty() => return "고정 설계와 보고서만 전달".to_owned(),
        Kind::Handoff => format!("추가 사본 선택 {}건", form.selected.len()),
    };
    if form.rights
    {
        format!("{subject} · 공유 권한 확인함")
    }
    else
    {
        format!("{subject} · 공유 권한 확인 필요")
    }
}

/// @brief 사본 하나에 여러 파일이 있거나 봉인 원본이 기본 포함되므로 근거별 상태만 집계한다.
pub(super) fn coverage(items: &[Value], total: usize) -> String
{
    let count = |state: &str| items.iter().filter(|item| item["copy_state"] == state).count();
    let selected = items.iter().filter(|item| item["selected_for_copy"] == true).count();
    let prefix = if total > items.len()
    {
        format!("전체 {total}건 중 표시 근거 {}건 기준", items.len())
    }
    else
    {
        format!("근거 {total}건")
    };
    let mut text = format!("{prefix} · 사본 선택 {selected}건 · 원문 포함 {}건(설계 포함)", count("included"));
    for (state, name) in [("registered_reference_only", "참조만"), ("external_storage_reference_only", "외부 참조"),
        ("no_file_record", "파일 기록 없음")]
    {
        let number = count(state);
        if number > 0
        {
            text.push_str(&format!(" · {name} {number}건"));
        }
    }
    text
}

/// @brief 누락 항목의 원래 참조 경로를 보존하고 제외, 미확보, 외부 참조를 구별한다.
fn omission(item: &Value) -> String
{
    let reason = match item["reason"].as_str()
    {
        Some("source_omitted") => "선택에서 제외",
        Some("source_missing") => "등록 원문 없음",
        Some("external_reference") => "외부 저장소 참조",
        _ => "사유 미확인",
    };
    format!("{reason} · {}", text_value(&item["reference"]["uri"]))
}

/// @brief 인계 검토와 보존 ZIP 모두 같은 개수로 제한해 큰 목록도 한 번에 펼치지 않는다.
pub(super) fn omissions(items: &[Value], total: usize) -> Div
{
    let shown = items.len().min(16);
    div().min_w_0().flex().flex_col().gap_1().text_sm()
        .children(items.iter().take(shown).enumerate().map(|(index, item)|
            label(format!("handoff-omitted-{index}"), omission(item))))
        .when(total > shown, |panel| panel.child(label("handoff-omitted-partial",
            format!("제외·누락 사유는 전체 {total}건 중 처음 {shown}건만 표시합니다."))))
}
