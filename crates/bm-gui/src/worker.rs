//! 키보드와 통신하는 일을 화면과 다른 스레드에서 한다.
//!
//! 키보드에 쓰는 일은 길게는 1분까지 걸린다. 화면 스레드에서 하면 그동안 창이 멈춘다.
//! 그래서 화면은 할 일(`Job`)을 줄에 넣기만 하고, 이 스레드가 하나씩 꺼내서 한다.
//!
//! 예전 클라이언트의 두 가지 문제를 여기서 막는다.
//!
//! - 일을 연달아 시키면 뒤의 것이 빠졌다. 여기서는 줄에 넣은 순서대로 모두 한다.
//! - 일이 실패하면 대기창이 닫히지 않았다. 여기서는 어떤 일이든 끝나면 반드시 `Finished` 를
//!   한 번 보낸다. 일을 하다가 프로그램 오류가 나도 보낸다.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Receiver, Sender};

use bm_core::device_info::{DeviceInfo, Rgb};
use bm_core::options::Setting;
use bm_core::savefile::Region;
use bm_core::BoardLayout;
use bm_hid::DeviceEntry;
use bm_ops::settings::KeyboardKey;
use bm_ops::{FlashJob, OpResult, Step};
use eframe::egui;

/// 화면이 시키는 일.
pub enum Job {
    /// 연결된 키보드를 다시 찾는다.
    Refresh,
    /// 키보드 하나의 설정을 모두 읽는다.
    Load { path: String },
    ApplySetting { path: String, setting: Setting },
    WriteRainbow { path: String, colors: [Rgb; 7] },
    /// 플래시에 있는 설정(키맵, 커스텀 매크로, 듀얼 액션)을 부트로더를 거쳐 올린다.
    UploadFlash { path: String, region: Region, data: Vec<u8> },
    /// 퀵 매크로 12칸(칸마다 76바이트)을 올린다.
    UploadQuickMacros { path: String, data: Vec<u8> },
    LeaveBootloader,
}

/// `Job::Refresh` 의 이름. 화면이 이 일의 실패를 다른 일의 실패와 가르는 데 쓴다.
pub const REFRESH_NAME: &str = "키보드 찾기";

impl Job {
    /// 화면에 보여 줄 이름.
    fn name(&self) -> &'static str {
        match self {
            Job::Refresh => REFRESH_NAME,
            Job::Load { .. } => "설정 읽기",
            Job::ApplySetting { .. } => "옵션 바꾸기",
            Job::WriteRainbow { .. } => "무지개 색 바꾸기",
            Job::UploadFlash { region: Region::Keymap, .. } => "키맵 올리기",
            Job::UploadFlash { region: Region::CustomMacro, .. } => "커스텀 매크로 올리기",
            Job::UploadFlash { region: Region::DualAction, .. } => "듀얼 액션 올리기",
            Job::UploadQuickMacros { .. } => "퀵 매크로 올리기",
            Job::LeaveBootloader => "펌웨어로 되돌리기",
        }
    }
}

/// 연결된 키보드 한 대.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    pub path: String,
    /// `ps2avrGB 2.0.0` 처럼 펌웨어 종류와 버전. 정보를 읽지 못했으면 그렇다고 적은 글.
    pub firmware: String,
    /// 이 PC 에 이름을 저장하는 열쇠. 정보를 읽지 못한 키보드는 없다.
    pub key: Option<KeyboardKey>,
}

/// 키보드 한 대에서 읽은 설정.
#[derive(Clone)]
pub struct Loaded {
    pub path: String,
    pub info: DeviceInfo,
    /// 이 프로그램이 모르는 펌웨어면 없다. 그때는 아래 세 가지도 없다.
    pub layout: Option<BoardLayout>,
    pub keymap: Option<Vec<u8>>,
    /// 듀얼 액션 영역 128바이트.
    pub dual_action: Option<Vec<u8>>,
    /// 커스텀 매크로 12칸. 칸마다 168바이트다.
    pub custom_macros: Option<Vec<u8>>,
    /// 퀵 매크로 12칸. 칸마다 76바이트로 맞춘 것이다.
    pub quick_macros: Vec<u8>,
}

/// 일하는 스레드가 화면에 알려 주는 것.
pub enum Event {
    Devices { rows: Vec<DeviceRow>, bootloaders: usize },
    Loaded(Box<Loaded>),
    /// 옵션을 바꾼 뒤의 설정 정보.
    InfoChanged { path: String, info: DeviceInfo },
    Progress(String),
    Finished { job: &'static str, result: Result<String, String> },
}

/// 일하는 스레드와 이어지는 통로.
pub struct Worker {
    jobs: Sender<Job>,
    events: Receiver<Event>,
    /// 줄에 넣었지만 아직 끝나지 않은 일의 수.
    pending: usize,
}

impl Worker {
    pub fn start(context: egui::Context) -> Self {
        let (jobs, job_queue) = channel::<Job>();
        let (event_sender, events) = channel::<Event>();

        std::thread::spawn(move || {
            // 화면이 닫히면 보내는 쪽이 사라져서 이 반복이 끝난다.
            for job in job_queue {
                let name = job.name();
                let emit = |event: Event| {
                    let _ = event_sender.send(event);
                    context.request_repaint();
                };
                let result = catch_unwind(AssertUnwindSafe(|| run(job, &emit)))
                    .unwrap_or_else(|_| Err("프로그램 안에서 오류가 났습니다.".into()));
                emit(Event::Finished { job: name, result: result.map_err(|error| error.to_string()) });
            }
        });
        Worker { jobs, events, pending: 0 }
    }

    pub fn submit(&mut self, job: Job) {
        if self.jobs.send(job).is_ok() {
            self.pending += 1;
        }
    }

