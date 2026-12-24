//! 화면을 그림 파일로 남기는 기능. 개발할 때 화면이 어떻게 보이는지 확인하는 데 쓴다.
//!
//! 환경 변수 `BM_GUI_SCREENSHOT` 에 PNG 파일 경로를 주고 실행하면, 키보드의 설정을 다 읽은 뒤
//! 화면을 그 파일로 저장하고 프로그램을 끝낸다. `BM_GUI_TAB` 으로 처음 보일 탭을 고른다
//! (`options`, `keymap`, `dual`, `macro`, `qmacro`). 환경 변수가 없으면 아무 일도 하지 않는다.
//!
//! 손으로 누르지 않고 확인할 때는 다음 가운데 하나를 함께 준다.
//!
//! - `BM_GUI_DEMO_EDIT=레이어,칸,키번호` : 키맵의 그 칸을 고르고 값을 넣은 것처럼 만든다.
//! - `BM_GUI_DEMO_DUAL=쌍,누르고 있을 때의 키번호,짧게 눌렀을 때의 키번호` : 듀얼 액션 한 쌍을 바꾼다.
//! - `BM_GUI_DEMO_MACRO=칸,글자들` : 보고 있는 매크로 탭의 그 칸을 고르고 글자들로 채운다.
//! - `BM_GUI_DEMO_QFILE=칸,파일` : 퀵 매크로 탭에 그 파일을 연 것처럼 넣고 그 칸을 고른다.
//!   키보드의 내용 대신 만들어 둔 파일로 새 형식 칸을 볼 때 쓴다.
//!
//! - `BM_GUI_DEMO_RENAME=글` : 고른 키보드의 "이름 붙이기" 창을 그 글로 채워 띄운다. 저장하지 않는다.
//! - `BM_GUI_DEMO_ROWS=줄,줄,...` : `BM_GUI_DEMO_MACRO`, `BM_GUI_DEMO_QFILE` 과 함께 쓴다. 매크로 편집
//!   화면에서 그 줄들(1부터)을 골라 둔다. 여러 줄을 고른 모습을 찍을 때 쓴다.
//! - `BM_GUI_DEMO_CYCLE=줄` : `BM_GUI_DEMO_MACRO`, `BM_GUI_DEMO_QFILE` 과 함께 쓴다. 그 줄(1부터)의 동작 칸을
//!   한 번 누른 것처럼 한다. 조합 키를 나누거나 합친 모습을 찍을 때 쓴다.
//! - `BM_GUI_DEMO_CHAIN=1` : `BM_GUI_DEMO_MACRO` 와 함께 쓴다. 펌웨어가 칸 이어 쓰기를 아는 것처럼 하고
//!   그 칸에 "다음 칸을 이어서 재생"을 켠다. 키보드의 펌웨어가 2.0.0 보다 낮아도 그 화면을 찍는다.
//!
//! 그리고 필요하면 아래를 더한다.
//!
//! - `BM_GUI_DEMO_CONFIRM=1` : 올리기 전에 묻는 창을 띄운 채로 찍는다. (키맵만)
//! - `BM_GUI_DEMO_UPLOAD=1` : 고친 내용을 **실제로 키보드에 올린 뒤에** 찍는다.
//! - `BM_GUI_SIZE=가로x세로` : 창 크기. 작은 화면에서 어떻게 보이는지 볼 때 쓴다. 예: `900x560`
//! - `BM_GUI_DEMO_UPLOAD_ALL=[쌍,키번호,키번호]` : 위의 고치기 하나와 함께 쓴다. 올리지 않고 "모두 키보드에 올리기"
//!   확인 창을 띄운다. 값을 적으면 듀얼 액션 한 쌍도 함께 고친다.
//! - `BM_GUI_DEMO_RECOVERY=다시 연결,다시 시작` : 옵션 탭의 자동 복구 기록(펌웨어 2.0.2)을 그 횟수로 보여 준다.
//!   실제 키보드의 횟수가 0 이라 그 줄이 나오지 않을 때 쓴다.
//!
//! 매크로 탭은 칸을 고르지 않으면 내용이 보이지 않는다. `BM_GUI_DEMO_MACRO` 는 그 칸을 준 글자들로
//! 바꾼 뒤에 보여 주므로, 키보드에 있던 내용이 그림에 남지 않는다.

use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

/// 설정을 다 읽은 뒤 이만큼 더 그린 다음에 찍는다. 화면이 자리를 잡을 시간이다.
const SETTLE_FRAMES: u32 = 20;

