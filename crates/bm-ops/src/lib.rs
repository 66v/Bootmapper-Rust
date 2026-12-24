//! 키보드를 찾고, 읽고, 쓰는 일의 순서. 명령줄 도구와 화면 프로그램이 함께 쓴다.
//!
//! `bm-core` 는 한 번의 요청이 어떤 바이트인지를 알고, `bm-hid` 는 그 바이트를 장치에 보낸다.
//! 여기서는 그 둘을 이어서 "키보드를 부트로더로 넘기고, 나타나기를 기다리고, 쓰고, 돌아오기를
//! 기다리고, 다시 읽어 확인한다" 같은 여러 단계짜리 일을 한다.
//!
//! 여기 있는 함수는 화면에 아무것도 쓰지 않는다. 진행 상황은 `Step` 으로 알려 주고, 결과는
//! 값으로 돌려준다. 어떻게 보여 줄지는 부르는 쪽이 정한다.

use std::error::Error;
use std::time::{Duration, Instant};

use bm_core::bootloader::{self, Bootloader, FlashPlan, Page};
use bm_core::layout::{
    CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_SIZE,
};
use bm_core::protocol::{PRODUCT_ID, VENDOR_ID, VENDOR_USAGE_PAGE};
use bm_core::savefile::Region;
use bm_core::{BoardLayout, Keyboard};
use bm_hid::{DeviceEntry, HidDevice, HidError};

pub mod settings;

/// 스레드 사이로 넘길 수 있는 오류.
pub type OpError = Box<dyn Error + Send + Sync>;
pub type OpResult<T> = Result<T, OpError>;

/// 부트로더가 나타나거나 키보드가 돌아오기를 기다리는 시간.
///
/// 부트로더에서 펌웨어로 돌아오는 데 넘패드는 약 10초, 스플릿은 약 26초가 걸렸다.
pub const DEVICE_WAIT: Duration = Duration::from_secs(60);
/// 장치 목록을 다시 보는 간격.
pub const DEVICE_POLL: Duration = Duration::from_millis(300);

/// 연결된 키보드들의 설정용 컬렉션. 순서가 `bm list` 의 번호다.
pub fn keyboards() -> Result<Vec<DeviceEntry>, HidError> {
    Ok(bm_hid::list_devices(VENDOR_ID, PRODUCT_ID)?
        .into_iter()
        .filter(|entry| entry.usage_page == VENDOR_USAGE_PAGE)
        .collect())
}

/// 연결된 부트로더. 벤더 ID 와 제품 ID 가 같은 다른 장치를 제품 이름으로 걸러 낸다.
pub fn bootloaders() -> Result<Vec<DeviceEntry>, HidError> {
    Ok(bm_hid::list_devices(bootloader::VENDOR_ID, bootloader::PRODUCT_ID)?
        .into_iter()
        .filter(|entry| entry.product == bootloader::PRODUCT_NAME)
        .collect())
}

pub fn open_keyboard(entry: &DeviceEntry) -> Result<Keyboard<HidDevice>, HidError> {
    Ok(Keyboard::new(bm_hid::open(entry)?))
}

