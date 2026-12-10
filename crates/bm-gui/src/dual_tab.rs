//! 듀얼 액션 탭. 키 하나에 "누르고 있을 때"와 "짧게 눌렀을 때"의 동작을 따로 준다.
//!
//! 24쌍이 있다. 키맵에서 `Dual Act1`–`Dual Act24` 를 넣은 칸이 그 쌍을 쓴다. 두 값 가운데
//! 하나라도 비어 있으면 펌웨어는 그 쌍을 쓰지 않는다.

use bm_core::keys::{self, KeyKind};
use bm_core::layout::{BoardLayout, DUAL_ACTION_COUNT};
use bm_core::savefile::{self, Region, DUAL_ACTION_FILE_SIZE};
use eframe::egui;

use crate::buffer::Edited;
use crate::common::{self, Notes, FLASH_WARNING};
use crate::worker::{Job, Loaded};

/// 누르고 있을 때의 동작으로 고를 수 있는 키. 예전 클라이언트와 같은 목록이다.
/// FN, FN2, FN3, 그리고 조합 키 여덟 개다.
const COMPOUND_KEYS: [u8; 11] = [254, 248, 246, 103, 104, 105, 106, 107, 108, 109, 110];

#[derive(Default)]
pub struct DualTab {
    layout: Option<BoardLayout>,
    /// 듀얼 액션 영역 128바이트. 앞 48바이트가 24쌍이다.
    buffer: Edited,
    confirming: bool,
}

/// 비어 있는 값인가. 펌웨어는 0 과 255 를 모두 "없음"으로 본다.
fn is_empty(value: u8) -> bool {
    value == 0 || value == 0xFF
}

fn key_text(value: u8) -> String {
    if is_empty(value) {
        "없음".to_string()
    } else {
        keys::label(value)
    }
}

/// 짧게 눌렀을 때의 동작으로 고를 수 있는 키인가. 매크로로 보낼 수 있는 키에서 조합 키를 뺀 것이다.
fn is_alone_key(index: u8) -> bool {
    keys::is_macro_key(index) && keys::kind(index) != KeyKind::Modifier
}

/// 키 하나를 고르는 칸. 값이 바뀌었으면 참.
fn key_choice(ui: &mut egui::Ui, id: (&str, usize), value: &mut u8, choices: impl Iterator<Item = u8>) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(id).selected_text(key_text(*value)).width(170.0).show_ui(ui, |ui| {
        if ui.selectable_label(is_empty(*value), "없음").clicked() {
            *value = 0;
        }
        for index in choices {
            ui.selectable_value(value, index, keys::label(index));
        }
    });
    *value != before
}

impl DualTab {
    pub fn set_device(&mut self, layout: Option<BoardLayout>, table: Option<Vec<u8>>) {
        self.layout = layout;
        self.buffer.set_device(table.unwrap_or_default());
    }

    pub fn has_edits(&self) -> bool {
        self.buffer.has_edits()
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

    /// 올릴 내용. 파일과 같은 48바이트다.
    pub fn upload_job(&self, path: &str) -> Job {
        Job::UploadFlash { path: path.to_string(), region: Region::DualAction, data: self.pairs().to_vec() }
    }

    fn open_file(&mut self, layout: &BoardLayout, notes: &mut Notes) {
        let Some(path) = rfd::FileDialog::new().add_filter("듀얼 액션 파일", &["hex"]).pick_file() else {
            return;
        };
        let name = common::file_name(&path);
        let parsed = std::fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|text| {
            savefile::region_from_hex(&text, layout, Region::DualAction).map_err(|error| error.to_string())
        });
        match parsed {
            Ok(pairs) => {
                self.buffer.edited[..pairs.len()].copy_from_slice(&pairs);
                notes.push((format!("{name} 을(를) 열었습니다. 키보드에는 아직 쓰지 않았습니다."), false));
            }
            Err(error) => notes.push((format!("{name} 을(를) 열지 못했습니다: {error}"), true)),
        }
    }

