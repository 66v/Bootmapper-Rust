//! 한글 글꼴.
//!
//! 화면 라이브러리에 들어 있는 글꼴에는 한글이 없다. OS 에 깔려 있는 글꼴을 읽어서 더한다.
//! 프로그램에 글꼴 파일을 넣어 배포하지 않으려고 이렇게 한다.

use std::path::PathBuf;

use eframe::egui;
use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

/// 한글이 들어 있는 글꼴 파일을 찾을 만한 자리. 앞에 있는 것부터 본다.
fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(windows) = std::env::var_os("WINDIR") {
        paths.push(PathBuf::from(windows).join("Fonts").join("malgun.ttf"));
    }
    for path in [
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    ] {
        paths.push(PathBuf::from(path));
    }
    paths
}

/// 한글 글꼴을 찾아 더한다. 못 찾으면 한글이 네모로 보인다.
pub fn install(context: &egui::Context) {
    let Some(bytes) = candidates().into_iter().find_map(|path| std::fs::read(path).ok()) else {
        eprintln!("한글 글꼴을 찾지 못했습니다. 한글이 네모로 보일 수 있습니다.");
        return;
    };
    // 기본 글꼴에 없는 글자만 이 글꼴에서 가져오도록 가장 낮은 순서로 넣는다.
    let family = |family| InsertFontFamily { family, priority: FontPriority::Lowest };
    context.add_font(FontInsert::new(
        "korean",
        egui::FontData::from_owned(bytes),
        vec![family(egui::FontFamily::Proportional), family(egui::FontFamily::Monospace)],
    ));
}
