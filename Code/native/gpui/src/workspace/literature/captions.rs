//! @brief 내장 카드의 표제와 고정 설명에만 화면 문구를 적용한다. 출처 식별자와 요청은 원문을 유지한다.

use super::string;
use serde_json::Value;

/// @brief 표시용 카드 이름을 바꾸어도 검색용 원문과 문헌 식별자는 바꾸지 않는다.
pub(super) fn title(card: &Value) -> &str
{
    card_title(string(&card["name"]))
}

/// @brief 채택 기록에 보존된 카드 이름과 후보 목록에 같은 제목을 적용한다.
pub(in crate::workspace) fn card_title(name: &str) -> &str
{
    match name
    {
        "G031 / PCA20006 원호와 stub (부분 기하)" => "G031 · PCA20006 원호와 stub (부분 기하)",
        "G001 / nWP008 모노폴 초기 형상" => "G001 · nWP008 모노폴 초기 형상",
        "G008 / AN1088 IFA 62 mil (부분 기하)" => "G008 · AN1088 IFA 62 mil (부분 기하)",
        "G009 / AN1088 IFA 0.8 mm (부분 기하)" => "G009 · AN1088 IFA 0.8 mm (부분 기하)",
        original => original,
    }
}

/// @brief 사용자가 원문 일부의 형상과 전체 보드 검증을 구별할 수 있게 한다.
pub(super) fn scope(card: &Value) -> &str
{
    card_scope(string(&card["source"]["scope"]))
}

/// @brief 채택 후에도 문헌 근거의 범위와 확인 한계를 같은 문구로 표시한다.
pub(in crate::workspace) fn card_scope(scope: &str) -> &str
{
    match scope
    {
        "원문 일부의 초기 형상/치수 근거; 원본 전체와 RF 성능의 재현 주장이 아님" =>
            "원문의 일부 형상과 치수를 사용합니다. 전체 보드와 RF 성능은 별도로 검증해야 합니다.",
        "원문 치수의 원호/stub 부분 기하; 원문 성능이나 전체 PCB 재현 주장이 아님" =>
            "원문 치수로 원호와 스텁을 그립니다. 전체 PCB와 성능은 별도로 검증해야 합니다.",
        original => original,
    }
}

/// @brief 확인한 두 발행본의 위치만 번역하고 경로나 URL은 손대지 않는다.
pub(in crate::workspace) fn locator(original: &str) -> &str
{
    match original
    {
        "January 2005 / sections 2-4 and Figure 1" => "2005년 1월 · 2~4절과 그림 1",
        "Rev.0.1 / Figure 2.1,2.2 / section 3.1" => "개정 0.1 · 그림 2.1과 2.2 · 3.1절",
        _ => original,
    }
}

