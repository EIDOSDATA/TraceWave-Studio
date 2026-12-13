//! @brief 두 개정의 실제 시각과 작업, 설계 차이를 읽기 전용 비교표로 표시한다.

use super::*;
use gpui::Stateful;

const EDGE: u32 = 0xd5deea;

/// @brief 미저장 개정의 유무와 검증 성공 여부를 원본 열기 및 사본 생성 권한과 분리한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice
{
    Inspect,
    Original,
    SavedOnly,
    Both,
}

impl Choice
{
    /// @brief 작업 종료 상태를 확인하지 못했을 때는 어느 쪽도 열거나 복제하지 않는다.
    pub(super) fn resolve(ready: bool, present: bool, verified: bool) -> Self
    {
        match (ready, present, verified)
        {
            (false, _, _) => Self::Inspect,
            (true, false, false) => Self::Original,
            (true, true, false) => Self::SavedOnly,
            (true, true, true) => Self::Both,
            _ => Self::Inspect,
        }
    }

    pub(super) fn from_report(report: &DesktopRecoveryPreview) -> Self
    {
        Self::resolve(
            report.work.as_ref().is_ok_and(|work| !work.has_unfinished_work()),
            !matches!(report.candidate, DesktopRecoveryCandidate::Absent),
            matches!(report.candidate, DesktopRecoveryCandidate::Verified { .. }),
        )
    }
}

/// @brief 좌표만 축별로 같은 행에 맞춘다. 숫자는 반올림하지 않고 접근성 이름도 원문을 유지한다.
fn coordinate_lines(value: &str) -> Option<String>
{
    let tuple = value.strip_prefix('(')?.strip_suffix(')')?;
    let mut coordinates = tuple.split(", ");
    let x = coordinates.next()?;
    let y = coordinates.next()?;
    match (coordinates.next(), coordinates.next())
    {
        (None, None) => Some(format!("X  {x}\nY  {y}")),
        (Some(z), None) => Some(format!("X  {x}\nY  {y}\nZ  {z}")),
        _ => None,
    }
}

/// @brief 각 열은 원래 문자열을 읽고 좁은 창에서는 문맥 이름을 유지한 채 줄을 바꾼다.
fn line(id: &str, index: usize, field: &str, saved: &str, candidate: &str) -> Stateful<Div>
{
    let heading = index == 0;
    let position = id.starts_with("recovery-change-")
        && matches!(field.rsplit(" · ").next(), Some("시작점" | "끝점" | "중심"));
    let title = if heading
    {
        "항목, 정상 저장본, 복구 후보".to_owned()
    }
    else
    {
        format!("{field} · 정상 저장본 {saved} · 복구 후보 {candidate}")
    };
    let color = if heading { 0xf1f5fa } else if index % 2 == 0 { 0xf8fafd } else { 0xffffff };
    div().id(id.to_owned()).accessibility_id(id.to_owned()).role(Role::Row)
        .aria_row_index(index).aria_label(title).min_w_0().w_full().flex().flex_wrap().flex_none()
        .border_b_1().border_color(rgb(EDGE)).bg(rgb(color))
        .children([field, saved, candidate].into_iter().enumerate().map(|(column, value)|
        {
            let cell = format!("{id}-{column}");
            let content = if position && column > 0
            {
                coordinate_lines(value).unwrap_or_else(|| value.to_owned())
            }
            else
            {
                value.to_owned()
            };
            div().id(cell.clone()).accessibility_id(cell)
                .role(if heading { Role::ColumnHeader } else { Role::Cell })
                .aria_column_index(column).aria_label(value.to_owned()).px_2().py_1()
                .when(column == 0, |cell| cell.w(px(150.)))
                .when(column > 0, |cell| cell.flex_1().min_w(px(138.)))
                .child(content)
        }))
}

