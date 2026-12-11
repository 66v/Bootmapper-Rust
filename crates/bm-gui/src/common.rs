//! 탭들이 함께 쓰는 작은 것들.

use std::path::Path;

use eframe::egui;

use crate::i18n::tr;

/// 탭이 아래쪽 소식 줄에 남길 글. 둘째 값이 참이면 오류다.
pub type Notes = Vec<(String, bool)>;

/// 플래시에 쓸 때 확인 창에 보여 주는 안내.
pub fn flash_warning() -> String {
    tr!(
        "올리는 동안 키보드가 꺼졌다가 다시 켜집니다. 10초에서 30초쯤 그 키보드로 입력할 수 없습니다.",
        "The keyboard restarts while uploading. You cannot type with it for about 10 to 30 seconds.",
        "書き込み中にキーボードが再起動します。10〜30 秒ほどそのキーボードで入力できません。"
    )
}

pub fn extension(path: &Path) -> String {
    path.extension().and_then(|text| text.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// 나왔다 사라지는 글을 둘 고정된 자리를 그린다.
///
/// 글이 있든 없든 `lines` 줄 높이를 늘 차지한다. 그래서 경고가 생기거나 사라져도 아래의 화면이
/// 밀리거나 올라오지 않는다. 자리보다 긴 글은 잘리고, 마우스를 올리면 전체가 보인다.
pub fn message_area(ui: &mut egui::Ui, lines: usize, text: Option<egui::RichText>) {
    let row = ui.text_style_height(&egui::TextStyle::Body);
    let height = row * lines as f32 + ui.spacing().item_spacing.y * lines.saturating_sub(1) as f32;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let Some(text) = text else {
        return;
    };
    let full = text.text().to_owned();
    let mut area = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    area.set_clip_rect(rect.intersect(ui.clip_rect()));
    let shown = area.add(egui::Label::new(text).wrap().selectable(false));
    // 잘렸을 때만 전체 글을 띄운다.
    if shown.rect.height() > rect.height() + 1.0 {
        response.on_hover_text(full);
    }
}

/// `visible` 이 거짓이면 그리지도 누르지도 못하게 하되, 보일 때와 같은 자리는 잡아 둔다.
/// 나왔다 사라지는 줄이 다른 화면을 밀지 않게 할 때 쓴다.
pub fn reserved<R>(ui: &mut egui::Ui, visible: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        if !visible {
            ui.set_invisible();
        }
        add(ui)
    })
    .inner
}

/// 확인을 묻는 창을 그린다. 받아들였으면 `Some(true)`, 그만뒀으면 `Some(false)`,
/// 아직 답하지 않았으면 `None` 이다.
pub fn confirm(ui: &egui::Ui, id: &'static str, title: &str, lines: &[String], accept: &str) -> Option<bool> {
    let mut accepted = false;
    let mut cancelled = false;
    let modal = egui::Modal::new(egui::Id::unique(id)).show(ui.ctx(), |ui| {
        ui.set_width(420.0);
        ui.heading(title);
        ui.add_space(6.0);
        for line in lines {
            ui.label(line);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            accepted = ui.button(accept).clicked();
            cancelled = ui.button(tr!("취소", "Cancel", "キャンセル")).clicked();
        });
    });
    if accepted {
        Some(true)
    } else if cancelled || modal.should_close() {
        Some(false)
    } else {
        None
    }
}
