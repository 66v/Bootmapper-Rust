//! 키맵 탭. 왼쪽 표에서 칸을 고르고, 오른쪽에서 그 칸에 넣을 키를 고른다.
//!
//! 화면에서 고친 내용은 "키보드에 올리기" 를 누르기 전까지 키보드에 쓰지 않는다. 고친 칸은
//! 색으로 표시한다.

use bm_core::keys;
use bm_core::layout::{BoardLayout, COLUMNS, LAYERS};
use bm_core::savefile::{self, Region};
use eframe::egui;

use crate::common::{self, extension, file_name, Notes, FLASH_WARNING};
use crate::picker;
use crate::worker::{Job, Loaded};

const LAYER_NAMES: [&str; LAYERS] = ["Normal", "FN", "FN2", "FN3"];
const CELL_SIZE: egui::Vec2 = egui::vec2(86.0, 26.0);
/// 오른쪽 키 목록의 너비.
const PICKER_WIDTH: f32 = 330.0;

/// 표의 칸에 적을 키 이름. 칸이 좁아 끝이 잘리면 뜻을 알 수 없는 이름만 줄여 쓴다.
/// 오른쪽 키 목록과 마우스를 올렸을 때 나오는 설명에는 원래 이름을 쓴다.
fn cell_label(index: u8) -> String {
    match index {
        // "Qck Macro Delay" 는 "Qck Mac…" 로 잘려 쉼 키인지 알 수 없다.
        keys::QUICK_MACRO_DELAY => "Q.M.Delay".to_string(),
        _ => keys::label(index),
    }
}

#[derive(Default)]
pub struct KeymapTab {
    layout: Option<BoardLayout>,
    /// 키보드에 있는 내용.
    device: Vec<u8>,
    /// 화면에서 고친 내용. `device` 와 길이가 같다.
    edited: Vec<u8>,
    layer: usize,
    /// 고른 칸. 레이어 안에서의 위치(행 × 8 + 열)다.
    selected: Option<usize>,
    filter: String,
    /// 올리기 전에 확인을 묻는 창이 떠 있는가.
    confirming: bool,
}

impl KeymapTab {
    /// 키보드에서 새로 읽은 내용을 받는다. 화면에서 고치던 것이 있으면 그대로 둔다.
    pub fn set_device(&mut self, layout: Option<BoardLayout>, keymap: Option<Vec<u8>>) {
        let keymap = keymap.unwrap_or_default();
        let has_edits = self.edited != self.device;
        if !has_edits || self.edited.len() != keymap.len() {
            self.edited = keymap.clone();
        }
        self.device = keymap;
        self.layout = layout;
    }

    /// 화면에서 고친 키맵.
    pub fn edited(&self) -> &[u8] {
        &self.edited
    }

    /// 칸 하나(키맵 전체에서의 위치)를 키보드에 있는 값으로 되돌린다. 다른 칸은 그대로 둔다.
    fn revert_cell(&mut self, at: usize) {
        if let (Some(slot), Some(&on_keyboard)) = (self.edited.get_mut(at), self.device.get(at)) {
            *slot = on_keyboard;
        }
    }

    /// 개발용. 칸 하나를 고른 것처럼 만들고 값을 넣는다. (`screenshot` 모듈 참고)
    pub fn demo_edit(&mut self, layer: usize, cell: usize, key: u8, confirm: bool) {
        let Some(layout) = self.layout else {
            return;
        };
        if layer >= LAYERS || cell >= layout.layer_size() {
            return;
        }
        self.layer = layer;
        self.selected = Some(cell);
        self.edited[layer * layout.layer_size() + cell] = key;
        self.confirming = confirm;
    }

    /// 키보드에 올리지 않은 고친 내용이 있는가.
    pub fn has_edits(&self) -> bool {
        self.changed_cells() > 0
    }

    fn changed_cells(&self) -> usize {
        self.device.iter().zip(&self.edited).filter(|(old, new)| old != new).count()
    }

