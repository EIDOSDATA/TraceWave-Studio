//! @brief 신규 환경의 입력·검토·확정 상태와 저장 당시 활성 환경, 기존 결과의 개정을 구분해 보여 준다.

use super::draft::{Creation, Origin};
use super::view::area;
use super::{Action, ScenarioEditor, Workspace, label, section_title};
use gpui::{Context, Div, Stateful, Window, div, prelude::*, px, relative, rgb};

impl ScenarioEditor
{
    /// @brief 긴 입력은 세로로 스크롤하고 좁은 창에서도 검토와 취소 명령은 고정한다.
    pub(super) fn create_dialog(&self, draft: &Creation, dialog: Stateful<Div>, window: &Window,
        cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let name = draft.name.note.read(cx).value().to_owned();
        let left = area().child(section_title("설치 후보"));
        let left = if let Some(checked) = &draft.checked
        {
            left.when_some(draft.registered, |panel, id| panel.child(label("scenario-new-id", format!("등록 ID  {id}"))))
                .child(label("scenario-new-proposed", format!("이름  {name}")))
                .child(label("scenario-new-source", checked.source.clone()))
        }
        else
        {
            left.child(div().id("scenario-new-name-row").anchor_scroll(Some(draft.name.anchor.clone()))
                .child(draft.name.note.clone()))
                .child(div().id("scenario-new-reason-row").anchor_scroll(Some(draft.reason.anchor.clone()))
                    .child(draft.reason.note.clone()))
                .child(label("scenario-new-limit", "이름 128자 이내 · 추가 사유 512자 이내".to_owned()))
        };
        let next = match draft.origin
        {
            Origin::List => "저장한 뒤 목록에서 별도로 활성화할 수 있습니다.",
            Origin::Installation => "저장한 뒤 새 후보의 설치 조건을 입력합니다.",
            Origin::Part => "저장한 뒤 외부 물체에서 STEP 원본을 선택합니다.",
        };
        let middle = area().child(section_title("추가 후 상태"))
            .child(label("scenario-new-next", next.to_owned()))
            .child(label("scenario-new-defaults",
                "비활성 후보 · 설치 조건 미정 · 외부 물체 없음".to_owned()))
            .child(label("scenario-new-impact", "기존 환경의 물체나 설치 조건을 복사하지 않습니다.".to_owned()))
            .child(self.details());
        let right = area().child(self.origins());
        let columns = div().w_full().flex().gap_3().items_start();
        let content = if window.viewport_size().width < px(1024.)
        {
            columns.flex_col().child(left.w_full()).child(middle.w_full()).child(right.w_full())
        }
        else
        {
            columns.child(left.w(relative(0.30))).child(middle.flex_1()).child(right.w(relative(0.31)))
        };
        let (status, primary) = match (self.applied, &draft.checked)
        {
            (Some(revision), _) => (format!("작업 개정 {revision} · 미저장 · Ctrl+S 저장"),
                self.button("scenario-save", "시나리오 개정 저장", 21, Action::Save, cx)),
            (None, Some(_)) => ("추가 검토 완료 · 적용 전 · 등록 ID는 적용할 때 정해집니다.".to_owned(),
                self.button("scenario-new-apply", "검토한 후보 추가", 21, Action::Apply, cx)),
            (None, None) => ("이름과 추가 사유를 입력하십시오. 현재 활성 환경은 유지됩니다.".to_owned(),
                self.button("scenario-new-preview", "새 후보 검토", 21, Action::Preview, cx)),
        };
        self.with_status(dialog, content, self.source.active, status)
            .child(div().id(format!("scenario-create-{}", self.selected.request)).w_full().flex().flex_wrap().gap_2()
                .child(primary.track_focus(&self.action_focus).bg(rgb(0xdceaf8)))
                .when(draft.checked.is_some() && self.applied.is_none(), |bar| bar
                    .child(self.button("scenario-new-edit", "입력으로 돌아가기", 22, Action::Edit, cx)))
                .when(self.applied.is_none(), |bar| bar
                    .child(self.button("scenario-close", "추가 취소", 23, Action::Close, cx))))
    }
}