/// `probe` 가 값을 돌려줄 때까지 기다린다. 시간이 다 되면 `None`.
pub fn wait_for<T>(mut probe: impl FnMut() -> OpResult<Option<T>>) -> OpResult<Option<T>> {
    let deadline = Instant::now() + DEVICE_WAIT;
    loop {
        if let Some(found) = probe()? {
            return Ok(Some(found));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(DEVICE_POLL);
    }
}

/// 부트로더가 하나 나타날 때까지 기다렸다가 연다.
pub fn wait_for_bootloader() -> OpResult<Bootloader<HidDevice>> {
    let entry = wait_for(|| Ok(bootloaders()?.into_iter().next()))?.ok_or(
        "부트로더가 나타나지 않았습니다. 키보드가 그대로 켜져 있으면 아무것도 바뀌지 않은 것입니다. \
         키보드가 사라졌다면 USB 케이블을 뽑았다 꽂은 뒤 부트로더 상태를 확인하세요.",
    )?;
    // 장치가 막 나타난 직후에는 열기가 실패할 수 있어 몇 번 다시 해 본다.
    let device = wait_for(|| Ok(bm_hid::open(&entry).ok()))?
        .ok_or("부트로더를 찾았지만 열지 못했습니다.")?;
    Ok(Bootloader::new(device))
}

/// 경로가 `path` 인 키보드가 돌아와 설정 정보를 읽을 수 있을 때까지 기다렸다가 연다.
pub fn wait_for_keyboard(path: &str) -> OpResult<Keyboard<HidDevice>> {
    wait_for(|| {
        let Some(entry) = keyboards()?.into_iter().find(|entry| entry.path == path) else {
            return Ok(None);
        };
        let Ok(keyboard) = open_keyboard(&entry) else {
            return Ok(None);
        };
        Ok(keyboard.read_info().is_ok().then_some(keyboard))
    })?
    .ok_or_else(|| {
        "키보드가 다시 나타나지 않았습니다. 부트로더 상태로 남아 있으면 \"펌웨어로 되돌리기\"\
         (bm bootloader leave)로 되돌립니다."
            .into()
    })
}

/// 플래시에 있는 설정 하나를 영역 전체 크기로 읽는다. 듀얼 액션은 128바이트다.
pub fn read_flash_region(
    keyboard: &Keyboard<HidDevice>,
    layout: &BoardLayout,
    region: Region,
) -> OpResult<Vec<u8>> {
    Ok(match region {
        Region::Keymap => keyboard.read_keymap(layout)?,
        Region::CustomMacro => {
            let mut all = Vec::with_capacity(CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE);
            for index in 0..CUSTOM_MACRO_COUNT {
                all.extend(keyboard.read_custom_macro(index)?);
            }
            all
        }
        Region::DualAction => keyboard.read_dual_action()?,
    })
}

/// 키보드의 퀵 매크로 12칸을 읽는다.
///
/// 칸마다 76바이트로 맞춰 이어 붙이고, 키보드가 실제로 돌려준 한 칸의 크기를 함께 돌려준다.
pub fn read_quick_macros(keyboard: &Keyboard<HidDevice>) -> OpResult<(Vec<u8>, usize)> {
    let with_extra = keyboard.read_info()?.has_quick_macro_extra();
    let mut slot_size = QUICK_MACRO_SIZE;
    let mut all = Vec::with_capacity(QUICK_MACRO_COUNT * QUICK_MACRO_SIZE);
    for index in 0..QUICK_MACRO_COUNT {
        let mut slot = keyboard.read_quick_macro(index, with_extra)?;
        slot_size = slot.len();
        slot.resize(QUICK_MACRO_SIZE, 0);
        all.extend(slot);
    }
    Ok((all, slot_size))
}

/// 플래시 영역 하나를 바꾸는 일. 키보드에 쓰기 전에 무엇이 바뀌는지 볼 수 있다.
#[derive(Debug, Clone)]
pub struct FlashJob {
    /// 대상 키보드의 장치 경로. 다 쓴 뒤 이 경로로 키보드가 돌아오기를 기다린다.
    pub path: String,
    pub layout: BoardLayout,
    pub region: Region,
    /// 키보드에 지금 있는 내용. 영역 전체 크기다.
    pub current: Vec<u8>,
    /// 쓰고 나면 있어야 할 내용. 영역 전체 크기다.
    pub wanted: Vec<u8>,
    pub plan: FlashPlan,
}

impl FlashJob {
    /// 키보드에서 지금 내용을 읽어, `data` 로 바꾸는 계획을 세운다. 키보드에는 쓰지 않는다.
    ///
    /// `data` 가 영역보다 짧으면(듀얼 액션 파일은 48바이트, 영역은 128바이트) 뒷부분은 지금 값을
    /// 그대로 둔다.
    pub fn prepare(
        entry: &DeviceEntry,
        keyboard: &Keyboard<HidDevice>,
        layout: BoardLayout,
        region: Region,
        data: &[u8],
    ) -> OpResult<Self> {
        // 2.0.0 보다 낮은 펌웨어는 칸 이어 쓰기 표를 키로 보고 재생한다.
        if region == Region::CustomMacro && bm_core::macros::uses_custom_chain(data) {
            let info = keyboard.read_info()?;
            if !info.has_custom_macro_chain() {
                let (major, minor, patch) = info.version;
                return Err(format!(
                    "커스텀 매크로의 칸 이어 쓰기는 펌웨어 2.0.0 부터 됩니다. 이 키보드는 {major}.{minor}.{patch} 입니다."
                )
                .into());
            }
        }
        let current = read_flash_region(keyboard, &layout, region)?;
        if data.len() > current.len() {
            return Err(format!(
                "{region} 데이터가 {}바이트인데 키보드의 영역은 {}바이트입니다.",
                data.len(),
                current.len()
            )
            .into());
        }
        let mut wanted = current.clone();
        wanted[..data.len()].copy_from_slice(data);

        let plan = FlashPlan::new::<HidError>(region.address(&layout), &current, &wanted)?;
        for page in &plan.pages {
            bootloader::check_page::<HidError>(&layout, page)?;
        }
        Ok(FlashJob { path: entry.path.clone(), layout, region, current, wanted, plan })
    }

    /// 지금 내용과 새 내용이 같은가.
    pub fn is_unchanged(&self) -> bool {
        self.plan.changed.is_empty()
    }
}

/// 플래시에 쓰는 동안의 진행 상황.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    WaitingForBootloader,
    BootloaderAppeared { after: Duration },
    Writing { pages: usize },
    PageWritten { done: usize, total: usize },
    WaitingForKeyboard,
    KeyboardReturned { after: Duration },
    /// 펌웨어로 돌아가라는 요청이 실패로 돌아왔다. 키보드가 먼저 재시작하면 생기는 일이고 문제가 아니다.
    LeaveRequestFailed { reason: String },
}