/// @brief 문헌 상세의 고정 설명만 바꾼다. 파일 경로, URL, 규격 번호와 사용자 문구는 보존한다.
fn reference_note(original: &str) -> &str
{
    match original
    {
        "nWP008 January 2005 / p.1-3 / G001" => "nWP008 · 2005년 1월 · 1~3쪽 · G001",
        "AN1088 Rev.0.1 / p.3-5 / G008" => "AN1088 · 개정 0.1 · 3~5쪽 · G008",
        "AN1088 Rev.0.1 / p.3-5 / G009" => "AN1088 · 개정 0.1 · 3~5쪽 · G009",
        "PCA20006 / PCB400059 rev 1.0.0 / G031" => "PCA20006 · PCB400059 개정 1.0.0 · G031",
        "배치 X/Y는 사용자가 명시; 기존 보드/물성/포트는 변경하지 않음" =>
            "배치 좌표 X와 Y를 직접 지정합니다. 기존 기판·물성·포트는 유지합니다.",
        "모노폴의 배치 기준은 아래 단면 중심, IFA는 단락 왼쪽/원문 접지 경계의 교점" =>
            "모노폴은 아래 단면의 중심, IFA는 단락 왼쪽 변과 원문 접지 경계의 교점을 기준으로 배치합니다.",
        "사용자가 기존 보드/도체층과 배치 이동 X/Y를 지정; 보드/적층은 생성하거나 변경하지 않음" =>
            "기존 기판과 도체층, X와 Y 이동량을 직접 지정합니다. 기판과 적층은 새로 만들거나 변경하지 않습니다.",
        "Gerber에는 net 이름이 없어 원호/stub용 새 편집 net만 생성; 원본 전체 netlist 복원 아님" =>
            "Gerber에 네트 이름이 없어 원호와 스텁을 편집할 네트만 만듭니다. 원본 전체 네트리스트는 복원하지 않습니다.",
        "제작, 측정, 정합 및 전력/손실 정확도는 미검증" =>
            "제작·측정·정합과 전력 및 손실의 정확도는 검증하지 않았습니다.",
        "원본 전체 보드/접지/적층과 도체 아래 전층 keepout" =>
            "원본 기판 전체와 접지·적층, 도체 아래 모든 층의 배치 금지 영역",
        "급전 전송선/정합 회로/포트/실장/외함" => "급전 전송선·정합 회로·포트·실장·외함",
        "접지 경계 아래의 단락 패드/비아 및 급전 taper와 microstrip" =>
            "접지 경계 아래의 단락 패드와 비아, 급전 테이퍼와 마이크로스트립",
        "실제 납품 Dk/Df/동박/마스크와 제작/측정 조건" =>
            "납품한 기판의 실제 Dk·Df·동박·마스크와 제작 및 측정 조건",
        "탭/커넥터를 포함한 전체 보드 외곽" => "탭과 커넥터를 포함한 전체 기판 외곽",
        "전체 구리/접지/net/비아/패드 및 전층 keepout" =>
            "전체 구리·접지·네트·비아·패드와 모든 층의 배치 금지 영역",
        "L1/C4/BAL-NRF02D3 정합 회로와 부품 실장" => "L1·C4·BAL-NRF02D3 정합 회로와 부품 실장",
        "배터리/외함/급전 기준면/측정 환경" => "배터리·외함·급전 기준면·측정 환경",
        "보드 등급/Dk/Df/두께와 동박/마스크 적층" => "기판 등급·Dk·Df·두께와 동박 및 마스크 적층",
        "실제 제작/납품 물성과 측정 조건" => "실제 제작·납품 물성과 측정 조건",
        _ => crate::core_display::message(original),
    }
}

/// @brief 내장 설명과 조건의 나열 기호만 번역한다. 산식, 실제 출처와 사용자 가정에는 적용하지 않는다.
pub(super) fn note(original: &str) -> &str
{
    match original
    {
        "이상적 자유공간 1/4 파장 기준" => "이상적 자유공간 ¼파장 기준",
        "nWP008 작은 접지 / 가장자리 / 조정 여유 30%" => "nWP008 작은 접지 · 가장자리 · 조정 여유 30%",
        "nWP008 충분한 접지 / 조정 여유 20%" => "nWP008 충분한 접지 · 조정 여유 20%",
        "부분 기하 생성 / 초기 추정 미수행 / 해석 미수행 / 수렴 미확립 / 실측 미검증" =>
            "부분 기하 생성 · 초기 추정 미수행 · 해석 미수행 · 수렴 미확립 · 실측 미검증",
        "부분 기하/초기 추정과 해석/수렴/실측/제조 검증을 구분" =>
            "부분 형상과 초기 추정은 해석·수렴·실측·제조 검증과 구분합니다.",
        "새 포트/접지/비아를 임의 생성하지 않으며 기존 직접 편집으로 이어감" =>
            "새 포트·접지·비아는 필요할 때 직접 추가합니다.",
        "약 19.999016 mm body reference는 탭/커넥터를 포함한 전체 외곽이 아님" =>
            "약 19.999016 mm는 탭과 커넥터를 제외한 본체 기준입니다.",
        "유한 PCB/유전체/급전/외함 효과를 계산하지 않음" => "유한 PCB·유전체·급전·외함 효과는 계산하지 않습니다.",
        "인접 구리의 반지름으로 전역 접지/최소 간격을 추정하지 않음" =>
            "인접 구리의 반지름으로 전체 접지와 최소 간격을 추정하지 않습니다.",
        "포트, 정합 회로, 물성, 제작/측정 조건을 자동 입력하지 않음" =>
            "포트·정합 회로·물성·제작 및 측정 조건은 자동 입력하지 않습니다.",
        "현재 PCB/실제 물성과 접지 조건은 이 가정으로 확인된 것이 아님; 조립 상태에서 재튜닝 필요" =>
            "기판의 실제 물성과 접지 조건을 따로 확인하고 조립 상태에서 다시 조정하세요.",
        "Figure 2.2(b)는 0.8 mm와 0.034 inch(0.8636 mm)를 함께 표기; 실제 두께를 임의 선택/평균하지 않음" =>
            "그림 2.2(b)에 0.8 mm와 0.034 inch(0.8636 mm)가 함께 표기되어 있습니다. 두께를 임의로 선택하거나 평균하지 않습니다.",
        "RF 성능 합성/검증 및 전층 제조 DRC 미지원" => "RF 성능 합성과 검증, 전체 층의 제조 규칙 검사는 지원하지 않습니다.",
        "포트 미정의 geometry-only 후보입니다. 저항과 급전 조건을 자동 생성하지 않습니다." =>
            "포트가 없는 형상 후보입니다. 저항과 급전 조건은 직접 지정하세요.",
        _ => reference_note(original),
    }
}

