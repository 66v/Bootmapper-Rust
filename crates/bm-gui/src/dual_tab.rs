//! 듀얼 액션 탭. 키 하나에 "누르고 있을 때"와 "짧게 눌렀을 때"의 동작을 따로 준다.
//!
//! 24쌍이 있다. 키맵에서 `Dual Act1`–`Dual Act24` 를 넣은 칸이 그 쌍을 쓴다. 두 값 가운데
//! 하나라도 비어 있으면 펌웨어는 그 쌍을 쓰지 않는다.

use bm_core::keys;
use bm_core::layout::{BoardLayout, DUAL_ACTION_COUNT};
use bm_core::savefile::{self, Region, DUAL_ACTION_FILE_SIZE};
use eframe::egui;

use crate::buffer::Edited;
use crate::common::{self, flash_warning, Notes};
use crate::i18n::{pick, tr};
use crate::picker;
use crate::worker::{Job, Loaded};

/// 오른쪽 키 목록의 너비. 키맵 탭과 같다.
const PICKER_WIDTH: f32 = 330.0;
/// 표의 키 칸 크기.
const KEY_CELL_SIZE: egui::Vec2 = egui::vec2(150.0, 22.0);

/// FN, FN2, FN3. 누르고 있을 때의 동작으로 쓰면 펌웨어가 레이어를 바꾼다.
const FN_KEYS: [u8; 3] = [254, 248, 246];

/// 쌍의 두 값 가운데 어느 쪽인지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// 누르고 있거나 다른 키와 함께 눌렀을 때. 쌍의 첫 바이트.
    Hold,
    /// 짧게 눌렀다 뗐을 때. 쌍의 둘째 바이트.
    Tap,
}

impl Side {
    fn offset(self) -> usize {
        match self {
            Side::Hold => 0,
            Side::Tap => 1,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Side::Hold => pick("누르고 있으면", "When held", "長押しで"),
            Side::Tap => pick("짧게 누르면", "When tapped", "短押しで"),
        }
    }
}

/// 누르고 있을 때의 동작으로 쓸 수 있는 키인가.
///
/// 펌웨어는 이 키를 보통 키를 누른 것처럼 보고서에 넣고 뗄 때 뺀다(`keyscan.c` 의
/// `sendKeyCodeWhenChange`). 그래서 매크로로 보낼 수 있는 키(일반·조합·멀티미디어·확장 키)는
/// 모두 된다. FN 계열은 펌웨어가 따로 찾아 레이어를 바꾼다(`keymatrix.c`). LED·잠금·매크로·
/// 듀얼 액션 같은 기능 키는 그 기능을 거치지 않아 동작하지 않으므로 뺀다.
///
/// 예전 클라이언트는 FN 세 개와 조합 키 여덟 개만 골랐다. 펌웨어의 제약이 아니었다.
fn is_hold_key(index: u8) -> bool {
    keys::is_macro_key(index) || FN_KEYS.contains(&index)
}

/// 짧게 눌렀을 때의 동작으로 쓸 수 있는 키인가.
///
/// 펌웨어는 이 키를 매크로와 같은 길로 눌렀다 뗀다(`dualaction.c` 의 `applyDualActionUp`).
/// 그래서 매크로로 보낼 수 있는 키가 모두 된다. 조합 키도 눌렀다 뗄 수 있다.
fn is_tap_key(index: u8) -> bool {
    keys::is_macro_key(index)
}

#[derive(Default)]
pub struct DualTab {
    layout: Option<BoardLayout>,
    /// 듀얼 액션 영역 128바이트. 앞 48바이트가 24쌍이다.
    buffer: Edited,
    /// 고른 칸. (쌍 번호, 어느 쪽)
    selected: Option<(usize, Side)>,
    filter: String,
    confirming: bool,
}

/// 비어 있는 값인가. 펌웨어는 0 과 255 를 모두 "없음"으로 본다.
fn is_empty(value: u8) -> bool {
    value == 0 || value == 0xFF
}