/// 찍기 전에 화면에 해 둘 일.
#[derive(Debug, Clone)]
pub enum Demo {
    Keymap { layer: usize, cell: usize, key: u8 },
    Dual { pair: usize, compound: u8, alone: u8 },
    Macro { slot: usize, text: String },
    QuickFile { slot: usize, path: String },
    /// 이름 붙이기 창을 그 글로 채워 띄운다. 저장하지는 않는다.
    Rename { text: String },
}

#[derive(Debug, Clone)]
pub struct DemoPlan {
    pub what: Demo,
    pub confirm: bool,
    pub upload: bool,
}

/// `BM_GUI_SIZE` 에 적은 창 크기. 화면을 찍을 때만 쓴다.
pub fn window_size() -> Option<[f32; 2]> {
    std::env::var_os("BM_GUI_SCREENSHOT")?;
    let text = std::env::var("BM_GUI_SIZE").ok()?;
    let (width, height) = text.split_once('x')?;
    Some([width.trim().parse().ok()?, height.trim().parse().ok()?])
}

/// `BM_GUI_DEMO_UPLOAD_ALL` 이 있으면 `Some`. 값에 `쌍,누르고 있을 때의 키번호,짧게 눌렀을 때의 키번호` 를 적으면
/// 듀얼 액션 한 쌍도 함께 고친다. 화면을 찍을 때만 쓴다.
pub fn demo_upload_all() -> Option<Option<(usize, u8, u8)>> {
    std::env::var_os("BM_GUI_SCREENSHOT")?;
    let text = std::env::var("BM_GUI_DEMO_UPLOAD_ALL").ok()?;
    Some(three_numbers(&text).and_then(|[pair, compound, alone]| {
        Some((pair, u8::try_from(compound).ok()?, u8::try_from(alone).ok()?))
    }))
}

/// `BM_GUI_DEMO_RECOVERY` 에 적은 자동 복구 횟수. 화면을 찍을 때만 쓴다.
pub fn demo_recovery() -> Option<bm_core::Recovery> {
    std::env::var_os("BM_GUI_SCREENSHOT")?;
    let text = std::env::var("BM_GUI_DEMO_RECOVERY").ok()?;
    let (stalls, hangs) = text.split_once(',')?;
    Some(bm_core::Recovery {
        stalls: stalls.trim().parse().ok()?,
        hangs: hangs.trim().parse().ok()?,
        reconnects_since_power_on: 0,
        reset_flags: 0,
    })
}

/// 쉼표로 나눈 숫자 세 개를 읽는다.
fn three_numbers(text: &str) -> Option<[usize; 3]> {
    let mut numbers = text.split(',').map(|word| word.trim().parse::<usize>());
    let first = numbers.next()?.ok()?;
    let second = numbers.next()?.ok()?;
    let third = numbers.next()?.ok()?;
    Some([first, second, third])
}

fn demo_from_environment() -> Option<DemoPlan> {
    let what = if let Ok(text) = std::env::var("BM_GUI_DEMO_EDIT") {
        let [layer, cell, key] = three_numbers(&text)?;
        Demo::Keymap { layer, cell, key: u8::try_from(key).ok()? }
    } else if let Ok(text) = std::env::var("BM_GUI_DEMO_DUAL") {
        let [pair, compound, alone] = three_numbers(&text)?;
        Demo::Dual { pair, compound: u8::try_from(compound).ok()?, alone: u8::try_from(alone).ok()? }
    } else if let Ok(text) = std::env::var("BM_GUI_DEMO_QFILE") {
        let (slot, path) = text.split_once(',')?;
        Demo::QuickFile { slot: slot.trim().parse().ok()?, path: path.to_string() }
    } else if let Ok(text) = std::env::var("BM_GUI_DEMO_MACRO") {
        let (slot, text) = text.split_once(',')?;
        Demo::Macro { slot: slot.trim().parse().ok()?, text: text.to_string() }
    } else if let Ok(text) = std::env::var("BM_GUI_DEMO_RENAME") {
        Demo::Rename { text }
    } else {
        return None;
    };
    Some(DemoPlan {
        what,
        confirm: std::env::var_os("BM_GUI_DEMO_CONFIRM").is_some(),
        upload: std::env::var_os("BM_GUI_DEMO_UPLOAD").is_some(),
    })
}

pub struct ScreenshotPlan {
    path: PathBuf,
    pub tab: String,
    demo: Option<DemoPlan>,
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
    pub fn take_demo(&mut self) -> Option<DemoPlan> {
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