    /// 끝나지 않은 일이 있는가.
    pub fn is_busy(&self) -> bool {
        self.pending > 0
    }

    /// 도착한 소식을 모두 꺼낸다.
    pub fn poll(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.events.try_iter().collect();
        for event in &events {
            if matches!(event, Event::Finished { .. }) {
                self.pending = self.pending.saturating_sub(1);
            }
        }
        events
    }
}

fn find(path: &str) -> OpResult<DeviceEntry> {
    bm_ops::keyboards()?
        .into_iter()
        .find(|entry| entry.path == path)
        .ok_or_else(|| "키보드를 찾지 못했습니다. 연결을 확인하고 새로 고침을 누르세요.".into())
}

fn load(path: &str) -> OpResult<Loaded> {
    let keyboard = bm_ops::open_keyboard(&find(path)?)?;
    let info = keyboard.read_info()?;
    let layout = BoardLayout::for_firmware(info.firmware);
    let (keymap, dual_action, custom_macros) = match &layout {
        Some(layout) => (
            Some(bm_ops::read_flash_region(&keyboard, layout, Region::Keymap)?),
            Some(bm_ops::read_flash_region(&keyboard, layout, Region::DualAction)?),
            Some(bm_ops::read_flash_region(&keyboard, layout, Region::CustomMacro)?),
        ),
        None => (None, None, None),
    };
    let (quick_macros, _) = bm_ops::read_quick_macros(&keyboard)?;
    Ok(Loaded { path: path.to_string(), info, layout, keymap, dual_action, custom_macros, quick_macros })
}

/// 일 하나를 한다. 돌려주는 글은 화면 아래에 한 줄로 보인다.
fn run(job: Job, emit: &dyn Fn(Event)) -> OpResult<String> {
    match job {
        Job::Refresh => {
            let mut rows = Vec::new();
            for entry in bm_ops::keyboards()? {
                let (firmware, key) = match bm_ops::open_keyboard(&entry).map(|keyboard| keyboard.read_info()) {
                    Ok(Ok(info)) => {
                        let (major, minor, patch) = info.version;
                        let key = KeyboardKey::new(&entry.serial, info.firmware);
                        (format!("{} {major}.{minor}.{patch}", info.firmware), Some(key))
                    }
                    _ => ("읽지 못한 키보드".to_string(), None),
                };
                rows.push(DeviceRow { path: entry.path, firmware, key });
            }
            let count = rows.len();
            emit(Event::Devices { rows, bootloaders: bm_ops::bootloaders()?.len() });
            Ok(format!("키보드 {count}대를 찾았습니다."))
        }
        Job::Load { path } => {
            emit(Event::Loaded(Box::new(load(&path)?)));
            Ok("설정을 읽었습니다.".into())
        }
        Job::ApplySetting { path, setting } => {
            let info = bm_ops::open_keyboard(&find(&path)?)?.apply_setting(&setting)?;
            emit(Event::InfoChanged { path, info });
            Ok("옵션을 바꿨습니다. 키보드에서 다시 읽어 확인했습니다.".into())
        }
        Job::WriteRainbow { path, colors } => {
            let info = bm_ops::open_keyboard(&find(&path)?)?.write_rainbow(&colors)?;
            emit(Event::InfoChanged { path, info });
            Ok("무지개 색을 바꿨습니다. 키보드에서 다시 읽어 확인했습니다.".into())
        }
        Job::UploadFlash { path, region, data } => {
            let entry = find(&path)?;
            let keyboard = bm_ops::open_keyboard(&entry)?;
            let layout = keyboard.read_layout()?;
            let flash = FlashJob::prepare(&entry, &keyboard, layout, region, &data)?;
            drop(keyboard);
            if flash.is_unchanged() {
                return Ok("키보드에 있는 내용과 이미 같습니다. 쓰지 않았습니다.".into());
            }
            let pages = flash.plan.changed.len();
            bm_ops::run_flash(&flash, false, &mut |step| {
                emit(Event::Progress(describe_step(&step)));
            })?;
            emit(Event::Loaded(Box::new(load(&path)?)));
            Ok(format!("올렸습니다. {pages}페이지를 쓰고, 키보드에서 다시 읽어 확인했습니다."))
        }
        Job::UploadQuickMacros { path, data } => {
            bm_ops::open_keyboard(&find(&path)?)?.write_quick_macros(&data)?;
            emit(Event::Loaded(Box::new(load(&path)?)));
            Ok("올렸습니다. 키보드에서 다시 읽어 12칸이 같은지 확인했습니다.".into())
        }
        Job::LeaveBootloader => {
            emit(Event::Progress("키보드가 다시 켜지기를 기다립니다.".into()));
            bm_ops::leave_bootloader()?;
            Ok("펌웨어로 돌아왔습니다.".into())
        }
    }
}

fn describe_step(step: &Step) -> String {
    match step {
        Step::WaitingForBootloader => "부트로더를 기다립니다.".into(),
        Step::BootloaderAppeared { after } => {
            format!("부트로더가 {:.1}초 만에 나타났습니다.", after.as_secs_f32())
        }
        Step::Writing { pages } => format!("플래시에 씁니다. {pages}페이지"),
        Step::PageWritten { done, total } => format!("플래시에 씁니다. {done}/{total}페이지"),
        Step::WaitingForKeyboard => "키보드가 다시 켜지기를 기다립니다. 30초쯤 걸릴 수 있습니다.".into(),
        Step::KeyboardReturned { after } => {
            format!("키보드가 {:.1}초 만에 돌아왔습니다.", after.as_secs_f32())
        }
        Step::LeaveRequestFailed { .. } => "키보드가 응답보다 먼저 재시작했습니다. 문제가 아닙니다.".into(),
    }
}
