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

use crate::i18n::tr;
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
    /// 고친 탭을 한 번에 올린다. 플래시 영역들은 부트로더에 한 번만 들어가서 쓰고(재시작 한 번),
    /// 키보드가 돌아오면 퀵 매크로를 쓴다.
    UploadAll { path: String, flash: Vec<(Region, Vec<u8>)>, quick_macros: Option<Vec<u8>> },
    LeaveBootloader,
}

impl Job {
    /// 화면에 보여 줄 이름.
    fn name(&self) -> String {
        match self {
            Job::Refresh => tr!("키보드 찾기", "Find keyboards", "キーボード検索"),
            Job::Load { .. } => tr!("설정 읽기", "Read settings", "設定の読み込み"),
            Job::ApplySetting { .. } => tr!("옵션 바꾸기", "Change option", "オプション変更"),
            Job::WriteRainbow { .. } => tr!("무지개 색 바꾸기", "Change rainbow colors", "レインボー色の変更"),
            Job::UploadFlash { region: Region::Keymap, .. } => tr!("키맵 올리기", "Upload keymap", "キーマップ書き込み"),
            Job::UploadFlash { region: Region::CustomMacro, .. } => {
                tr!("커스텀 매크로 올리기", "Upload custom macros", "カスタムマクロ書き込み")
            }
            Job::UploadFlash { region: Region::DualAction, .. } => {
                tr!("듀얼 액션 올리기", "Upload dual actions", "デュアルアクション書き込み")
            }
            Job::UploadQuickMacros { .. } => tr!("퀵 매크로 올리기", "Upload quick macros", "クイックマクロ書き込み"),
            Job::UploadAll { .. } => tr!("모두 올리기", "Upload all", "すべて書き込み"),
            Job::LeaveBootloader => tr!("펌웨어로 되돌리기", "Back to firmware", "ファームウェアに戻す"),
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
    /// 일 하나가 끝났다. `is_refresh` 는 그 일이 `Job::Refresh` 였는지다.
    Finished { job: String, is_refresh: bool, result: Result<String, String> },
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
                let is_refresh = matches!(job, Job::Refresh);
                let emit = |event: Event| {
                    let _ = event_sender.send(event);
                    context.request_repaint();
                };
                let result = catch_unwind(AssertUnwindSafe(|| run(job, &emit)))
                    .unwrap_or_else(|_| {
                        Err(tr!("프로그램 안에서 오류가 났습니다.", "An internal error occurred.", "プログラム内部でエラーが発生しました。")
                            .into())
                    });
                emit(Event::Finished { job: name, is_refresh, result: result.map_err(|error| error.to_string()) });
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
        .ok_or_else(|| {
            tr!(
                "키보드를 찾지 못했습니다. 연결을 확인하고 새로 고침을 누르세요.",
                "Keyboard not found. Check the connection and press Refresh.",
                "キーボードが見つかりません。接続を確認して「再検索」を押してください。"
            )
            .into()
        })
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
                    _ => (tr!("읽지 못한 키보드", "Unreadable keyboard", "読み込めないキーボード"), None),
                };
                rows.push(DeviceRow { path: entry.path, firmware, key });
            }
            let count = rows.len();
            emit(Event::Devices { rows, bootloaders: bm_ops::bootloaders()?.len() });
            Ok(tr!("키보드 {count}대를 찾았습니다.", "Found {count} keyboard(s).", "キーボードを {count} 台見つけました。"))
        }
        Job::Load { path } => {
            emit(Event::Loaded(Box::new(load(&path)?)));
            Ok(tr!("설정을 읽었습니다.", "Settings read.", "設定を読み込みました。"))
        }
        Job::ApplySetting { path, setting } => {
            let info = bm_ops::open_keyboard(&find(&path)?)?.apply_setting(&setting)?;
            emit(Event::InfoChanged { path, info });
            Ok(tr!(
                "옵션을 바꿨습니다. 키보드에서 다시 읽어 확인했습니다.",
                "Option changed and verified by reading it back.",
                "オプションを変更し、読み直して確認しました。"
            ))
        }
        Job::WriteRainbow { path, colors } => {
            let info = bm_ops::open_keyboard(&find(&path)?)?.write_rainbow(&colors)?;
            emit(Event::InfoChanged { path, info });
            Ok(tr!(
                "무지개 색을 바꿨습니다. 키보드에서 다시 읽어 확인했습니다.",
                "Rainbow colors changed and verified by reading them back.",
                "レインボー色を変更し、読み直して確認しました。"
            ))
        }
        Job::UploadFlash { path, region, data } => {
            let entry = find(&path)?;
            let keyboard = bm_ops::open_keyboard(&entry)?;
            let layout = keyboard.read_layout()?;
            let flash = FlashJob::prepare(&entry, &keyboard, layout, region, &data)?;
            drop(keyboard);
            if flash.is_unchanged() {
                return Ok(tr!(
                    "키보드에 있는 내용과 이미 같습니다. 쓰지 않았습니다.",
                    "Already the same as on the keyboard. Nothing was written.",
                    "キーボードの内容と同じです。書き込みませんでした。"
                ));
            }
            let pages = flash.plan.changed.len();
            bm_ops::run_flash(&flash, false, &mut |step| {
                emit(Event::Progress(describe_step(&step)));
            })?;
            emit(Event::Loaded(Box::new(load(&path)?)));
            Ok(tr!(
                "올렸습니다. {pages}페이지를 쓰고, 키보드에서 다시 읽어 확인했습니다.",
                "Uploaded. Wrote {pages} page(s) and verified by reading them back.",
                "書き込みました。{pages} ページを書き込み、読み直して確認しました。"
            ))
        }
        Job::UploadQuickMacros { path, data } => {
            bm_ops::open_keyboard(&find(&path)?)?.write_quick_macros(&data)?;
            emit(Event::Loaded(Box::new(load(&path)?)));
            Ok(tr!(
                "올렸습니다. 키보드에서 다시 읽어 12칸이 같은지 확인했습니다.",
                "Uploaded. Read all 12 slots back and verified them.",
                "書き込みました。12 スロットを読み直して確認しました。"
            ))
        }
        Job::UploadAll { path, flash, quick_macros } => {
            let mut done: Vec<String> = Vec::new();
            if !flash.is_empty() {
                let entry = find(&path)?;
                let keyboard = bm_ops::open_keyboard(&entry)?;
                let layout = keyboard.read_layout()?;
                let mut plans = Vec::new();
                for (region, data) in &flash {
                    let plan = FlashJob::prepare(&entry, &keyboard, layout, *region, data)?;
                    if !plan.is_unchanged() {
                        plans.push(plan);
                    }
                }
                drop(keyboard);
                let pages = bm_ops::run_flash_many(&plans, false, &mut |step| {
                    emit(Event::Progress(describe_step(&step)));
                })?;
                if pages > 0 {
                    let regions = plans.iter().map(|plan| region_name(plan.region)).collect::<Vec<_>>().join(", ");
                    done.push(tr!(
                        "{regions}: {pages}페이지를 쓰고 다시 읽어 확인(재시작 1번)",
                        "{regions}: wrote {pages} page(s) and verified (one restart)",
                        "{regions}: {pages} ページを書き込み確認 (再起動 1 回)"
                    ));
                }
            }
            if let Some(data) = quick_macros {
                emit(Event::Progress(tr!("퀵 매크로를 씁니다.", "Writing quick macros.", "クイックマクロを書き込みます。")));
                bm_ops::open_keyboard(&find(&path)?)?.write_quick_macros(&data)?;
                done.push(tr!(
                    "퀵 매크로: 12칸을 쓰고 다시 읽어 확인",
                    "Quick macros: wrote 12 slots and verified",
                    "クイックマクロ: 12 スロットを書き込み確認"
                ));
            }
            emit(Event::Loaded(Box::new(load(&path)?)));
            if done.is_empty() {
                return Ok(tr!(
                    "키보드에 있는 내용과 이미 같습니다. 쓰지 않았습니다.",
                    "Already the same as on the keyboard. Nothing was written.",
                    "キーボードの内容と同じです。書き込みませんでした。"
                ));
            }
            let summary = done.join(" · ");
            Ok(tr!("모두 올렸습니다. {summary}", "Uploaded all. {summary}", "すべて書き込みました。{summary}"))
        }
        Job::LeaveBootloader => {
            emit(Event::Progress(tr!(
                "키보드가 다시 켜지기를 기다립니다.",
                "Waiting for the keyboard to restart.",
                "キーボードの再起動を待っています。"
            )));
            bm_ops::leave_bootloader()?;
            Ok(tr!("펌웨어로 돌아왔습니다.", "Back in firmware.", "ファームウェアに戻りました。"))
        }
    }
}

