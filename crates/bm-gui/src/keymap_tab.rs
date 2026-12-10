//! 키맵 탭. 왼쪽 표에서 칸을 고르고, 오른쪽에서 그 칸에 넣을 키를 고른다.
//!
//! 화면에서 고친 내용은 "키보드에 올리기" 를 누르기 전까지 키보드에 쓰지 않는다. 고친 칸은
//! 색으로 표시한다.

use std::path::Path;

use bm_core::keys::{self, KeyKind};
use bm_core::layout::{BoardLayout, COLUMNS, LAYERS};
use bm_core::savefile::{self, Region};
use eframe::egui;

use crate::worker::{Job, Loaded};

const LAYER_NAMES: [&str; LAYERS] = ["Normal", "FN", "FN2", "FN3"];
const CELL_SIZE: egui::Vec2 = egui::vec2(86.0, 26.0);
/// 오른쪽 키 목록의 너비.
const PICKER_WIDTH: f32 = 330.0;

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

/// 오른쪽 목록에 보여 줄 묶음과 그 이름. 보여 주는 순서다.
fn group_title(kind: KeyKind) -> Option<(usize, &'static str)> {
    Some(match kind {
        KeyKind::Normal => (0, "일반 키"),
        KeyKind::Modifier => (1, "조합 키"),
        KeyKind::Function | KeyKind::EscTilde => (2, "FN · LED · 잠금"),
        KeyKind::DualAction(_) => (3, "듀얼 액션"),
        KeyKind::CustomMacro(_) => (4, "커스텀 매크로"),
        KeyKind::QuickMacro(_) => (5, "퀵 매크로"),
        KeyKind::Multimedia => (6, "멀티미디어"),
        KeyKind::Extended => (7, "확장 키"),
        KeyKind::None | KeyKind::Unassigned => return None,
    })
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|text| text.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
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

    fn open_file(&mut self, layout: &BoardLayout, notes: &mut Vec<(String, bool)>) {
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

    fn save_file(&self, layout: &BoardLayout, notes: &mut Vec<(String, bool)>) {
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
        notes: &mut Vec<(String, bool)>,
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
            if ui.add_enabled(changed > 0, egui::Button::new("고친 것 버리기")).clicked() {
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
            let mut upload = false;
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::unique("confirm-keymap")).show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.heading("키맵을 키보드에 올릴까요?");
                ui.add_space(6.0);
                ui.label(format!("바뀌는 키: {changed}칸"));
                ui.label(
                    "올리는 동안 키보드가 꺼졌다가 다시 켜집니다. 10초에서 30초쯤 그 키보드로 입력할 수 없습니다.",
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    upload = ui.button("올리기").clicked();
                    cancel = ui.button("취소").clicked();
                });
            });
            if upload {
                jobs.push(Job::UploadKeymap { path: loaded.path.clone(), keymap: self.edited.clone() });
            }
            if upload || cancel || modal.should_close() {
                self.confirming = false;
            }
        }
    }

    /// 행 × 열 표. 칸을 누르면 고른다.
    fn table(&mut self, ui: &mut egui::Ui, layout: &BoardLayout, layer_start: usize) {
        let changed_fill = ui.visuals().warn_fg_color.gamma_multiply(0.35);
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
                        let text = if index == 0 { "·".to_string() } else { keys::label(index) };
                        let mut button = egui::Button::new(text)
                            .min_size(CELL_SIZE)
                            .truncate()
                            .selected(self.selected == Some(cell));
                        if index != self.device[layer_start + cell] {
                            button = button.fill(changed_fill);
                        }
                        let response = ui.add_sized(CELL_SIZE, button).on_hover_text(format!(
                            "행 {row}, 열 {column} · 키 번호 {index}"
                        ));
                        if response.clicked() {
                            self.selected = Some(cell);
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
                let index = self.edited[layer_start + cell];
                let name = if index == 0 { "없음".to_string() } else { keys::label(index) };
                ui.label(format!(
                    "{} 레이어 · 행 {}, 열 {} · 지금 값: {name}",
                    LAYER_NAMES[self.layer],
                    cell / COLUMNS,
                    cell % COLUMNS
                ));
            }
            None => {
                ui.label("왼쪽 표에서 바꿀 칸을 고르세요.");
            }
        }
        debug_assert!(self.selected.is_none_or(|cell| cell < layout.layer_size()));
        ui.horizontal(|ui| {
            ui.label("찾기");
            ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(200.0));
        });
        ui.add_space(4.0);

        let filter = self.filter.trim().to_lowercase();
        let mut groups: Vec<(usize, &'static str, Vec<(u8, &'static str)>)> = Vec::new();
        for (index, name) in keys::all() {
            let Some((order, title)) = group_title(keys::kind(index)) else {
                continue;
            };
            if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                continue;
            }
            match groups.iter_mut().find(|(group, _, _)| *group == order) {
                Some((_, _, members)) => members.push((index, name)),
                None => groups.push((order, title, vec![(index, name)])),
            }
        }
        groups.sort_by_key(|(order, _, _)| *order);

        let mut picked = None;
        ui.add_enabled_ui(self.selected.is_some(), |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                if filter.is_empty() && ui.button("없음 (칸 비우기)").clicked() {
                    picked = Some(0);
                }
                for (_, title, members) in &groups {
                    ui.add_space(6.0);
                    ui.strong(*title);
                    ui.horizontal_wrapped(|ui| {
                        for (index, name) in members {
                            if ui.button(*name).clicked() {
                                picked = Some(*index);
                            }
                        }
                    });
                }
                if groups.is_empty() {
                    ui.weak("찾는 키가 없습니다.");
                }
            });
        });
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
    fn a_keyboard_of_another_size_discards_the_edits() {
        let mut tab = KeymapTab::default();
        tab.set_device(Some(layout()), Some(vec![1; 480]));
        tab.edited[5] = 9;

        tab.set_device(BoardLayout::for_firmware(FirmwareKind::Gb4u), Some(vec![3; 544]));

        assert_eq!(tab.edited, vec![3; 544]);
    }

    #[test]
    fn every_named_key_lands_in_a_group() {
        for (index, name) in keys::all() {
            assert!(group_title(keys::kind(index)).is_some(), "{index} {name}");
        }
    }
}