/// 키보드가 부트로더 상태로 남았을 때 덧붙이는 안내.
pub const STILL_IN_BOOTLOADER: &str = "키보드는 지금 부트로더 상태입니다. 펌웨어로 되돌린 뒤(bm bootloader leave) \
     같은 내용을 다시 올리세요. 되돌린 키보드에는 일부만 바뀐 내용이 들어 있을 수 있습니다.";

/// 계획대로 플래시에 쓰고, 펌웨어로 돌아와 다시 읽어서 확인한다.
///
/// `all_pages` 가 참이면 바뀌지 않은 페이지도 다시 쓴다. 쓸 페이지가 없으면 아무 일도 하지 않고
/// `Ok(false)` 를 돌려준다. 쓰고 확인까지 끝나면 `Ok(true)` 다.
pub fn run_flash(
    job: &FlashJob,
    all_pages: bool,
    report: &mut dyn FnMut(Step),
) -> OpResult<bool> {
    run_flash_many(std::slice::from_ref(job), all_pages, report).map(|pages| pages > 0)
}

/// 여러 계획의 쓸 페이지를 주소 순서로 모은다. 두 계획이 같은 페이지를 쓰면 오류다.
fn combined_pages(plans: &[&FlashPlan], all_pages: bool) -> OpResult<Vec<Page>> {
    let mut pages: Vec<Page> = plans.iter().flat_map(|plan| plan.pages_to_write(all_pages)).collect();
    pages.sort_by_key(|page| page.address);
    if pages.windows(2).any(|pair| pair[0].address == pair[1].address) {
        return Err("두 영역이 같은 플래시 페이지를 씁니다. 따로 올리세요.".into());
    }
    Ok(pages)
}

/// 같은 키보드의 여러 플래시 영역(키맵, 듀얼 액션, 커스텀 매크로)을 부트로더에 한 번만 들어가서 쓴다.
///
/// 영역마다 따로 올리면 영역 수만큼 키보드가 재시작하고, 한 번에 10~30초씩 기다려야 한다.
/// 세 영역은 페이지 단위로 나뉘어 있어 페이지가 겹치지 않는다. 겹치면 쓰지 않고 오류를 돌려준다.
/// 다 쓴 뒤 펌웨어로 돌아와 모든 영역을 다시 읽어 확인한다. 쓴 페이지 수를 돌려준다(0 이면 쓰지 않음).
pub fn run_flash_many(
    jobs: &[FlashJob],
    all_pages: bool,
    report: &mut dyn FnMut(Step),
) -> OpResult<usize> {
    let Some(first) = jobs.first() else {
        return Ok(0);
    };
    if jobs.iter().any(|job| job.path != first.path || job.layout != first.layout) {
        return Err("한 번에 올리는 영역은 모두 같은 키보드의 것이어야 합니다.".into());
    }
    let plans: Vec<&FlashPlan> = jobs.iter().map(|job| &job.plan).collect();
    let pages = combined_pages(&plans, all_pages)?;
    let Some(last) = pages.last() else {
        return Ok(0);
    };
    let (path, layout) = (&first.path, &first.layout);
    if !bootloaders()?.is_empty() {
        return Err("이미 부트로더 상태인 키보드가 있습니다. 먼저 펌웨어로 되돌리세요.".into());
    }
    let entry = keyboards()?
        .into_iter()
        .find(|entry| &entry.path == path)
        .ok_or("키보드를 찾지 못했습니다. 연결을 확인하세요.")?;
    let keyboard = open_keyboard(&entry)?;
    // 계획을 세운 뒤에 키보드의 내용이 바뀌었으면 계획이 맞지 않는다.
    for job in jobs {
        if read_flash_region(&keyboard, layout, job.region)? != job.current {
            return Err("계획을 세운 뒤에 키보드의 내용이 바뀌었습니다. 다시 읽은 뒤 올리세요.".into());
        }
    }

    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 부트로더가 나타나는지로 판단한다.
    let _ = keyboard.enter_bootloader();
    drop(keyboard);
    report(Step::WaitingForBootloader);
    let started = Instant::now();
    let boot = wait_for_bootloader()?;
    report(Step::BootloaderAppeared { after: started.elapsed() });

    report(Step::Writing { pages: pages.len() });
    let written = boot.write_pages(layout, &pages, |done, total| {
        report(Step::PageWritten { done, total })
    });
    if let Err(error) = written {
        return Err(format!("{error}\n{STILL_IN_BOOTLOADER}").into());
    }
    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 키보드가 돌아오는지로 판단한다.
    let left = boot.leave_after(last);
    drop(boot);

    report(Step::WaitingForKeyboard);
    let started = Instant::now();
    let keyboard = wait_for_keyboard(path)?;
    report(Step::KeyboardReturned { after: started.elapsed() });
    if let Err(error) = left {
        report(Step::LeaveRequestFailed { reason: error.to_string() });
    }

    for job in jobs {
        if read_flash_region(&keyboard, layout, job.region)? != job.wanted {
            return Err(format!(
                "썼지만 키보드에서 다시 읽은 {} 이(가) 올린 내용과 다릅니다. 다시 올리세요.",
                job.region
            )
            .into());
        }
    }
    Ok(pages.len())
}