/// @brief 코어가 만든 생성 요약의 항목 구분과 내부 치수 키만 읽기 좋게 바꾼다.
pub(super) fn generation(card: &Value, summary: &str) -> String
{
    if !summary.ends_with(" / 해석 미수행 / 수렴 미확립 / 실측 미검증 / 제조 미검증")
    {
        return summary.to_owned();
    }
    summary.split(" / ").map(|part|
    {
        for kind in ["원문 치수 수정", "추가 수정"]
        {
            if let Some(keys) = part.strip_prefix(&format!("{kind}: "))
            {
                let names = keys.split(", ").map(|key|
                {
                    super::rows(&card["input_fields"]).iter().find(|field| field["key"] == key)
                        .and_then(|field| field["label"].as_str()).unwrap_or(key)
                }).collect::<Vec<_>>();
                return format!("{kind}({})", names.join(", "));
            }
        }
        part.to_owned()
    }).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 여섯 카드에서 구분용 빗금만 없애고 문헌 번호, 경로, URL과 사용자 값은 그대로 둔다.
    #[test]
    fn references_keep_identifiers_and_separate_display_items()
    {
        let cards: Vec<Value> = serde_json::from_str(include_str!("../../../../src/project/template/cards.json")).unwrap();
        assert_eq!(cards.len(), 6);
        for card in &cards
        {
            let evidence = &card["evidence"];
            for items in [&card["source"]["references"], &card["assumptions"], &card["limitations"],
                &evidence["omitted"], &evidence["unknown"]]
            {
                for text in super::super::rows(items).iter().filter_map(Value::as_str)
                {
                    if text.starts_with("https://") || text.starts_with("RFAD-D0-3.4/")
                    {
                        assert_eq!(note(text), text);
                    }
                    else
                    {
                        assert!(!note(text).contains('/'), "{text}");
                    }
                }
            }
        }
        assert_eq!(note("AN1088 Rev.0.1 / p.3-5 / G009"), "AN1088 · 개정 0.1 · 3~5쪽 · G009");
        for raw in ["refs/a/b.pdf", "사용자 가정 X/Y", "입력 1/4", "AN1088 Rev.0.1 / p.3-5 / 사용자"]
        {
            assert_eq!(note(raw), raw);
        }
    }

    /// @brief 표시명으로 검색해도 원문명과 출처의 경로, 해시 대조용 원문은 보존한다.
    #[test]
    fn literature_labels_do_not_change_original_text()
    {
        let cards: Vec<Value> = serde_json::from_str(include_str!("../../../../src/project/template/cards.json")).unwrap();
        let card = &cards[3];
        assert_eq!(title(card), "G001 · nWP008 모노폴 초기 형상");
        assert_eq!(card["name"], "G001 / nWP008 모노폴 초기 형상");
        assert_eq!(card_title("G031 / PCA20006 원호와 stub (부분 기하)"), "G031 · PCA20006 원호와 stub (부분 기하)");
        assert_eq!(card_title("도체 / 사용자 이름"), "도체 / 사용자 이름");
        assert_eq!(card_scope("사용자 / 근거"), "사용자 / 근거");
        assert_eq!(locator("refs/a/b.pdf"), "refs/a/b.pdf");
        assert_eq!(generation(card, "안테나 A / B"), "안테나 A / B");
        let summary = "부분 기하 생성 / 원문 치수 수정: length / 초기 추정 미수행 / 해석 미수행 / 수렴 미확립 / 실측 미검증 / 제조 미검증";
        let result = generation(card, summary);
        assert!(result.contains("원문 치수 수정(도체 전체 길이)"));
        assert!(!result.contains('/'));
    }
}