fn key_text(value: u8) -> String {
    if is_empty(value) {
        tr!("없음", "None", "なし")
    } else {
        keys::label(value)
    }
}


impl DualTab {
    pub fn set_device(&mut self, layout: Option<BoardLayout>, table: Option<Vec<u8>>) {
        self.layout = layout;
        self.buffer.set_device(table.unwrap_or_default());
    }

    pub fn has_edits(&self) -> bool {
        self.buffer.has_edits()
    }

    /// 바뀐 쌍의 수. ("모두 올리기" 확인 창에 쓴다)
    pub fn changed_pairs(&self) -> usize {
        self.buffer.changed_chunks(2).len()
    }

    /// 올릴 내용. (`upload_job` 과 같다)
    pub fn upload_data(&self) -> Vec<u8> {
        self.pairs().to_vec()
    }

    /// 파일에 들어가는 48바이트.
    fn pairs(&self) -> &[u8] {
        &self.buffer.edited[..DUAL_ACTION_FILE_SIZE]
    }

    /// 개발용. 쌍 하나에 값을 넣는다. (`screenshot` 모듈 참고)
    pub fn demo_edit(&mut self, pair: usize, compound: u8, alone: u8) {
        if pair < DUAL_ACTION_COUNT && self.buffer.edited.len() >= DUAL_ACTION_FILE_SIZE {
            self.buffer.edited[pair * 2] = compound;
            self.buffer.edited[pair * 2 + 1] = alone;
            self.selected = Some((pair, Side::Hold));
        }
    }

    /// 쌍 하나를 키보드에 있는 값으로 되돌린다. 다른 쌍은 그대로 둔다.
    fn revert_pair(&mut self, pair: usize) {
        let range = pair * 2..pair * 2 + 2;
        if range.end <= self.buffer.edited.len() && range.end <= self.buffer.device.len() {
            let on_keyboard = self.buffer.device[range.clone()].to_vec();
            self.buffer.edited[range].copy_from_slice(&on_keyboard);
        }
    }