/// 플래시 영역의 화면 이름.
pub fn region_name(region: Region) -> String {
    match region {
        Region::Keymap => tr!("키맵", "Keymap", "キーマップ"),
        Region::DualAction => tr!("듀얼 액션", "Dual actions", "デュアルアクション"),
        Region::CustomMacro => tr!("커스텀 매크로", "Custom macros", "カスタムマクロ"),
    }
}

fn describe_step(step: &Step) -> String {
    match step {
        Step::WaitingForBootloader => tr!("부트로더를 기다립니다.", "Waiting for the bootloader.", "ブートローダーを待っています。"),
        Step::BootloaderAppeared { after } => {
            let seconds = after.as_secs_f32();
            tr!(
                "부트로더가 {seconds:.1}초 만에 나타났습니다.",
                "The bootloader appeared after {seconds:.1} s.",
                "ブートローダーが {seconds:.1} 秒で現れました。"
            )
        }
        Step::Writing { pages } => tr!("플래시에 씁니다. {pages}페이지", "Writing flash: {pages} page(s)", "フラッシュに書き込みます: {pages} ページ"),
        Step::PageWritten { done, total } => {
            tr!("플래시에 씁니다. {done}/{total}페이지", "Writing flash: {done}/{total} pages", "フラッシュに書き込みます: {done}/{total} ページ")
        }
        Step::WaitingForKeyboard => tr!(
            "키보드가 다시 켜지기를 기다립니다. 30초쯤 걸릴 수 있습니다.",
            "Waiting for the keyboard to restart. This can take about 30 seconds.",
            "キーボードの再起動を待っています。30 秒ほどかかることがあります。"
        ),
        Step::KeyboardReturned { after } => {
            let seconds = after.as_secs_f32();
            tr!(
                "키보드가 {seconds:.1}초 만에 돌아왔습니다.",
                "The keyboard came back after {seconds:.1} s.",
                "キーボードが {seconds:.1} 秒で戻りました。"
            )
        }
        Step::LeaveRequestFailed { .. } => tr!(
            "키보드가 응답보다 먼저 재시작했습니다. 문제가 아닙니다.",
            "The keyboard restarted before answering. This is not a problem.",
            "キーボードが応答より先に再起動しました。問題ありません。"
        ),
    }
}