/// 부트로더 상태인 키보드를 펌웨어로 되돌린다. 플래시에는 쓰지 않는다.
pub fn leave_bootloader() -> OpResult<()> {
    let found = bootloaders()?;
    let entry = match found.as_slice() {
        [] => return Err("부트로더 상태인 키보드가 없습니다.".into()),
        [entry] => entry,
        _ => return Err("부트로더 상태인 키보드가 여러 대입니다. 한 대만 남기고 다시 하세요.".into()),
    };
    let before = keyboards()?.len();
    // 키보드가 응답하기 전에 재시작하면 실패로 돌아온다. 키보드가 돌아오는지로 판단한다.
    let _ = Bootloader::new(bm_hid::open(entry)?).leave();
    let returned =
        wait_for(|| Ok((bootloaders()?.is_empty() && keyboards()?.len() > before).then_some(())))?;
    returned.ok_or_else(|| {
        "키보드가 펌웨어로 돌아오지 않았습니다. USB 케이블을 뽑았다 꽂은 뒤 다시 확인하세요.".into()
    })
}

/// 키보드와 `data` 의 퀵 매크로가 다른 칸의 번호(0부터).
pub fn quick_macro_differences(current: &[u8], data: &[u8]) -> Vec<usize> {
    current
        .chunks(QUICK_MACRO_SIZE)
        .zip(data.chunks(QUICK_MACRO_SIZE))
        .enumerate()
        .filter(|(_, (on_keyboard, wanted))| on_keyboard != wanted)
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `address` 부터 `pages` 페이지짜리 영역에서 `changed` 번째 페이지만 바뀌는 계획.
    fn plan(address: u32, pages: usize, changed: &[usize]) -> FlashPlan {
        let size = pages * bootloader::PAGE_SIZE;
        let current = vec![0u8; size];
        let mut wanted = current.clone();
        for &page in changed {
            wanted[page * bootloader::PAGE_SIZE] = 1;
        }
        FlashPlan::new::<HidError>(address, &current, &wanted).unwrap()
    }

    #[test]
    fn combined_pages_are_sorted_by_address_across_regions() {
        // 커스텀 매크로(0x6800) 를 먼저 넣어도 듀얼 액션(0x6580), 키맵(0x6600) 이 앞에 온다.
        let custom = plan(0x6800, 4, &[2]);
        let dual = plan(0x6580, 1, &[0]);
        let keymap = plan(0x6600, 2, &[1]);
        let pages = combined_pages(&[&custom, &dual, &keymap], false).unwrap();
        let addresses: Vec<u32> = pages.iter().map(|page| page.address).collect();
        assert_eq!(addresses, [0x6580, 0x6680, 0x6900]);
        // 바뀐 것이 없으면 쓸 페이지도 없다.
        assert!(combined_pages(&[&plan(0x6800, 2, &[])], false).unwrap().is_empty());
    }

    #[test]
    fn combined_pages_refuse_two_plans_writing_the_same_page() {
        let one = plan(0x6600, 1, &[0]);
        let two = plan(0x6600, 1, &[0]);
        assert!(combined_pages(&[&one, &two], false).is_err());
    }

    #[test]
    fn quick_macro_differences_are_reported_by_slot() {
        let current = vec![0u8; QUICK_MACRO_COUNT * QUICK_MACRO_SIZE];
        let mut wanted = current.clone();
        wanted[QUICK_MACRO_SIZE * 2 + 5] = 1;
        wanted[QUICK_MACRO_SIZE * 11 + 75] = 1;

        assert_eq!(quick_macro_differences(&current, &wanted), [2, 11]);
        assert!(quick_macro_differences(&current, &current).is_empty());
    }
}
