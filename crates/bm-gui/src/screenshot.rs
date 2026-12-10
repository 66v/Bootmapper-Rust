//! 화면을 그림 파일로 남기는 기능. 개발할 때 화면이 어떻게 보이는지 확인하는 데 쓴다.
//!
//! 환경 변수 `BM_GUI_SCREENSHOT` 에 PNG 파일 경로를 주고 실행하면, 키보드의 설정을 다 읽은 뒤
//! 화면을 그 파일로 저장하고 프로그램을 끝낸다. `BM_GUI_TAB` 으로 처음 보일 탭을 고른다
//! (`options` 또는 `keymap`). 환경 변수가 없으면 아무 일도 하지 않는다.
//!
//! 키맵 탭을 손으로 누르지 않고 확인할 때는 다음을 함께 준다.
//!
//! - `BM_GUI_DEMO_EDIT=레이어,칸,키번호` : 그 칸을 고르고 값을 넣은 것처럼 만든다.
//! - `BM_GUI_DEMO_CONFIRM=1` : 올리기 전에 묻는 창을 띄운 채로 찍는다.
//! - `BM_GUI_DEMO_UPLOAD=1` : 고친 키맵을 **실제로 키보드에 올린 뒤에** 찍는다.

use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

/// 설정을 다 읽은 뒤 이만큼 더 그린 다음에 찍는다. 화면이 자리를 잡을 시간이다.
const SETTLE_FRAMES: u32 = 20;

/// 찍기 전에 화면에 해 둘 일.
#[derive(Debug, Clone, Copy)]
pub struct DemoEdit {
    pub layer: usize,
    pub cell: usize,
    pub key: u8,
    pub confirm: bool,
    pub upload: bool,
}

fn demo_from_environment() -> Option<DemoEdit> {
    let text = std::env::var("BM_GUI_DEMO_EDIT").ok()?;
    let mut numbers = text.split(',').map(|word| word.trim().parse::<usize>());
    let layer = numbers.next()?.ok()?;
    let cell = numbers.next()?.ok()?;
    let key = u8::try_from(numbers.next()?.ok()?).ok()?;
    Some(DemoEdit {
        layer,
        cell,
        key,
        confirm: std::env::var_os("BM_GUI_DEMO_CONFIRM").is_some(),
        upload: std::env::var_os("BM_GUI_DEMO_UPLOAD").is_some(),
    })
}

pub struct ScreenshotPlan {
    path: PathBuf,
    pub tab: String,
    demo: Option<DemoEdit>,
    frames_ready: u32,
    requested: bool,
    saved: Arc<AtomicBool>,
}

impl ScreenshotPlan {
    pub fn from_environment() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os("BM_GUI_SCREENSHOT")?);
        Some(ScreenshotPlan {
            path,
            tab: std::env::var("BM_GUI_TAB").unwrap_or_default(),
            demo: demo_from_environment(),
            frames_ready: 0,
            requested: false,
            saved: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 찍기 전에 해 둘 일을 한 번만 꺼낸다.
    pub fn take_demo(&mut self) -> Option<DemoEdit> {
        self.demo.take()
    }

    /// 프레임마다 부른다. `ready` 는 보여 줄 내용이 준비됐는지다.
    pub fn step(&mut self, context: &egui::Context, ready: bool) {
        if self.saved.load(Ordering::Relaxed) {
            context.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // 찍을 때까지 계속 다시 그리게 한다.
        context.request_repaint();
        if !ready || self.requested {
            return;
        }
        self.frames_ready += 1;
        if self.frames_ready < SETTLE_FRAMES {
            return;
        }
        self.requested = true;
        let path = self.path.clone();
        let saved = self.saved.clone();
        let repaint = context.clone();
        context.request_screenshot(move |image| {
            if let Err(error) = save_png(&path, &image) {
                eprintln!("화면을 저장하지 못했습니다: {error}");
            }
            saved.store(true, Ordering::Relaxed);
            repaint.request_repaint();
        });
    }
}

fn save_png(path: &PathBuf, image: &egui::ColorImage) -> Result<(), Box<dyn std::error::Error>> {
    let file = BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, image.width() as u32, image.height() as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(image.as_raw())?;
    Ok(())
}