    /// 24쌍의 표. 키 칸을 누르면 고르고, 고른 칸을 다시 누르면 고르기를 푼다.
    fn table(&mut self, ui: &mut egui::Ui) {
        let changed_color = ui.visuals().warn_fg_color;
        let changed_fill = changed_color.gamma_multiply(0.35);
        let selected_stroke = egui::Stroke::new(2.5, ui.visuals().selection.stroke.color);
        let mut clicked = None;
        let mut reverted = None;
        egui::ScrollArea::vertical().id_salt("dual-pairs").auto_shrink(false).show(ui, |ui| {
            egui::Grid::new("dual-action").num_columns(4).spacing([16.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.weak(Side::Hold.title());
                ui.weak(Side::Tap.title());
                ui.label("");
                ui.end_row();

                for pair in 0..DUAL_ACTION_COUNT {
                    let at = pair * 2;
                    let is_changed = self.buffer.edited[at..at + 2] != self.buffer.device[at..at + 2];
                    let title = format!("Dual Act{}", pair + 1);
                    if is_changed {
                        ui.colored_label(changed_color, title);
                    } else {
                        ui.label(title);
                    }

                    for side in [Side::Hold, Side::Tap] {
                        let value = self.buffer.edited[at + side.offset()];
                        let is_selected = self.selected == Some((pair, side));
                        let mut button = egui::Button::new(key_text(value)).truncate().selected(is_selected);
                        if value != self.buffer.device[at + side.offset()] {
                            button = button.fill(changed_fill);
                        }
                        if is_selected {
                            button = button.stroke(selected_stroke);
                        }
                        let response = ui.add_sized(KEY_CELL_SIZE, button).on_hover_text(key_text(value));
                        if response.clicked() {
                            clicked = Some((pair, side));
                        }
                    }

                    let (hold, tap) = (self.buffer.edited[at], self.buffer.edited[at + 1]);
                    ui.horizontal(|ui| {
                        match (is_empty(hold), is_empty(tap)) {
                            (true, true) => ui.weak(tr!("비어 있음", "Empty", "空き")),
                            (false, false) => ui.label(tr!("씀", "In use", "使用中")),
                            _ => ui.colored_label(
                                changed_color,
                                tr!(
                                    "한쪽만 있어서 동작하지 않습니다",
                                    "Only one side is set, so it does nothing",
                                    "片方だけなので動作しません"
                                ),
                            ),
                        };
                        // 되돌리기 단추는 고치지 않은 쌍에도 보이지 않게 자리를 잡아 둔다. 열 너비가 바뀌지 않는다.
                        let revert = egui::Button::new(tr!("이 쌍 되돌리기", "Revert this pair", "このペアを戻す")).small();
                        if ui.add_visible(is_changed, revert).clicked() {
                            reverted = Some(pair);
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if let Some(cell) = clicked {
            self.selected = if self.selected == Some(cell) { None } else { Some(cell) };
        }
        if let Some(pair) = reverted {
            self.revert_pair(pair);
        }
    }

    /// 고른 칸에 넣을 키의 목록. 고른 쪽에 따라 쓸 수 있는 키만 보인다.
    fn picker(&mut self, ui: &mut egui::Ui) {
        let side = self.selected.map(|(_, side)| side);
        match self.selected {
            Some((pair, side)) => {
                let value = self.buffer.edited[pair * 2 + side.offset()];
                let number = pair + 1;
                let side_title = side.title();
                let now = key_text(value);
                // 글 길이가 달라도 같은 높이(두 줄)를 차지해 아래 키 목록이 움직이지 않는다.
                common::message_area(
                    ui,
                    2,
                    Some(egui::RichText::new(tr!(
                        "Dual Act{number} · {side_title} · 지금 값: {now}",
                        "Dual Act{number} · {side_title} · now: {now}",
                        "Dual Act{number} · {side_title} · 現在の値: {now}"
                    ))),
                );
            }
            None => {
                common::message_area(
                    ui,
                    2,
                    Some(egui::RichText::new(tr!(
                        "왼쪽 표에서 바꿀 칸을 고르세요.",
                        "Pick a cell to change in the table on the left.",
                        "左の表で変更するセルを選んでください。"
                    ))),
                );
            }
        }
        let allow = move |index: u8| match side {
            Some(Side::Hold) => is_hold_key(index),
            _ => is_tap_key(index),
        };
        let none_label = tr!("없음 (칸 비우기)", "None (clear the cell)", "なし (セルを空にする)");
        let picked = picker::show(ui, &mut self.filter, self.selected.is_some(), allow, Some(&none_label));
        if let (Some(key), Some(cell)) = (picked, self.selected) {
            self.set_key(cell, key);
        }
    }

    /// 칸 하나에 키를 넣는다. 0 은 비우기다.
    fn set_key(&mut self, (pair, side): (usize, Side), key: u8) {
        if let Some(value) = self.buffer.edited.get_mut(pair * 2 + side.offset()) {
            *value = key;
        }
    }

    /// 올릴 내용. 파일과 같은 48바이트다.
    pub fn upload_job(&self, path: &str) -> Job {
        Job::UploadFlash { path: path.to_string(), region: Region::DualAction, data: self.pairs().to_vec() }
    }

    fn open_file(&mut self, layout: &BoardLayout, notes: &mut Notes) {
        let filter = tr!("듀얼 액션 파일", "Dual action file", "デュアルアクションファイル");
        let Some(path) = rfd::FileDialog::new().add_filter(filter, &["hex"]).pick_file() else {
            return;
        };
        let name = common::file_name(&path);
        let parsed = std::fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|text| {
            savefile::region_from_hex(&text, layout, Region::DualAction).map_err(|error| error.to_string())
        });
        match parsed {
            Ok(pairs) => {
                self.buffer.edited[..pairs.len()].copy_from_slice(&pairs);
                notes.push((
                    tr!(
                        "{name} 을(를) 열었습니다. 키보드에는 아직 쓰지 않았습니다.",
                        "Opened {name}. Nothing has been written to the keyboard yet.",
                        "{name} を開きました。キーボードにはまだ書き込んでいません。"
                    ),
                    false,
                ));
            }
            Err(error) => notes.push((
                tr!("{name} 을(를) 열지 못했습니다: {error}", "Could not open {name}: {error}", "{name} を開けませんでした: {error}"),
                true,
            )),
        }
    }

    fn save_file(&self, layout: &BoardLayout, notes: &mut Notes) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr!("듀얼 액션 파일", "Dual action file", "デュアルアクションファイル"), &["hex"])
            .set_file_name(common::suggested_file_name("dualaction", "hex"))
            .save_file()
        else {
            return;
        };
        let name = common::file_name(&path);
        let written = savefile::region_to_hex(layout, Region::DualAction, self.pairs())
            .map_err(|error| error.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|error| error.to_string()));
        match written {
            Ok(()) => notes.push((
                tr!(
                    "화면의 듀얼 액션을 {name} 에 저장했습니다.",
                    "Saved the dual actions on screen to {name}.",
                    "画面のデュアルアクションを {name} に保存しました。"
                ),
                false,
            )),
            Err(error) => notes.push((
                tr!("{name} 에 저장하지 못했습니다: {error}", "Could not save {name}: {error}", "{name} に保存できませんでした: {error}"),
                true,
            )),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, loaded: &Loaded, busy: bool, jobs: &mut Vec<Job>, notes: &mut Notes) {
        let Some(layout) = self.layout else {
            ui.label(tr!(
                "이 펌웨어의 듀얼 액션은 아직 다루지 못합니다.",
                "The dual actions of this firmware are not supported yet.",
                "このファームウェアのデュアルアクションにはまだ対応していません。"
            ));
            return;
        };
        if self.buffer.edited.len() < DUAL_ACTION_FILE_SIZE {
            ui.label(tr!(
                "듀얼 액션을 읽지 못했습니다. 새로 고침을 누르세요.",
                "Could not read the dual actions. Press Refresh.",
                "デュアルアクションを読み込めませんでした。「再検索」を押してください。"
            ));
            return;
        }
        let changed = self.buffer.changed_chunks(2).len();

        ui.horizontal(|ui| {
            if ui.button(tr!("파일 열기", "Open file", "ファイルを開く")).clicked() {
                self.open_file(&layout, notes);
            }
            if ui.button(tr!("파일로 저장", "Save to file", "ファイルに保存")).clicked() {
                self.save_file(&layout, notes);
            }
            ui.separator();
            let discard = egui::Button::new(tr!("고친 것 모두 버리기", "Discard all edits", "編集をすべて破棄"));
            if ui.add_enabled(changed > 0, discard).clicked() {
                self.buffer.discard();
            }
            let upload = egui::Button::new(tr!(
                "키보드에 올리기 ({changed}쌍)",
                "Upload to keyboard ({changed} changed)",
                "キーボードに書き込む ({changed} ペア)"
            ));
            if ui.add_enabled(changed > 0 && !busy, upload).clicked() {
                self.confirming = true;
            }
        });
        ui.add_space(6.0);
        ui.label(tr!(
            "키맵에서 Dual Act1–24 를 넣은 칸이 아래의 쌍을 씁니다. 0.5초 넘게 누르고 있거나 다른 키와 함께 누르면 왼쪽 동작, 짧게 눌렀다 떼면 오른쪽 동작입니다.",
            "Keys mapped to Dual Act1–24 in the keymap use the pairs below. Holding for more than 0.5 s or pressing with another key gives the left action; a short tap gives the right action.",
            "キーマップで Dual Act1–24 を割り当てたキーが下のペアを使います。0.5 秒以上押し続けるか他のキーと一緒に押すと左の動作、短く押して離すと右の動作です。"
        ));
        ui.add_space(6.0);

        ui.horizontal_top(|ui| {
            let table_width = (ui.available_width() - PICKER_WIDTH - 16.0).max(420.0);
            ui.allocate_ui(egui::vec2(table_width, ui.available_height()), |ui| {
                self.table(ui);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(PICKER_WIDTH);
                self.picker(ui);
            });
        });

        if self.confirming {
            let lines = [
                tr!("바뀌는 듀얼 액션: {changed}쌍", "Dual actions to change: {changed}", "変更するデュアルアクション: {changed}"),
                flash_warning(),
            ];
            let title = tr!(
                "듀얼 액션을 키보드에 올릴까요?",
                "Upload the dual actions to the keyboard?",
                "デュアルアクションをキーボードに書き込みますか?"
            );
            let accept = tr!("올리기", "Upload", "書き込む");
            match common::confirm(ui, "confirm-dual", &title, &lines, &accept) {
                Some(true) => {
                    jobs.push(self.upload_job(&loaded.path));
                    self.confirming = false;
                }
                Some(false) => self.confirming = false,
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_keys_are_every_sendable_key_and_the_fn_keys() {
        for (index, name) in [(254, "FN"), (248, "FN2"), (246, "FN3")] {
            assert_eq!(keys::name(index), Some(name));
            assert!(is_hold_key(index), "{name}");
        }
        assert!(is_hold_key(103)); // LCtrl
        assert!(is_hold_key(57)); // CapsLock
        assert!(is_hold_key(142)); // Han/Eng
        assert!(is_hold_key(4)); // A
        // 기능 키는 펌웨어가 그 기능을 거치지 않아 쓰지 않는다.
        assert!(!is_hold_key(201)); // Macro1
        assert!(!is_hold_key(keys::QUICK_MACRO_RECORD));
        assert!(!is_hold_key(keys::QUICK_MACRO_DELAY));
    }

    #[test]
    fn tap_keys_are_every_sendable_key() {
        assert!(is_tap_key(57)); // CapsLock
        assert!(is_tap_key(142)); // Han/Eng
        assert!(is_tap_key(98)); // Pad 0
        assert!(is_tap_key(106)); // LGui
        assert!(!is_tap_key(254)); // FN
        assert!(!is_tap_key(201)); // 퀵 매크로 키
    }

    #[test]
    fn a_key_goes_into_the_chosen_side_only() {
        let mut tab = DualTab::default();
        tab.set_device(None, Some(vec![0xFF; 128]));

        tab.set_key((2, Side::Hold), 142);
        tab.set_key((2, Side::Tap), 57);

        assert_eq!(tab.buffer.edited[4..6], [142, 57]);
        assert_eq!(tab.buffer.changed_chunks(2), [2]);
    }

    #[test]
    fn upload_carries_only_the_pairs() {
        let mut tab = DualTab::default();
        tab.set_device(None, Some(vec![0xFF; 128]));
        tab.demo_edit(23, 103, 4);

        assert!(tab.has_edits());
        match tab.upload_job("path") {
            Job::UploadFlash { region: Region::DualAction, data, .. } => {
                assert_eq!(data.len(), 48);
                assert_eq!(data[46..], [103, 4]);
            }
            _ => panic!("듀얼 액션을 올리는 일이어야 한다"),
        }
    }

    #[test]
    fn reverting_one_pair_keeps_the_other_edits() {
        let mut tab = DualTab::default();
        tab.set_device(None, Some(vec![0xFF; 128]));
        tab.demo_edit(0, 103, 4);
        tab.demo_edit(5, 104, 5);

        tab.revert_pair(0);

        assert_eq!(tab.buffer.edited[..2], [0xFF, 0xFF]);
        assert_eq!(tab.buffer.edited[10..12], [104, 5]);
        assert_eq!(tab.buffer.changed_chunks(2), [5]);
    }
}
