//! 매크로 탭. 커스텀 매크로와 퀵 매크로가 같은 화면을 쓴다.
//!
//! 왼쪽에 12칸의 목록, 가운데에 고른 칸의 내용, 오른쪽에 넣을 키의 목록이 있다.
//!
//! 매크로에는 비밀번호처럼 남에게 보이면 안 되는 입력이 들어 있을 수 있다. 그래서 목록에는
//! 단계 수와 바이트 수만 보이고, 내용은 칸을 골랐을 때 그 칸만 보인다.
//!
//! 고치지 않은 칸의 바이트는 건드리지 않는다. 칸을 고르기만 해서는 바이트가 바뀌지 않고,
//! 내용을 고쳤을 때만 그 칸을 새로 만든다. 새로 만든 칸은 펌웨어가 읽는 형식에 맞는지
//! 먼저 보고(칸 크기를 넘지 않는지, 눌린 채 끝나는 키가 없는지), 맞지 않으면 바이트에
//! 반영하지 않고 이유를 보여 준다.
//!
//! 퀵 매크로 가운데 펌웨어 2.0.0 이 키보드에서 녹화한 새 형식 칸(쉼, 칸 이어 쓰기)은 보기만 한다.
//! 화면에서 고친 내용은 예전 형식으로 저장하므로, 고치면 쉼과 이어 쓰기가 사라지기 때문이다.
//! 칸을 비우거나 되돌리는 것은 된다.

use bm_core::keys;
use bm_core::layout::{
    BoardLayout, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_SIZE,
};
use bm_core::macros::{self, Action, MacroKind, DELAY_MAX};
use bm_core::quick::{self, Item, SlotFormat};
use bm_core::savefile::{self, Region};
use eframe::egui;

use crate::buffer::Edited;
use crate::common::{self, flash_warning, Notes};
use crate::i18n::{pick, tr};
use crate::holds::{self, Edge};
use crate::picker;
use crate::worker::{Job, Loaded};

/// 왼쪽 칸 목록의 너비.
const SLOT_LIST_WIDTH: f32 = 250.0;
/// 오른쪽 키 목록의 너비.
const PICKER_WIDTH: f32 = 330.0;

/// 줄의 동작 칸 너비. 눌렀다 뗌은 글자가 없어도 이 너비만큼 누를 자리가 있다.
const ACTION_CELL_WIDTH: f32 = 44.0;

pub struct MacroTab {
    kind: MacroKind,
    /// 커스텀 매크로는 기판 정보가 있어야 파일을 읽고 쓸 수 있다.
    layout: Option<BoardLayout>,
    /// 12칸을 이어 붙인 바이트.
    buffer: Edited,
    /// 고른 칸(0부터).
    selected: Option<usize>,
    /// 고른 칸의 내용.
    rows: Vec<Action>,
    /// `rows` 를 바이트로 바꾸지 못한 이유. 있는 동안에는 `rows` 가 바이트에 반영되지 않은 상태다.
    row_error: Option<String>,
    /// 고른 줄. 새 동작은 이 줄 바로 뒤에 들어간다.
    selected_row: Option<usize>,
    text: String,
    filter: String,
    confirming: bool,
}

fn action_key(action: &Action) -> u8 {
    match *action {
        Action::Tap { key, .. } | Action::Press { key, .. } | Action::Release { key, .. } => key,
    }
}

fn action_delay(action: &mut Action) -> &mut u8 {
    match action {
        Action::Tap { delay, .. } | Action::Press { delay, .. } | Action::Release { delay, .. } => delay,
    }
}

/// 줄에 적을 동작의 종류. 눌렀다 떼는 보통의 경우는 적지 않는다. 적을 것이 줄어 눈에 잘 들어온다.
fn action_kind(action: &Action) -> &'static str {
    match action {
        Action::Tap { .. } => "",
        Action::Press { .. } => press_text(),
        Action::Release { .. } => release_text(),
    }
}

fn press_text() -> &'static str {
    pick("누름", "Press", "押す")
}

fn release_text() -> &'static str {
    pick("뗌", "Release", "離す")
}

/// 동작 칸을 눌렀을 때 바뀌는 다음 동작. 눌렀다 뗌 → 누름 → 뗌 → 눌렀다 뗌. 키와 쉬는 시간은 그대로다.
fn next_action(action: Action) -> Action {
    match action {
        Action::Tap { key, delay } => Action::Press { key, delay },
        Action::Press { key, delay } => Action::Release { key, delay },
        Action::Release { key, delay } => Action::Tap { key, delay },
    }
}

impl MacroTab {
    pub fn new(kind: MacroKind) -> Self {
        MacroTab {
            kind,
            layout: None,
            buffer: Edited::default(),
            selected: None,
            rows: Vec::new(),
            row_error: None,
            selected_row: None,
            text: String::new(),
            filter: String::new(),
            confirming: false,
        }
    }

    fn slot_size(&self) -> usize {
        match self.kind {
            MacroKind::Custom => CUSTOM_MACRO_SIZE,
            MacroKind::Quick => QUICK_MACRO_SIZE,
        }
    }

    fn slot_count(&self) -> usize {
        match self.kind {
            MacroKind::Custom => CUSTOM_MACRO_COUNT,
            MacroKind::Quick => QUICK_MACRO_COUNT,
        }
    }

