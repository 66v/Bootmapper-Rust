//! 키보드 이름 붙이기 창. 이름은 키보드가 아니라 이 PC 의 설정 파일에 저장한다.
//! (`bm_ops::settings`)

use bm_ops::settings::{KeyboardKey, Settings, NAME_MAX_CHARS};
use eframe::egui;

use crate::i18n::tr;

/// 창을 그린 결과.
pub enum Outcome {
    /// 아직 열려 있다.
    Open,
    /// 저장하지 않고 닫았다.
    Cancelled,
    /// 저장하고 닫았다. 지웠으면 `None`.
    Saved(Option<String>),
}

pub struct RenameDialog {
    key: KeyboardKey,
    firmware: String,
    text: String,
    had_name: bool,
    error: Option<String>,
    focus_pending: bool,
}

impl RenameDialog {
    pub fn new(key: KeyboardKey, firmware: String, current: Option<&str>) -> Self {
        RenameDialog {
            key,
            firmware,
            text: current.unwrap_or_default().to_string(),
            had_name: current.is_some(),
            error: None,
            focus_pending: true,
        }
    }

    /// 입력 칸을 주어진 글로 채운다. 화면을 찍을 때 쓴다.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
    }

    /// 창을 그린다. `blocked` 가 있으면 저장하지 못하는 이유를 보여 주고 저장 단추를 끈다.
    pub fn show(&mut self, ui: &egui::Ui, settings: &mut Settings, blocked: Option<&str>) -> Outcome {
        let mut save = None;
        let mut cancelled = false;
        let modal = egui::Modal::new(egui::Id::unique("rename-keyboard")).show(ui.ctx(), |ui| {
            ui.set_width(440.0);
            ui.heading(tr!("키보드 이름", "Keyboard name", "キーボード名"));
            ui.add_space(4.0);
            ui.label(&self.firmware);
            let basis = match &self.key {
                KeyboardKey::Id(id) => tr!("고유 ID {id} 로 기억합니다.", "Remembered by its unique ID {id}.", "固有 ID {id} で記憶します。"),
                KeyboardKey::Firmware(kind) => tr!(
                    "이 펌웨어에는 고유 ID 가 없어 펌웨어 종류({kind})로 기억합니다. 종류가 같은 키보드는 같은 이름으로 보입니다. 펌웨어 2.0.0 부터는 키보드마다 따로 기억합니다.",
                    "This firmware has no unique ID, so the name is remembered by firmware type ({kind}). Keyboards of the same type show the same name. From firmware 2.0.0 each keyboard is remembered separately.",
                    "このファームウェアには固有 ID がないため、ファームウェアの種類({kind})で記憶します。同じ種類のキーボードは同じ名前で表示されます。ファームウェア 2.0.0 からはキーボードごとに記憶します。"
                ),
            };
            ui.label(egui::RichText::new(basis).small().weak());
            ui.add_space(6.0);

            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.text)
                    .char_limit(NAME_MAX_CHARS)
                    .hint_text(tr!("예: 괴수가면 B.pad", "e.g. My numpad", "例: テンキー"))
                    .desired_width(f32::INFINITY),
            );
            if self.focus_pending {
                edit.request_focus();
                self.focus_pending = false;
            }
            let entered = edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            ui.label(
                egui::RichText::new(tr!(
                    "이름은 이 PC 에만 저장합니다. 키보드에는 쓰지 않습니다.",
                    "The name is saved on this PC only, not on the keyboard.",
                    "名前はこの PC にだけ保存します。キーボードには書き込みません。"
                ))
                .small()
                .weak(),
            );

            if let Some(reason) = blocked {
                ui.colored_label(ui.visuals().error_fg_color, reason);
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_save = blocked.is_none();
                if ui.add_enabled(can_save, egui::Button::new(tr!("저장", "Save", "保存"))).clicked() || (entered && can_save) {
                    save = Some(self.text.clone());
                }
                if ui
                    .add_enabled(can_save && self.had_name, egui::Button::new(tr!("이름 지우기", "Remove name", "名前を消す")))
                    .clicked()
                {
                    save = Some(String::new());
                }
                cancelled = ui.button(tr!("취소", "Cancel", "キャンセル")).clicked();
            });
        });

        if let Some(name) = save {
            let before = settings.clone();
            let result = settings.set_name(&self.key, &name).and_then(|()| settings.save());
            return match result {
                Ok(()) => Outcome::Saved(settings.name(&self.key).map(str::to_string)),
                Err(error) => {
                    *settings = before;
                    self.error = Some(tr!("저장하지 못했습니다: {error}", "Could not save: {error}", "保存できませんでした: {error}"));
                    Outcome::Open
                }
            };
        }
        if cancelled || modal.should_close() {
            Outcome::Cancelled
        } else {
            Outcome::Open
        }
    }
}