    fn open_file(&mut self, layout: &BoardLayout, notes: &mut Notes) {
        let Some(path) = rfd::FileDialog::new().add_filter("키맵 파일", &["hex", "json"]).pick_file()
        else {
            return;
        };
        let name = file_name(&path);
        let parsed = std::fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|text| {
            match extension(&path).as_str() {
                "json" => savefile::keymap_from_json(&text, layout),
                _ => savefile::region_from_hex(&text, layout, Region::Keymap),
            }
            .map_err(|error| error.to_string())
        });
        match parsed {
            Ok(keymap) => {
                self.edited = keymap;
                notes.push((format!("{name} 을(를) 열었습니다. 키보드에는 아직 쓰지 않았습니다."), false));
            }
            Err(error) => notes.push((format!("{name} 을(를) 열지 못했습니다: {error}"), true)),
        }
    }

    fn save_file(&self, layout: &BoardLayout, notes: &mut Notes) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("키맵 파일 (.hex)", &["hex"])
            .add_filter("키맵 파일 (.json)", &["json"])
            .set_file_name("keymap.hex")
            .save_file()
        else {
            return;
        };
        let name = file_name(&path);
        let text = match extension(&path).as_str() {
            "json" => savefile::keymap_to_json(layout, &self.edited),
            "hex" => savefile::region_to_hex(layout, Region::Keymap, &self.edited),
            other => {
                notes.push((format!("확장자 .{other} 로는 저장할 수 없습니다. .hex 나 .json 을 쓰세요."), true));
                return;
            }
        };
        let written = text.map_err(|error| error.to_string()).and_then(|text| {
            std::fs::write(&path, text).map_err(|error| error.to_string())
        });
        match written {
            Ok(()) => notes.push((format!("화면의 키맵을 {name} 에 저장했습니다."), false)),
            Err(error) => notes.push((format!("{name} 에 저장하지 못했습니다: {error}"), true)),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        loaded: &Loaded,
        busy: bool,
        jobs: &mut Vec<Job>,
        notes: &mut Notes,
    ) {
        let Some(layout) = self.layout else {
            ui.label("이 펌웨어의 키맵은 아직 다루지 못합니다.");
            return;
        };
        if self.edited.len() != layout.keymap_size() {
            ui.label("키맵을 읽지 못했습니다. 새로 고침을 누르세요.");
            return;
        }
        let changed = self.changed_cells();

        ui.horizontal(|ui| {
            for (layer, name) in LAYER_NAMES.iter().enumerate() {
                ui.selectable_value(&mut self.layer, layer, *name);
            }
            ui.separator();
            if ui.button("파일 열기").clicked() {
                self.open_file(&layout, notes);
            }
            if ui.button("파일로 저장").clicked() {
                self.save_file(&layout, notes);
            }
            ui.separator();
            if ui.add_enabled(changed > 0, egui::Button::new("고친 것 모두 버리기")).clicked() {
                self.edited = self.device.clone();
            }
            let upload = egui::Button::new(format!("키보드에 올리기 ({changed}칸)"));
            if ui.add_enabled(changed > 0 && !busy, upload).clicked() {
                self.confirming = true;
            }
        });
        ui.add_space(6.0);

        let layer_start = self.layer * layout.layer_size();
        ui.horizontal_top(|ui| {
            let table_width = (ui.available_width() - PICKER_WIDTH - 16.0).max(200.0);
            ui.allocate_ui(egui::vec2(table_width, ui.available_height()), |ui| {
                self.table(ui, &layout, layer_start);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(PICKER_WIDTH);
                self.picker(ui, &layout, layer_start);
            });
        });

        if self.confirming {
            let lines = [format!("바뀌는 키: {changed}칸"), FLASH_WARNING.to_string()];
            match common::confirm(ui, "confirm-keymap", "키맵을 키보드에 올릴까요?", &lines, "올리기") {
                Some(true) => {
                    jobs.push(Job::UploadFlash {
                        path: loaded.path.clone(),
                        region: Region::Keymap,
                        data: self.edited.clone(),
                    });
                    self.confirming = false;
                }
                Some(false) => self.confirming = false,
                None => {}
            }
        }
    }

    /// 행 × 열 표. 칸을 누르면 고른다.
    fn table(&mut self, ui: &mut egui::Ui, layout: &BoardLayout, layer_start: usize) {
        let changed_fill = ui.visuals().warn_fg_color.gamma_multiply(0.35);
        // 고른 칸은 고친 칸이어도 알아보도록 굵은 테두리를 두른다. 고친 칸의 색이 고른 칸의
        // 색을 덮어서, 고친 칸을 다시 골랐는지 알 수 없었다.
        let selected_stroke = egui::Stroke::new(2.5, ui.visuals().selection.stroke.color);
        egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            egui::Grid::new("matrix").spacing([4.0, 4.0]).show(ui, |ui| {
                ui.label("");
                for column in 0..COLUMNS {
                    ui.weak(format!("열 {column}"));
                }
                ui.end_row();

                for row in 0..layout.rows {
                    ui.weak(format!("행 {row}"));
                    for column in 0..COLUMNS {
                        let cell = layout.key_offset(row, column);
                        let index = self.edited[layer_start + cell];
                        let text = if index == 0 { "·".to_string() } else { cell_label(index) };
                        let is_selected = self.selected == Some(cell);
                        let mut button =
                            egui::Button::new(text).min_size(CELL_SIZE).truncate().selected(is_selected);
                        if index != self.device[layer_start + cell] {
                            button = button.fill(changed_fill);
                        }
                        if is_selected {
                            button = button.stroke(selected_stroke);
                        }
                        let full_name = if index == 0 { "없음".to_string() } else { keys::label(index) };
                        let response = ui.add_sized(CELL_SIZE, button).on_hover_text(format!(
                            "{full_name}\n행 {row}, 열 {column} · 키 번호 {index}"
                        ));
                        if response.clicked() {
                            // 고른 칸을 다시 누르면 고르기를 푼다.
                            self.selected = if is_selected { None } else { Some(cell) };
                        }
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// 고른 칸에 넣을 키의 목록.
    fn picker(&mut self, ui: &mut egui::Ui, layout: &BoardLayout, layer_start: usize) {
        match self.selected {
            Some(cell) => {
                let name = |index: u8| if index == 0 { "없음".to_string() } else { keys::label(index) };
                let index = self.edited[layer_start + cell];
                ui.label(format!(
                    "{} 레이어 · 행 {}, 열 {} · 지금 값: {}",
                    LAYER_NAMES[self.layer],
                    cell / COLUMNS,
                    cell % COLUMNS,
                    name(index)
                ));
                let on_keyboard = self.device[layer_start + cell];
                if index != on_keyboard {
                    ui.horizontal(|ui| {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("고친 칸 · 키보드의 값: {}", name(on_keyboard)));
                        if ui.button("이 칸 되돌리기").clicked() {
                            self.revert_cell(layer_start + cell);
                        }
                    });
                }
            }
            None => {
                ui.label("왼쪽 표에서 바꿀 칸을 고르세요.");
            }
        }
        debug_assert!(self.selected.is_none_or(|cell| cell < layout.layer_size()));
        let enabled = self.selected.is_some();
        let picked = picker::show(ui, &mut self.filter, enabled, |_| true, Some("없음 (칸 비우기)"));
        if let (Some(index), Some(cell)) = (picked, self.selected) {
            self.edited[layer_start + cell] = index;
        }
    }
}

#[cfg(test)]
mod tests {
    use bm_core::device_info::FirmwareKind;

    use super::*;

    fn layout() -> BoardLayout {
        BoardLayout::for_firmware(FirmwareKind::Gb).unwrap()
    }

    #[test]
    fn fresh_read_replaces_the_screen_when_nothing_was_edited() {
        let mut tab = KeymapTab::default();
        tab.set_device(Some(layout()), Some(vec![1; 480]));
        assert_eq!(tab.changed_cells(), 0);

        tab.set_device(Some(layout()), Some(vec![2; 480]));

        assert_eq!(tab.edited, vec![2; 480]);
        assert_eq!(tab.changed_cells(), 0);
    }

    #[test]
    fn fresh_read_keeps_what_the_user_was_editing() {
        let mut tab = KeymapTab::default();
        tab.set_device(Some(layout()), Some(vec![1; 480]));
        tab.edited[5] = 9;

        tab.set_device(Some(layout()), Some(vec![1; 480]));

        assert_eq!(tab.edited[5], 9);
        assert_eq!(tab.changed_cells(), 1);
    }

    #[test]
    fn after_an_upload_the_screen_matches_the_keyboard() {
        let mut tab = KeymapTab::default();
        tab.set_device(Some(layout()), Some(vec![1; 480]));
        tab.edited[5] = 9;
        let uploaded = tab.edited.clone();

        // 올린 뒤에 다시 읽은 내용은 화면에서 고친 내용과 같다.
        tab.set_device(Some(layout()), Some(uploaded));

        assert_eq!(tab.changed_cells(), 0);
    }

    #[test]
    fn the_delay_key_is_shortened_only_in_the_table() {
        assert_eq!(cell_label(keys::QUICK_MACRO_DELAY), "Q.M.Delay");
        assert_eq!(keys::label(keys::QUICK_MACRO_DELAY), "Qck Macro Delay");
        assert_eq!(cell_label(keys::QUICK_MACRO_RECORD), "Qck Macro");
    }

    #[test]
    fn reverting_one_cell_keeps_the_other_edits() {
        let mut tab = KeymapTab::default();
        tab.set_device(Some(layout()), Some(vec![1; 480]));
        tab.edited[5] = 9;
        tab.edited[130] = 7;

        tab.revert_cell(5);

        assert_eq!(tab.edited[5], 1);
        assert_eq!(tab.edited[130], 7);
        assert_eq!(tab.changed_cells(), 1);
    }

    #[test]
    fn a_keyboard_of_another_size_discards_the_edits() {
        let mut tab = KeymapTab::default();
        tab.set_device(Some(layout()), Some(vec![1; 480]));
        tab.edited[5] = 9;

        tab.set_device(BoardLayout::for_firmware(FirmwareKind::Gb4u), Some(vec![3; 544]));

        assert_eq!(tab.edited, vec![3; 544]);
    }
}