    fn save_file(&self, layout: &BoardLayout, notes: &mut Notes) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("듀얼 액션 파일", &["hex"])
            .set_file_name("dualaction.hex")
            .save_file()
        else {
            return;
        };
        let name = common::file_name(&path);
        let written = savefile::region_to_hex(layout, Region::DualAction, self.pairs())
            .map_err(|error| error.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|error| error.to_string()));
        match written {
            Ok(()) => notes.push((format!("화면의 듀얼 액션을 {name} 에 저장했습니다."), false)),
            Err(error) => notes.push((format!("{name} 에 저장하지 못했습니다: {error}"), true)),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, loaded: &Loaded, busy: bool, jobs: &mut Vec<Job>, notes: &mut Notes) {
        let Some(layout) = self.layout else {
            ui.label("이 펌웨어의 듀얼 액션은 아직 다루지 못합니다.");
            return;
        };
        if self.buffer.edited.len() < DUAL_ACTION_FILE_SIZE {
            ui.label("듀얼 액션을 읽지 못했습니다. 새로 고침을 누르세요.");
            return;
        }
        let changed = self.buffer.changed_chunks(2).len();

        ui.horizontal(|ui| {
            if ui.button("파일 열기").clicked() {
                self.open_file(&layout, notes);
            }
            if ui.button("파일로 저장").clicked() {
                self.save_file(&layout, notes);
            }
            ui.separator();
            if ui.add_enabled(changed > 0, egui::Button::new("고친 것 모두 버리기")).clicked() {
                self.buffer.discard();
            }
            let upload = egui::Button::new(format!("키보드에 올리기 ({changed}쌍)"));
            if ui.add_enabled(changed > 0 && !busy, upload).clicked() {
                self.confirming = true;
            }
        });
        ui.add_space(6.0);
        ui.label("키맵에서 Dual Act1–24 를 넣은 칸이 아래의 쌍을 씁니다. 0.5초 넘게 누르고 있거나 다른 키와 함께 누르면 왼쪽 동작, 짧게 눌렀다 떼면 오른쪽 동작입니다.");
        ui.add_space(6.0);

        let changed_color = ui.visuals().warn_fg_color;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Grid::new("dual-action").num_columns(4).spacing([20.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.weak("누르고 있으면");
                ui.weak("짧게 누르면");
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

                    let mut compound = self.buffer.edited[at];
                    if key_choice(ui, ("compound", pair), &mut compound, COMPOUND_KEYS.into_iter()) {
                        self.buffer.edited[at] = compound;
                    }
                    let mut alone = self.buffer.edited[at + 1];
                    let choices = keys::all().map(|(index, _)| index).filter(|&index| is_alone_key(index));
                    if key_choice(ui, ("alone", pair), &mut alone, choices) {
                        self.buffer.edited[at + 1] = alone;
                    }

                    ui.horizontal(|ui| {
                        match (is_empty(compound), is_empty(alone)) {
                            (true, true) => ui.weak("비어 있음"),
                            (false, false) => ui.label("씀"),
                            _ => ui.colored_label(changed_color, "한쪽만 있어서 동작하지 않습니다"),
                        };
                        if is_changed && ui.small_button("이 쌍 되돌리기").clicked() {
                            self.revert_pair(pair);
                        }
                    });
                    ui.end_row();
                }
            });
        });

        if self.confirming {
            let lines = [format!("바뀌는 듀얼 액션: {changed}쌍"), FLASH_WARNING.to_string()];
            match common::confirm(ui, "confirm-dual", "듀얼 액션을 키보드에 올릴까요?", &lines, "올리기") {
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
    fn compound_choices_are_fn_keys_and_modifiers() {
        let names: Vec<String> = COMPOUND_KEYS.iter().map(|&index| keys::label(index)).collect();

        assert_eq!(names, ["FN", "FN2", "FN3", "LCtrl", "LShift", "LAlt", "LGui", "RCtrl", "RShift", "RAlt", "RGui"]);
    }

    #[test]
    fn alone_choices_leave_out_modifiers_and_special_keys() {
        assert!(is_alone_key(57)); // CapsLock
        assert!(is_alone_key(98)); // Pad 0
        assert!(!is_alone_key(103)); // LCtrl
        assert!(!is_alone_key(254)); // FN
        assert!(!is_alone_key(201)); // 퀵 매크로 키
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
