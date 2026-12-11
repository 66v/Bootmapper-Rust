//! ps2avrGB 키보드용 설정 프로그램. 화면이 있는 쪽이다.
//!
//! 키보드와 주고받는 일은 명령줄 도구 `bm` 과 같은 코드(`bm-ops`)로 한다. 여기에는 화면만 있다.

// 배포용으로 빌드하면 검은 콘솔 창을 띄우지 않는다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod buffer;
mod common;
mod dual_tab;
mod fonts;
mod holds;
mod i18n;
mod keymap_tab;
mod macro_tab;
mod options_tab;
mod picker;
mod rename;
mod screenshot;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Bootmapper")
            .with_inner_size(screenshot::window_size().unwrap_or([1180.0, 820.0]))
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Bootmapper",
        options,
        Box::new(|creation| Ok(Box::new(app::App::new(creation)))),
    )
}
