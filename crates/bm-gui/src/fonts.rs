//! 한글·일본어 글꼴.
//!
//! 화면 라이브러리에 들어 있는 글꼴에는 한글과 일본어(가나, 한자)가 없다. OS 에 깔려 있는 글꼴을
//! 읽어서 더한다. 프로그램에 글꼴 파일을 넣어 배포하지 않으려고 이렇게 한다.
//!
//! 일본어 글꼴을 한글 글꼴보다 앞에 둔다. 한자는 두 글꼴에 다 있는데, 일본어 화면에서 일본어
//! 글자 모양으로 보이게 하려는 것이다. 한국어 화면에는 한자가 없어서 영향이 없다.

use std::path::PathBuf;

use eframe::egui;
use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

/// 글꼴 파일을 찾을 만한 자리들. 앞에 있는 것부터 본다.
fn candidates(windows_files: &[&str], other_paths: &[&str]) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(windows) = std::env::var_os("WINDIR") {
        for file in windows_files {
            paths.push(PathBuf::from(&windows).join("Fonts").join(file));
        }
    }
    paths.extend(other_paths.iter().map(PathBuf::from));
    paths
}

fn japanese_candidates() -> Vec<PathBuf> {
    candidates(
        &["YuGothR.ttc", "YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"],
        &[
            "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ],
    )
}

fn korean_candidates() -> Vec<PathBuf> {
    candidates(
        &["malgun.ttf"],
        &[
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Supplemental/AppleGothic.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
        ],
    )
}

/// 찾은 첫 글꼴을 가장 낮은 순서로 더한다. 기본 글꼴에 없는 글자만 이 글꼴에서 가져온다.
fn add_first(context: &egui::Context, name: &str, paths: Vec<PathBuf>) -> bool {
    let Some(bytes) = paths.into_iter().find_map(|path| std::fs::read(path).ok()) else {
        return false;
    };
    let family = |family| InsertFontFamily { family, priority: FontPriority::Lowest };
    context.add_font(FontInsert::new(
        name,
        egui::FontData::from_owned(bytes),
        vec![family(egui::FontFamily::Proportional), family(egui::FontFamily::Monospace)],
    ));
    true
}

/// 일본어와 한글 글꼴을 찾아 더한다. 못 찾으면 그 글자가 네모로 보인다.
pub fn install(context: &egui::Context) {
    if !add_first(context, "japanese", japanese_candidates()) {
        eprintln!("일본어 글꼴을 찾지 못했습니다. 일본어가 네모로 보일 수 있습니다.");
    }
    if !add_first(context, "korean", korean_candidates()) {
        eprintln!("한글 글꼴을 찾지 못했습니다. 한글이 네모로 보일 수 있습니다.");
    }
}