    /// 키맵에서 이 칸을 부르는 키의 이름.
    fn slot_title(&self, slot: usize) -> String {
        match self.kind {
            MacroKind::Custom => format!("CST Mac{}", slot + 1),
            MacroKind::Quick => format!("Macro{}", slot + 1),
        }
    }

    fn what(&self) -> &'static str {
        match self.kind {
            MacroKind::Custom => pick("커스텀 매크로", "custom macros", "カスタムマクロ"),
            MacroKind::Quick => pick("퀵 매크로", "quick macros", "クイックマクロ"),
        }
    }

    fn slot_bytes(&self, slot: usize) -> &[u8] {
        let size = self.slot_size();
        &self.buffer.edited[slot * size..(slot + 1) * size]
    }

    pub fn set_device(&mut self, layout: Option<BoardLayout>, data: Option<Vec<u8>>) {
        self.layout = layout;
        self.buffer.set_device(data.unwrap_or_default());
        if self.buffer.edited.len() != self.slot_size() * self.slot_count() {
            self.selected = None;
            self.rows.clear();
            self.row_error = None;
        } else if self.row_error.is_none() {
            self.reload_rows();
        }
    }

    pub fn has_edits(&self) -> bool {
        self.buffer.has_edits() || self.row_error.is_some()
    }

    /// 고른 칸의 바이트를 풀어 `rows` 에 담는다.
    fn reload_rows(&mut self) {
        self.rows = match self.selected {
            Some(slot) => macros::actions(&macros::decode(self.kind, self.slot_bytes(slot)).steps),
            None => Vec::new(),
        };
        self.row_error = None;
        self.selected_row = None;
    }

    /// 칸을 고른다. 지금 칸에 반영되지 않은 내용이 있으면 고르지 않고 거짓을 돌려준다.
    fn select(&mut self, slot: usize) -> bool {
        if self.row_error.is_some() && self.selected != Some(slot) {
            return false;
        }
        if self.selected != Some(slot) {
            self.selected = Some(slot);
            self.reload_rows();
        }
        true
    }

    /// `rows` 를 바이트로 바꿔 고른 칸에 넣는다. 형식에 맞지 않으면 넣지 않고 이유를 남긴다.
    fn commit(&mut self) {
        let Some(slot) = self.selected else {
            return;
        };
        let size = self.slot_size();
        match macros::encode(self.kind, &macros::steps_from_actions(&self.rows), size) {
            Ok(bytes) => {
                self.buffer.edited[slot * size..(slot + 1) * size].copy_from_slice(&bytes);
                self.row_error = None;
            }
            Err(error) => self.row_error = Some(error.to_string()),
        }
    }

    /// 고른 줄 바로 뒤에, 고른 줄이 없으면 맨 뒤에 동작들을 넣는다.
    fn insert(&mut self, actions: Vec<Action>) {
        if actions.is_empty() {
            return;
        }
        let at = self.selected_row.map_or(self.rows.len(), |row| row + 1).min(self.rows.len());
        let count = actions.len();
        self.rows.splice(at..at, actions);
        // 방금 넣은 마지막 줄을 고른다. 이어서 넣는 키가 그 뒤에 차례로 붙는다.
        self.selected_row = Some(at + count - 1);
        self.commit();
    }

    /// 퀵 매크로의 새 형식 칸이면 푼 결과. 이런 칸은 보기만 한다.
    fn new_format_slot(&self, slot: usize) -> Option<quick::Slot> {
        if self.kind != MacroKind::Quick {
            return None;
        }
        quick::decode_slot(self.slot_bytes(slot))
    }

    fn selected_is_read_only(&self) -> bool {
        self.selected.is_some_and(|slot| self.new_format_slot(slot).is_some())
    }

    /// 목록에서 고른 키를 눌렀다 떼는 줄로 넣는다. 누름이나 뗌은 줄의 동작 칸을 눌러 바꾼다.
    fn insert_key(&mut self, key: u8) {
        if self.selected_is_read_only() {
            return;
        }
        self.insert(vec![Action::Tap { key, delay: 0 }]);
    }

    /// 그 줄의 동작을 다음 것으로 바꾼다. (`next_action`)
    fn cycle_action(&mut self, row: usize) {
        let Some(action) = self.rows.get_mut(row) else {
            return;
        };
        *action = next_action(*action);
        self.commit();
    }

    /// 글자들을 키 입력으로 바꿔 넣는다. 바꿀 수 없는 글자가 있으면 이유를 돌려준다.
    fn insert_text(&mut self, text: &str) -> Result<(), String> {
        let steps = macros::steps_for_text(text).map_err(|error| error.to_string())?;
        self.insert(macros::actions(&steps));
        Ok(())
    }

    fn delete_selected_row(&mut self) {
        let Some(row) = self.selected_row.filter(|&row| row < self.rows.len()) else {
            return;
        };
        self.rows.remove(row);
        self.selected_row = if self.rows.is_empty() { None } else { Some(row.min(self.rows.len() - 1)) };
        self.commit();
    }

    /// 고른 줄을 위(`up` 이 참)나 아래로 한 칸 옮긴다.
    fn move_selected_row(&mut self, up: bool) {
        let Some(row) = self.selected_row else {
            return;
        };
        let target = if up { row.checked_sub(1) } else { Some(row + 1).filter(|&next| next < self.rows.len()) };
        if let Some(target) = target {
            self.rows.swap(row, target);
            self.selected_row = Some(target);
            self.commit();
        }
    }

    fn clear_slot(&mut self) {
        self.rows.clear();
        self.selected_row = None;
        self.commit();
    }

    /// 고른 칸을 키보드에 있는 내용으로 되돌린다.
    fn revert_slot(&mut self) {
        let Some(slot) = self.selected else {
            return;
        };
        let size = self.slot_size();
        let range = slot * size..(slot + 1) * size;
        let device = self.buffer.device[range.clone()].to_vec();
        self.buffer.edited[range].copy_from_slice(&device);
        self.reload_rows();
    }

    /// 개발용. 칸 하나를 고르고 글자들로 채운다. (`screenshot` 모듈 참고)
    pub fn demo_text(&mut self, slot: usize, text: &str) {
        if slot < self.slot_count() && self.buffer.edited.len() == self.slot_size() * self.slot_count() {
            self.select(slot);
            self.rows.clear();
            self.selected_row = None;
            let _ = self.insert_text(text);
            self.commit();
        }
    }

    /// 개발용. 퀵 매크로 파일을 연 것처럼 넣고 칸 하나를 고른다. (`screenshot` 모듈 참고)
    pub fn demo_load(&mut self, slot: usize, path: &str) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let Ok(file) = savefile::quick_macros_from_json(&text) else {
            return;
        };
        let data: Vec<u8> = (0..QUICK_MACRO_COUNT).flat_map(|index| file.full_slot(index)).collect();
        if data.len() == self.buffer.edited.len() && slot < self.slot_count() {
            self.buffer.edited = data;
            self.selected = Some(slot);
            self.reload_rows();
        }
    }

    pub fn upload_job(&self, path: &str) -> Job {
        let data = self.buffer.edited.clone();
        match self.kind {
            MacroKind::Custom => {
                Job::UploadFlash { path: path.to_string(), region: Region::CustomMacro, data }
            }
            MacroKind::Quick => Job::UploadQuickMacros { path: path.to_string(), data },
        }
    }

    fn open_file(&mut self, notes: &mut Notes) {
        let (filter_name, extension) = match self.kind {
            MacroKind::Custom => (tr!("커스텀 매크로 파일", "Custom macro file", "カスタムマクロファイル"), "hex"),
            MacroKind::Quick => (tr!("퀵 매크로 파일", "Quick macro file", "クイックマクロファイル"), "json"),
        };
        let Some(path) = rfd::FileDialog::new().add_filter(filter_name, &[extension]).pick_file() else {
            return;
        };
        let name = common::file_name(&path);
        let parsed = std::fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|text| {
            match (self.kind, self.layout) {
                (MacroKind::Custom, Some(layout)) => {
                    savefile::region_from_hex(&text, &layout, Region::CustomMacro)
                }
                (MacroKind::Custom, None) => {
                    return Err(tr!(
                        "이 펌웨어의 매크로 파일은 다루지 못합니다.",
                        "Macro files of this firmware are not supported.",
                        "このファームウェアのマクロファイルには対応していません。"
                    ))
                }
                (MacroKind::Quick, _) => savefile::quick_macros_from_json(&text)
                    .map(|file| (0..QUICK_MACRO_COUNT).flat_map(|slot| file.full_slot(slot)).collect()),
            }
            .map_err(|error| error.to_string())
        });
        match parsed {
            Ok(data) if data.len() == self.buffer.edited.len() => {
                self.buffer.edited = data;
                self.reload_rows();
                notes.push((
                    tr!(
                        "{name} 을(를) 열었습니다. 키보드에는 아직 쓰지 않았습니다.",
                        "Opened {name}. Nothing has been written to the keyboard yet.",
                        "{name} を開きました。キーボードにはまだ書き込んでいません。"
                    ),
                    false,
                ));
            }
            Ok(_) => notes.push((
                tr!(
                    "{name} 의 크기가 이 키보드와 맞지 않습니다.",
                    "The size of {name} does not match this keyboard.",
                    "{name} のサイズがこのキーボードと合いません。"
                ),
                true,
            )),
            Err(error) => notes.push((
                tr!("{name} 을(를) 열지 못했습니다: {error}", "Could not open {name}: {error}", "{name} を開けませんでした: {error}"),
                true,
            )),
        }
    }

    fn save_file(&self, notes: &mut Notes) {
        let (filter_name, extension, default_name) = match self.kind {
            MacroKind::Custom => (tr!("커스텀 매크로 파일", "Custom macro file", "カスタムマクロファイル"), "hex", "macro.hex"),
            MacroKind::Quick => (tr!("퀵 매크로 파일", "Quick macro file", "クイックマクロファイル"), "json", "quick_macro.json"),
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(filter_name, &[extension])
            .set_file_name(default_name)
            .save_file()
        else {
            return;
        };
        let name = common::file_name(&path);
        let text = match (self.kind, self.layout) {
            (MacroKind::Custom, Some(layout)) => {
                savefile::region_to_hex(&layout, Region::CustomMacro, &self.buffer.edited)
            }
            (MacroKind::Custom, None) => {
                notes.push((
                    tr!(
                        "이 펌웨어의 매크로 파일은 다루지 못합니다.",
                        "Macro files of this firmware are not supported.",
                        "このファームウェアのマクロファイルには対応していません。"
                    ),
                    true,
                ));
                return;
            }
            (MacroKind::Quick, _) => savefile::quick_macros_to_json(&self.buffer.edited),
        };
        let written = text
            .map_err(|error| error.to_string())
            .and_then(|text| std::fs::write(&path, text).map_err(|error| error.to_string()));
        match written {
            Ok(()) => {
                let what = self.what();
                notes.push((
                    tr!("화면의 {what} 을(를) {name} 에 저장했습니다.", "Saved the {what} on screen to {name}.", "画面の{what}を {name} に保存しました。"),
                    false,
                ))
            }
            Err(error) => notes.push((
                tr!("{name} 에 저장하지 못했습니다: {error}", "Could not save {name}: {error}", "{name} に保存できませんでした: {error}"),
                true,
            )),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, loaded: &Loaded, busy: bool, jobs: &mut Vec<Job>, notes: &mut Notes) {
        if self.buffer.edited.len() != self.slot_size() * self.slot_count() {
            let what = self.what();
            ui.label(tr!(
                "이 펌웨어의 {what} 은(는) 아직 다루지 못합니다.",
                "The {what} of this firmware are not supported yet.",
                "このファームウェアの{what}にはまだ対応していません。"
            ));
            return;
        }
        let changed = self.buffer.changed_chunks(self.slot_size());
        let can_upload = !changed.is_empty() && self.row_error.is_none() && !busy;

        ui.horizontal(|ui| {
            if ui.button(tr!("파일 열기", "Open file", "ファイルを開く")).clicked() {
                self.open_file(notes);
            }
            if ui.button(tr!("파일로 저장", "Save to file", "ファイルに保存")).clicked() {
                self.save_file(notes);
            }
            ui.separator();
            let has_edits = !changed.is_empty() || self.row_error.is_some();
            let discard = egui::Button::new(tr!("고친 것 모두 버리기", "Discard all edits", "編集をすべて破棄"));
            if ui.add_enabled(has_edits, discard).clicked() {
                self.buffer.discard();
                self.reload_rows();
            }
            let count = changed.len();
            let upload = egui::Button::new(tr!(
                "키보드에 올리기 ({count}칸)",
                "Upload to keyboard ({count} changed)",
                "キーボードに書き込む ({count} スロット)"
            ));
            if ui.add_enabled(can_upload, upload).clicked() {
                self.confirming = true;
            }
        });
        ui.add_space(6.0);

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(SLOT_LIST_WIDTH);
                self.slot_list(ui, &changed, notes);
            });
            ui.separator();
            let editor_width = (ui.available_width() - PICKER_WIDTH - 16.0).max(260.0);
            ui.allocate_ui(egui::vec2(editor_width, ui.available_height()), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(editor_width);
                    self.editor(ui, notes);
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(PICKER_WIDTH);
                let enabled = self.selected.is_some() && !self.selected_is_read_only();
                if let Some(key) = picker::show(ui, &mut self.filter, enabled, keys::is_macro_key, None) {
                    self.insert_key(key);
                }
            });
        });

        if self.confirming {
            let slots = changed.iter().map(|slot| (slot + 1).to_string()).collect::<Vec<_>>().join(", ");
            let mut lines = vec![tr!("바뀌는 칸: {slots}", "Slots to change: {slots}", "変更するスロット: {slots}")];
            lines.push(match self.kind {
                MacroKind::Custom => flash_warning(),
                MacroKind::Quick => tr!(
                    "12칸을 모두 씁니다. 키보드가 꺼지지는 않습니다.",
                    "All 12 slots are written. The keyboard does not restart.",
                    "12 スロットをすべて書き込みます。キーボードは再起動しません。"
                ),
            });
            let what = self.what();
            let title = tr!("{what} 을(를) 키보드에 올릴까요?", "Upload the {what} to the keyboard?", "{what}をキーボードに書き込みますか?");
            let accept = tr!("올리기", "Upload", "書き込む");
            match common::confirm(ui, "confirm-macro", &title, &lines, &accept) {
                Some(true) => {
                    jobs.push(self.upload_job(&loaded.path));
                    self.confirming = false;
                }
                Some(false) => self.confirming = false,
                None => {}
            }
        }
    }

    /// 12칸의 목록. 단계 수와 바이트 수만 보여 준다.
    fn slot_list(&mut self, ui: &mut egui::Ui, changed: &[usize], notes: &mut Notes) {
        let changed_color = ui.visuals().warn_fg_color;
        let size = self.slot_size();
        let mut picked = None;
        for slot in 0..self.slot_count() {
            let decoded = macros::decode(self.kind, self.slot_bytes(slot));
            let new_format = self.new_format_slot(slot);
            // 가운데 편집 화면과 같은 단위(줄)로 센다.
            let rows = match &new_format {
                Some(slot) => slot.items.len(),
                None => macros::actions(&decoded.steps).len(),
            };
            let mark = match &new_format {
                Some(slot) if slot.format == SlotFormat::Continuation && slot.continues => " ←→",
                Some(slot) if slot.format == SlotFormat::Continuation => " ←",
                Some(slot) if slot.continues => " →",
                _ => "",
            };
            let title = self.slot_title(slot);
            let used = decoded.used_bytes;
            let mut text = egui::RichText::new(tr!(
                "{title:<8} {rows:>3}줄 {used:>3}/{size}{mark}",
                "{title:<8} {rows:>3} rows {used:>3}/{size}{mark}",
                "{title:<8} {rows:>3} 行 {used:>3}/{size}{mark}"
            ))
            .monospace();
            if changed.contains(&slot) {
                text = text.color(changed_color);
            }
            if ui.selectable_label(self.selected == Some(slot), text).clicked() {
                picked = Some(slot);
            }
        }
        if let Some(slot) = picked {
            if !self.select(slot) {
                notes.push((
                    tr!(
                        "지금 칸의 내용이 형식에 맞지 않습니다. 먼저 고치거나 \"이 칸 되돌리기\"를 누르세요.",
                        "The current slot is not valid. Fix it first or press \"Revert this slot\".",
                        "現在のスロットの内容が形式に合いません。先に直すか「このスロットを戻す」を押してください。"
                    ),
                    true,
                ));
            }
        }
        ui.add_space(8.0);
        ui.weak(tr!("칸을 고르면 그 칸의 내용이 보입니다.", "Pick a slot to see its contents.", "スロットを選ぶと内容が表示されます。"));
        if self.kind == MacroKind::Quick {
            ui.weak(tr!("→ 다음 칸으로 이어짐", "→ continues in the next slot", "→ 次のスロットに続く"));
            ui.weak(tr!(
                "← 앞 칸에서 이어 씀. 이 칸의 키로는 재생하지 않음",
                "← continued from the previous slot; its own key does not play it",
                "← 前のスロットからの続き。このスロットのキーでは再生しない"
            ));
        }
    }

    /// 새 형식 퀵 매크로 칸을 보여 준다. 고칠 수는 없고 비우거나 되돌릴 수 있다.
    fn read_only_view(&mut self, ui: &mut egui::Ui, slot: usize, decoded: &quick::Slot) {
        ui.horizontal(|ui| {
            ui.strong(self.slot_title(slot));
            let rows = decoded.items.len();
            let used = decoded.used_bytes;
            let size = self.slot_size();
            ui.label(tr!("{rows}줄 · {used}/{size}바이트", "{rows} rows · {used}/{size} bytes", "{rows} 行 · {used}/{size} バイト"));
        });
        ui.label(tr!(
            "키보드에서 녹화한 새 형식입니다. 쉼과 칸 이어 쓰기가 들어 있어 화면에서는 고치지 않습니다.",
            "Recorded on the keyboard in the new format. It has delays and slot chaining, so it cannot be edited here.",
            "キーボードで録画した新しい形式です。待ち時間とスロットの続き書きを含むため、画面では編集できません。"
        ));
        if decoded.format == SlotFormat::Continuation {
            let from = slot;
            let own = slot + 1;
            ui.label(tr!(
                "{from}번 칸에서 넘쳐 이어 쓴 칸입니다. 이 칸의 키(Macro{own})를 눌러도 재생하지 않습니다.",
                "This slot continues from slot {from}. Pressing its own key (Macro{own}) does not play it.",
                "スロット {from} からあふれて続けて書いたスロットです。このスロットのキー(Macro{own})を押しても再生しません。"
            ));
        }
        if decoded.continues {
            let next = slot + 2;
            ui.label(tr!("{next}번 칸으로 이어집니다.", "Continues in slot {next}.", "スロット {next} に続きます。"));
        }
        if let Some(byte) = decoded.unknown_byte {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr!(
                    "알 수 없는 바이트 {byte:#04X} 에서 재생이 멈춥니다.",
                    "Playback stops at the unknown byte {byte:#04X}.",
                    "不明なバイト {byte:#04X} で再生が止まります。"
                ),
            );
        }
        ui.horizontal(|ui| {
            if ui.button(tr!("칸 비우기", "Clear slot", "スロットを空にする")).clicked() {
                self.clear_slot();
            }
            if ui.button(tr!("이 칸 되돌리기", "Revert this slot", "このスロットを戻す")).clicked() {
                self.revert_slot();
            }
        });
        ui.add_space(4.0);
        let edges: Vec<Edge> = decoded
            .items
            .iter()
            .map(|item| match *item {
                Item::Press(key) => Edge::Press(key),
                Item::Release(key) => Edge::Release(key),
                _ => Edge::Other,
            })
            .collect();
        let map = holds::build(&edges);
        let row_colors = map.tints.clone();
        let edge_text = |text: &str, row: usize| match map.edge_colors[row] {
            Some(color) => egui::RichText::new(text).color(color).strong(),
            None => egui::RichText::new(text),
        };
        egui::ScrollArea::vertical().id_salt("macro-rows").auto_shrink(false).show(ui, |ui| {
            if decoded.items.is_empty() {
                ui.weak(tr!("비어 있습니다.", "Empty.", "空です。"));
            }
            let grid = egui::Grid::new("quick-items-grid")
                .num_columns(4)
                .spacing([16.0, 4.0])
                .with_row_color(move |row, _| row_colors.get(row).copied().flatten());
            grid.show(ui, |ui| {
                for (index, item) in decoded.items.iter().enumerate() {
                    ui.weak(format!("{}", index + 1));
                    holds::paint_lanes(ui, &map, index);
                    match *item {
                        Item::Tap(key) => {
                            ui.label(keys::label(key));
                            ui.label("");
                        }
                        Item::Press(key) => {
                            ui.label(keys::label(key));
                            ui.label(edge_text(press_text(), index));
                        }
                        Item::Release(key) => {
                            ui.label(keys::label(key));
                            ui.label(edge_text(release_text(), index));
                        }
                        Item::Wait(_) => {
                            let ms = item.wait_ms().unwrap_or(0);
                            ui.weak(tr!("쉼", "Wait", "待ち"));
                            let (seconds, tenths) = (ms / 1000, ms % 1000 / 100);
                            ui.label(tr!("{seconds}.{tenths}초", "{seconds}.{tenths} s", "{seconds}.{tenths} 秒"));
                        }
                    }
                    ui.end_row();
                }
            });
        });
    }

    /// 고른 칸의 내용과 고치는 단추들.
    fn editor(&mut self, ui: &mut egui::Ui, notes: &mut Notes) {
        let Some(slot) = self.selected else {
            ui.label(tr!("왼쪽에서 칸을 고르세요.", "Pick a slot on the left.", "左でスロットを選んでください。"));
            return;
        };
        if let Some(decoded) = self.new_format_slot(slot) {
            self.read_only_view(ui, slot, &decoded);
            return;
        }
        let size = self.slot_size();
        let used = self.rows.iter().map(|action| if matches!(action, Action::Tap { .. }) { 2 } else { 1 }).sum::<usize>()
            * self.kind.step_size();
        ui.horizontal(|ui| {
            ui.strong(self.slot_title(slot));
            let rows = self.rows.len();
            ui.label(tr!("{rows}줄 · {used}/{size}바이트", "{rows} rows · {used}/{size} bytes", "{rows} 行 · {used}/{size} バイト"));
        });
        if let Some(error) = &self.row_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr!(
                    "이 내용은 아직 반영되지 않았습니다: {error}",
                    "These rows are not applied yet: {error}",
                    "この内容はまだ反映されていません: {error}"
                ),
            );
        }

        ui.horizontal(|ui| {
            let has_row = self.selected_row.is_some();
            if ui.add_enabled(has_row, egui::Button::new(tr!("위로", "Up", "上へ"))).clicked() {
                self.move_selected_row(true);
            }
            if ui.add_enabled(has_row, egui::Button::new(tr!("아래로", "Down", "下へ"))).clicked() {
                self.move_selected_row(false);
            }
            if ui.add_enabled(has_row, egui::Button::new(tr!("줄 지우기", "Delete row", "行を削除"))).clicked() {
                self.delete_selected_row();
            }
            ui.separator();
            if ui.button(tr!("칸 비우기", "Clear slot", "スロットを空にする")).clicked() {
                self.clear_slot();
            }
            if ui.button(tr!("이 칸 되돌리기", "Revert this slot", "このスロットを戻す")).clicked() {
                self.revert_slot();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr!("글자", "Text", "文字"));
            ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(180.0));
            if ui.add_enabled(!self.text.is_empty(), egui::Button::new(tr!("글자 넣기", "Insert text", "文字を入れる"))).clicked() {
                let text = std::mem::take(&mut self.text);
                if let Err(error) = self.insert_text(&text) {
                    notes.push((tr!("글자를 넣지 못했습니다: {error}", "Could not insert the text: {error}", "文字を入れられませんでした: {error}"), true));
                    self.text = text;
                }
            }
        });
        ui.add_space(4.0);

        let with_delay = self.kind == MacroKind::Custom;
        let mut clicked_row = None;
        let mut cycled_row = None;
        let mut delay_changed = false;
        let edges: Vec<Edge> = self
            .rows
            .iter()
            .map(|action| match *action {
                Action::Press { key, .. } => Edge::Press(key),
                Action::Release { key, .. } => Edge::Release(key),
                Action::Tap { .. } => Edge::Other,
            })
            .collect();
        let map = holds::build(&edges);
        let has_header = with_delay && !self.rows.is_empty();
        // 표의 줄 번호에는 머리 줄이 들어 있으므로 그만큼 밀어서 맞춘다.
        let row_colors: Vec<Option<egui::Color32>> =
            std::iter::repeat_n(None, usize::from(has_header)).chain(map.tints.iter().copied()).collect();
        egui::ScrollArea::vertical().id_salt("macro-rows").auto_shrink(false).show(ui, |ui| {
            if self.rows.is_empty() {
                ui.weak(tr!(
                    "비어 있습니다. 오른쪽에서 키를 고르거나 글자를 넣으세요.",
                    "Empty. Pick a key on the right or insert text.",
                    "空です。右でキーを選ぶか文字を入れてください。"
                ));
            } else {
                ui.weak(tr!(
                    "키 이름 오른쪽 칸을 누르면 누름, 뗌, 눌렀다 뗌 순서로 바뀝니다.",
                    "Click the cell right of a key name to cycle Press, Release, and press-and-release.",
                    "キー名の右のセルを押すと、押す → 離す → 押して離す の順に変わります。"
                ));
            }
            let grid = egui::Grid::new("macro-rows-grid")
                .num_columns(5)
                .spacing([16.0, 4.0])
                .with_row_color(move |row, _| row_colors.get(row).copied().flatten());
            grid.show(ui, |ui| {
                if has_header {
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.label("");
                    ui.weak(tr!("쉬는 시간 (0.1초 단위)", "Delay (in 0.1 s)", "待ち時間 (0.1 秒単位)"));
                    ui.end_row();
                }
                for (index, action) in self.rows.iter_mut().enumerate() {
                    ui.weak(format!("{}", index + 1));
                    holds::paint_lanes(ui, &map, index);
                    let is_selected = self.selected_row == Some(index);
                    if ui.selectable_label(is_selected, keys::label(action_key(action))).clicked() {
                        clicked_row = Some(index);
                    }
                    // 눌렀다 뗌은 글자 없이 비워 두지만, 같은 자리를 눌러 바꿀 수 있다.
                    // 테두리는 마우스를 올렸을 때만 보인다. 누름과 뗌은 그 키의 막대 색으로 쓴다.
                    let mut text = egui::RichText::new(action_kind(action));
                    if let Some(color) = map.edge_colors[index] {
                        text = text.color(color).strong();
                    }
                    let kind = egui::Button::new(text)
                        .frame_when_inactive(false)
                        .min_size(egui::vec2(ACTION_CELL_WIDTH, 0.0));
                    let hint = tr!(
                        "누르면 누름 → 뗌 → 눌렀다 뗌 순서로 바뀝니다",
                        "Click to cycle Press → Release → press-and-release",
                        "押すと 押す → 離す → 押して離す の順に変わります"
                    );
                    if ui.add(kind).on_hover_text(hint).clicked() {
                        cycled_row = Some(index);
                    }
                    if with_delay {
                        ui.horizontal(|ui| {
                            let delay = action_delay(action);
                            let response = ui.add(egui::DragValue::new(delay).range(0..=DELAY_MAX).speed(0.1));
                            delay_changed |= response.changed();
                            if *delay > 0 {
                                let (seconds, tenths) = (*delay / 10, *delay % 10);
                                ui.weak(tr!("{seconds}.{tenths}초", "{seconds}.{tenths} s", "{seconds}.{tenths} 秒"));
                            }
                        });
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        });
        if let Some(row) = clicked_row {
            // 고른 줄을 다시 누르면 고르기를 푼다. 그러면 새 동작이 맨 뒤에 들어간다.
            self.selected_row = if self.selected_row == Some(row) { None } else { Some(row) };
        }
        if let Some(row) = cycled_row {
            self.cycle_action(row);
        }
        if delay_changed {
            self.commit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(kind: MacroKind) -> MacroTab {
        let mut tab = MacroTab::new(kind);
        let size = tab.slot_size() * tab.slot_count();
        tab.set_device(None, Some(vec![0; size]));
        tab
    }

    fn labels(tab: &MacroTab) -> Vec<String> {
        tab.rows.iter().map(|action| action.to_string()).collect()
    }

    #[test]
    fn selecting_a_slot_does_not_touch_its_bytes() {
        let mut tab = MacroTab::new(MacroKind::Custom);
        // 끝 표시 뒤에 예전 내용이 남아 있는 칸. 고르기만 해서는 그대로여야 한다.
        let mut data = vec![0u8; CUSTOM_MACRO_SIZE * CUSTOM_MACRO_COUNT];
        data[..6].copy_from_slice(&[4, 0x80, 4, 0, 0, 0]);
        data[40] = 0x55;
        tab.set_device(None, Some(data.clone()));

        assert!(tab.select(0));

        assert_eq!(labels(&tab), ["A"]);
        assert_eq!(tab.buffer.edited, data);
        assert!(!tab.has_edits());
    }

    #[test]
    fn keys_are_added_one_after_another_even_when_they_repeat() {
        let mut tab = tab(MacroKind::Quick);
        tab.select(2);

        tab.insert_key(4);
        tab.insert_key(4);
        tab.insert_key(5);

        assert_eq!(labels(&tab), ["A", "A", "B"]);
        assert_eq!(tab.slot_bytes(2)[..7], [4, 4, 4, 4, 5, 5, 0]);
        assert_eq!(tab.buffer.changed_chunks(QUICK_MACRO_SIZE), [2]);
    }

    #[test]
    fn a_new_key_goes_right_after_the_selected_row() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("ac").unwrap();
        tab.selected_row = Some(0);

        tab.insert_key(5);

        assert_eq!(labels(&tab), ["A", "B", "C"]);
        assert_eq!(tab.selected_row, Some(1));
    }

    #[test]
    fn deleting_then_adding_keeps_the_position() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abc").unwrap();
        tab.selected_row = Some(1);

        tab.delete_selected_row();
        tab.insert_key(7);

        // B 를 지운 자리의 다음 줄(C) 뒤에 들어간다.
        assert_eq!(labels(&tab), ["A", "C", "D"]);
    }

    #[test]
    fn rows_move_up_and_down() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_text("abc").unwrap();
        tab.selected_row = Some(2);

        tab.move_selected_row(true);
        assert_eq!(labels(&tab), ["A", "C", "B"]);
        tab.move_selected_row(true);
        tab.move_selected_row(true); // 맨 위에서는 더 올라가지 않는다
        assert_eq!(labels(&tab), ["C", "A", "B"]);
        tab.move_selected_row(false);
        assert_eq!(labels(&tab), ["A", "C", "B"]);
    }

    #[test]
    fn a_key_left_held_is_not_written_and_blocks_leaving_the_slot() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(keys::LSHIFT);
        assert!(tab.row_error.is_none());
        let last_valid = tab.slot_bytes(0).to_vec();

        // 동작 칸을 한 번 누르면 누름이 된다. 뗌이 없어 반영하지 않고, 바이트는 마지막으로 맞았던 그대로다.
        tab.cycle_action(0);

        assert!(tab.row_error.is_some());
        assert_eq!(tab.slot_bytes(0), last_valid);
        assert!(!tab.select(1));
        assert!(tab.has_edits());

        // 뗌 줄을 더하면 형식이 맞아 반영된다.
        tab.insert_key(keys::LSHIFT);
        tab.cycle_action(1);
        tab.cycle_action(1);
        assert_eq!(labels(&tab).len(), 2);
        assert!(tab.row_error.is_none());
        assert_ne!(tab.slot_bytes(0)[0], 0);
        assert!(tab.select(1));
    }

    #[test]
    fn the_action_cell_cycles_and_keeps_key_and_delay() {
        let tap = Action::Tap { key: 4, delay: 3 };

        let press = next_action(tap);
        let release = next_action(press);

        assert_eq!(press, Action::Press { key: 4, delay: 3 });
        assert_eq!(release, Action::Release { key: 4, delay: 3 });
        assert_eq!(next_action(release), tap);
    }

    #[test]
    fn picked_keys_always_go_in_as_taps() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);

        tab.insert_key(keys::LSHIFT);

        assert_eq!(tab.rows, [Action::Tap { key: keys::LSHIFT, delay: 0 }]);
    }

    #[test]
    fn too_many_keys_are_refused_with_a_reason() {
        let mut tab = tab(MacroKind::Quick);
        tab.select(0);

        // 한 칸은 76바이트, 눌렀다 뗌 하나가 2바이트다.
        let result = tab.insert_text(&"a".repeat(39));

        assert!(result.is_ok());
        assert!(tab.row_error.is_some());
        assert!(tab.slot_bytes(0).iter().all(|&byte| byte == 0));
    }

    #[test]
    fn reverting_a_slot_brings_back_the_keyboard_content() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(3);
        tab.insert_text("hello").unwrap();
        assert!(tab.has_edits());

        tab.revert_slot();

        assert!(!tab.has_edits());
        assert!(tab.rows.is_empty());
    }

    #[test]
    fn delay_is_kept_for_custom_macros() {
        let mut tab = tab(MacroKind::Custom);
        tab.select(0);
        tab.insert_key(4);
        *action_delay(&mut tab.rows[0]) = 15;
        tab.commit();

        // 누름(0x80 은 누름 표시), 그다음 1.5초 쉬는 뗌
        assert_eq!(tab.slot_bytes(0)[..5], [4, 0x80, 4, 15, 0]);
        tab.reload_rows();
        assert_eq!(labels(&tab), ["A +1.5s"]);
    }

    #[test]
    fn new_format_slots_are_read_only_but_can_be_cleared() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * QUICK_MACRO_COUNT];
        data[QUICK_MACRO_SIZE * 2..QUICK_MACRO_SIZE * 2 + 4].copy_from_slice(&[quick::HEAD_START, 4, 0xC1, 5]);
        let mut tab = MacroTab::new(MacroKind::Quick);
        tab.set_device(None, Some(data.clone()));
        tab.select(2);

        assert!(tab.selected_is_read_only());
        tab.insert_key(6);
        assert_eq!(tab.buffer.edited, data);

        tab.clear_slot();
        assert!(!tab.selected_is_read_only());
        assert!(tab.slot_bytes(2).iter().all(|&byte| byte == 0));
        assert_eq!(tab.buffer.changed_chunks(QUICK_MACRO_SIZE), [2]);
    }

    #[test]
    fn custom_macros_are_never_read_only() {
        let mut tab = tab(MacroKind::Custom);
        tab.buffer.edited[0] = quick::HEAD_START;
        tab.select(0);
        assert!(!tab.selected_is_read_only());
    }

    #[test]
    fn upload_jobs_go_to_the_right_place() {
        assert!(matches!(
            tab(MacroKind::Custom).upload_job("p"),
            Job::UploadFlash { region: Region::CustomMacro, data, .. } if data.len() == 2016
        ));
        assert!(matches!(
            tab(MacroKind::Quick).upload_job("p"),
            Job::UploadQuickMacros { data, .. } if data.len() == 912
        ));
    }
}
