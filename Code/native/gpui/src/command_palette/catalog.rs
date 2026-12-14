//! @brief 사용자가 입력한 제목·영역·별칭·현재 단축키를 같은 명령 목록과 대조한다.

use super::Command;
use tracewave_core::DesktopShortcuts;

/// @brief 검색어가 바뀌어도 실행과 초점은 행 번호 대신 같은 명령을 사용한다.
pub(super) struct Item
{
    pub(super) command: Command,
    pub(super) id: &'static str,
    pub(super) title: &'static str,
    pub(super) area: &'static str,
    aliases: &'static str,
}

pub(super) const ITEMS: [Item; 17] = [
    Item { command: Command::Arc, id: "command-arc", title: "원호 만들기", area: "도형 그리기", aliases: "설계 arc 곡선 생성 원호생성" },
    Item { command: Command::Line, id: "command-line", title: "선 만들기", area: "도형 그리기", aliases: "설계 line 선분 직선 생성" },
    Item { command: Command::Endpoints, id: "command-endpoints", title: "선택 도형의 끝점 찾기", area: "도형 편집", aliases: "설계 endpoint 선 원호 손잡이 원호끝점" },
    Item { command: Command::Rename, id: "command-rename", title: "선택 도체 이름 바꾸기", area: "객체 선택", aliases: "설계 rename 원호 표시 이름 변경 이름변경 이름바꾸기" },
    Item { command: Command::Properties, id: "command-properties", title: "선택 도형 속성 편집", area: "도형 속성", aliases: "설계 properties 선폭 좌표" },
    Item
    {
        command: Command::Stack,
        id: "command-stack",
        title: "기본 적층",
        area: "기판 설정",
        aliases: "설계 stack stackup 스택업 기판 단면 명목 두께 기판두께 명목두께 명목총두께 적층단면 층구성",
    },
    Item
    {
        command: Command::Surface,
        id: "command-surface",
        title: "표면층과 개구",
        area: "기판 설정",
        aliases: "설계 surface opening mask coverlay 표면층 개구 피복",
    },
    Item
    {
        command: Command::Scenario,
        id: "command-scenario",
        title: "활성 시나리오",
        area: "기판 설정",
        aliases: "설계 scenario 활성 시나리오 전환",
    },
    Item
    {
        command: Command::Installation,
        id: "command-installation",
        title: "설치 조건",
        area: "기판 설정",
        aliases: "설계 installation mounting 설치 조건 온도 습도 방향",
    },
    Item
    {
        command: Command::Part,
        id: "command-part",
        title: "외부 물체",
        area: "기판 설정",
        aliases: "설계 part step 외부 물체 이동 회전",
    },
    Item { command: Command::Design, id: "command-design", title: "2D 설계 열기", area: "설계", aliases: "board 설계 기판" },
    Item { command: Command::Review, id: "command-review", title: "해석 실행 전 검토", area: "해석", aliases: "원호 solver 메시 자원 입력 검사" },
    Item { command: Command::Results, id: "command-results", title: "저장한 결과 보기", area: "결과", aliases: "results s11 과거" },
    Item { command: Command::Jobs, id: "command-jobs", title: "작업과 진행 상태 보기", area: "작업", aliases: "jobs 실행 취소 이력" },
    Item
    {
        command: Command::Receipts,
        id: "command-receipts",
        title: "요청 영수증 조회",
        area: "작업",
        aliases: "명령 편집 발행 접수 확인 변경결과 응답유실 요청키 취소응답 후보채택 측정첨부 격자연구 전계적응연구 설계스윕 연구제어 pcb전송 기판전송 원문반입 조각접수 rf검증캠페인 rf판정 보고서조회 사본 receipt uuid requestkey",
    },
    Item { command: Command::Preferences, id: "command-preferences", title: "화면과 키보드 환경설정", area: "환경설정", aliases: "preferences 글자 배율" },
    Item { command: Command::Environment, id: "command-environment", title: "작업자 연결 진단", area: "환경 진단", aliases: "environment occt openems csxcad 환경진단 작업자경로" },
];

/// @brief 한글의 띄어쓰기 차이와 stack-up처럼 하이픈이 들어간 검색을 허용한다.
fn compact(text: &str) -> String
{
    text.chars().filter(|ch| !ch.is_whitespace() && !matches!(*ch, '-' | '_')).collect::<String>().to_lowercase()
}

/// @brief 여러 검색어는 모두 일치해야 하며 명칭과 별칭을 붙여서 새 단어를 만들지 않는다.
pub(super) fn matches(query: &str, shortcuts: DesktopShortcuts) -> Vec<&'static Item>
{
    let terms = query.split_whitespace().map(compact).collect::<Vec<_>>();
    if terms.iter().any(String::is_empty)
    {
        return Vec::new();
    }
    let rename = crate::preferences::ShortcutCommand::Rename.shortcut(shortcuts).to_lowercase();
    ITEMS.iter().filter(|item|
    {
        let title = compact(item.title);
        let area = compact(item.area);
        terms.iter().all(|term| title.contains(term.as_str()) || area.contains(term.as_str())
            || item.aliases.contains(term.as_str())
            || (item.command == Command::Rename && &rename == term))
    }).collect()
}