/// @brief 검증하지 못한 후보의 내용 대신 식별자와 오류를 보존하고, 없는 후보를 정상으로 표시하지 않는다.
pub(super) fn render(path: &std::path::Path, report: &DesktopRecoveryPreview) -> Div
{
    let saved = &report.saved;
    let mut body = div().w_full().flex().flex_col().gap_2().min_w_0()
        .child(label("recovery-project", saved.name.clone()))
        .child(label("recovery-path", display_path(path)));
    let (revision, time, name, changes) = match &report.candidate
    {
        DesktopRecoveryCandidate::Absent =>
        {
            body = body.child(status("등록된 미저장 개정이 없습니다."));
            ("없음".to_owned(), "기록 없음", "해당 없음", &[][..])
        }
        DesktopRecoveryCandidate::Unreadable { id, error } =>
        {
            body = body.child(alert("recovery-candidate-error", error.clone()));
            (id.to_string(), "확인 실패", "확인 실패", &[][..])
        }
        DesktopRecoveryCandidate::Verified { revision, changes, count } =>
        {
            let summary = if *count > changes.len()
            {
                format!("차이 {count}건 · 앞 {}건 표시", changes.len())
            }
            else
            {
                format!("차이 {count}건")
            };
            body = body.child(status(&summary));
            (revision.id.to_string(), revision.modified_at.as_deref().unwrap_or("기록 없음"),
                revision.name.as_str(), changes.as_slice())
        }
    };
    let (left, right) = match &report.work
    {
        Ok(work) =>
        {
            body = body.child(label("recovery-work-source", format!("작업 기록 조회 · {} · 로컬 프로젝트", work.observed_at)));
            if work.has_unfinished_work()
            {
                body = body.child(alert("recovery-work-unfinished", format!(
                    "종료 상태 확인 필요 · 작업 {}건 · 격자 연구 {}건 · 설계 탐색 {}건. 종료 후 다시 읽으십시오.",
                    work.unfinished_jobs, work.unfinished_studies, work.unfinished_sweeps)));
            }
            let right = if matches!(report.candidate, DesktopRecoveryCandidate::Absent)
            {
                "해당 없음".to_owned()
            }
            else
            {
                recorded_job(work.candidate_job.as_ref())
            };
            (recorded_job(work.saved_job.as_ref()), right)
        }
        Err(error) =>
        {
            body = body.child(alert("recovery-work-error", format!("작업 기록을 확인할 수 없습니다. {error}")));
            ("확인 실패".to_owned(), "확인 실패".to_owned())
        }
    };
    let table = div().id("recovery-comparison").accessibility_id("recovery-comparison").role(Role::Table)
        .aria_label("정상 저장본과 복구 후보 비교").aria_column_count(3).aria_row_count(5 + changes.len())
        .min_w_0().flex().flex_col().border_1().border_color(rgb(EDGE))
        .child(line("recovery-columns", 0, "항목", "정상 저장본", "복구 후보"))
        .child(line("recovery-times", 1, "개정 시각", saved.modified_at.as_deref().unwrap_or("기록 없음"), time))
        .child(line("recovery-revisions", 2, "입력 개정", &saved.id.to_string(), &revision))
        .child(line("recovery-names", 3, "프로젝트 이름", &saved.name, name))
        .child(line("recovery-work", 4, "개정의 작업 기록", &left, &right))
        .children(changes.iter().enumerate().map(|(index, row)|
        {
            line(&format!("recovery-change-{index}"), 5 + index, &row.field, &row.saved, &row.candidate)
        }));
    body.child(table)
        .when(matches!(report.candidate, DesktopRecoveryCandidate::Verified { .. }), |panel|
        {
            panel.child(label("recovery-copy-location",
                "선택한 상위 폴더에 원본과 같은 이름으로 사본을 만듭니다. 정상 저장본 사본의 실행 취소와 다시 실행은 새로 시작합니다.".to_owned()))
        })
        .when(matches!(report.candidate, DesktopRecoveryCandidate::Unreadable { .. }), |panel|
        {
            panel.child(label("recovery-quarantine-description",
                "정상 저장본 사본에 손상 개정 기록을 따로 보존합니다. 실행 취소와 다시 실행은 새로 시작합니다.".to_owned()))
        })
}

#[cfg(test)]
mod tests
{
    use super::coordinate_lines;

    /// @brief 근소한 좌표 차이와 단위를 보존하고 원문이나 불완전한 튜플은 변환하지 않는다.
    #[test]
    fn coordinate_precision_is_not_changed()
    {
        assert_eq!(coordinate_lines("(10.000000000000002 mm, 3.0 mm)").as_deref(),
            Some("X  10.000000000000002 mm\nY  3.0 mm"));
        assert_eq!(coordinate_lines("(1 mm, 2 mm, -3 mm)").as_deref(), Some("X  1 mm\nY  2 mm\nZ  -3 mm"));
        assert!(coordinate_lines("확인 실패").is_none());
        assert!(coordinate_lines("(1, 2, 3, 4)").is_none());
    }
}
