//! 부트로더와 주고받는 값, 그리고 플래시에 쓰는 순서.
//!
//! 키맵, 커스텀 매크로, 듀얼 액션은 플래시에 있어서 펌웨어가 스스로 고치지 못한다. 키보드를
//! 부트로더로 넘긴 뒤, 부트로더에게 페이지 단위로 쓰게 한다.
//!
//! 이 키보드의 부트로더는 obdev.at 의 bootloadHID 에 명령을 더한 것이다. 소스는 없다.
//! 아래 내용은 bootloadHID 의 공개된 형식과, 예전 도구 `gbmgr.exe` 가 보내는 바이트를
//! 실행 파일에서 읽어 낸 것이다.
//!
//! - 읽기, 리포트 ID 1: `[1, 페이지 크기 2바이트, 플래시 크기 4바이트]`
//! - 쓰기, 리포트 ID 2: `[2, 주소 3바이트, 데이터 128바이트]`. 한 번에 한 페이지를 지우고 쓴다.
//! - 쓰기, 리포트 ID 1: 둘째 바이트가 명령이다. `command` 모듈 참고.
//!
//! **리포트 ID 1 쓰기의 둘째 바이트를 조심해야 한다.** `0xFE` 는 EEPROM 전체를 지운다.
//! 그래서 이 모듈은 리포트 ID 1 쓰기를 두 가지 형태로만 만든다.
//!
//! 부트로더는 플래시를 읽어 주지 않는다. 쓴 내용은 펌웨어로 돌아온 뒤에 읽어서 확인한다.

use std::fmt;

use crate::layout::{BoardLayout, BOOTLOADER_ADDRESS};
use crate::transport::FeatureTransport;

/// 부트로더의 USB 벤더 ID 와 제품 ID. obdev.at 이 공유용으로 내놓은 번호라서 다른 장치도 쓴다.
pub const VENDOR_ID: u16 = 0x16C0;
pub const PRODUCT_ID: u16 = 0x05DF;
/// 부트로더가 알려 주는 제품 이름. ID 가 같은 다른 장치와 가르는 데 쓴다.
pub const PRODUCT_NAME: &str = "HIDBoot";

/// 플래시 한 페이지의 크기. (ATmega32A 의 `SPM_PAGESIZE`)
pub const PAGE_SIZE: usize = 128;
/// 플래시 전체 크기. (ATmega32A)
pub const FLASH_SIZE: u32 = 32768;

/// 장치 정보를 읽고 명령을 보내는 리포트 ID.
pub const REPORT_ID_INFO: u8 = 1;
/// 페이지를 쓰는 리포트 ID.
pub const REPORT_ID_PAGE: u8 = 2;

/// 장치 정보를 읽을 때의 요청 길이. `gbmgr` 과 같은 값이다.
pub const INFO_GET_LENGTH: usize = 132;
/// 장치 정보의 길이. 리포트 ID 를 포함한다.
pub const INFO_SIZE: usize = 7;
/// 명령 하나의 길이. 리포트 ID 를 포함한다.
pub const COMMAND_SIZE: usize = 7;
/// 페이지 쓰기 한 번의 길이. 리포트 ID 1바이트, 주소 3바이트, 데이터 128바이트다.
pub const PAGE_REPORT_SIZE: usize = 4 + PAGE_SIZE;

/// 펌웨어에 "부트로더로 넘어가라"고 할 때 셋째 바이트에 넣는 값.
///
/// 이 값이 `0xFF` 이면 펌웨어가 EEPROM 1번 바이트에 0 을 쓰고 재시작한다. 부트로더는 그 표시를
/// 보고 머문다. 다른 값이면 표시 없이 재시작만 해서 곧바로 펌웨어로 돌아온다.
/// (`vusb.c` 의 `OPTION_INDEX_BOOTLOADER`, `gbmgr` 의 `-bootloader` 와 `-reset`)
pub const ENTER_AND_STAY: u8 = 0xFF;

/// 리포트 ID 1 쓰기의 둘째 바이트. `gbmgr` 이 보내는 값이다.
pub mod command {
    /// 펌웨어로 돌아간다. 예전 클라이언트의 "Set Keyboard" 버튼이 보내는 값이다.
    pub const LEAVE: u8 = 0x01;
    /// EEPROM 한 바이트를 쓴다. 이 프로그램은 보내지 않는다.
    pub const WRITE_EEPROM: u8 = 0xFD;
    /// EEPROM 전체를 지운다. 이 프로그램은 보내지 않는다.
    pub const CLEAR_EEPROM: u8 = 0xFE;
    /// RGB LED 개수를 기본값으로 돌린다. 이 프로그램은 보내지 않는다.
    pub const CLEAR_LED_COUNT: u8 = 0xFF;

    /// 이 프로그램이 절대 보내면 안 되는 값.
    pub const FORBIDDEN: [u8; 3] = [WRITE_EEPROM, CLEAR_EEPROM, CLEAR_LED_COUNT];
}

/// 부트로더가 알려 주는 장치 정보.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootInfo {
    pub page_size: usize,
    pub flash_size: u32,
}

impl BootInfo {
    /// 리포트 ID 1 을 읽은 응답에서 만든다.
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < INFO_SIZE || data[0] != REPORT_ID_INFO {
            return None;
        }
        Some(BootInfo {
            page_size: usize::from(u16::from_le_bytes([data[1], data[2]])),
            flash_size: u32::from_le_bytes([data[3], data[4], data[5], data[6]]),
        })
    }

    /// 이 프로그램이 아는 부트로더(ATmega32A)인가.
    pub fn is_expected(&self) -> bool {
        self.page_size == PAGE_SIZE && self.flash_size == FLASH_SIZE
    }
}

/// 플래시 한 페이지에 쓸 내용.
#[derive(Clone, PartialEq, Eq)]
pub struct Page {
    pub address: u32,
    pub data: [u8; PAGE_SIZE],
}

impl fmt::Debug for Page {
    /// 내용은 보여 주지 않는다. 매크로가 들어 있을 수 있다.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Page {{ address: 0x{:04X} }}", self.address)
    }
}

impl Page {
    /// 키보드에 보낼 132바이트.
    pub fn report(&self) -> [u8; PAGE_REPORT_SIZE] {
        let mut report = [0u8; PAGE_REPORT_SIZE];
        report[0] = REPORT_ID_PAGE;
        report[1..4].copy_from_slice(&self.address.to_le_bytes()[..3]);
        report[4..].copy_from_slice(&self.data);
        report
    }
}

/// 플래시 쓰기를 하지 못한 이유.
#[derive(Debug)]
pub enum FlashError<E> {
    /// 통신이 실패했다.
    Transport(E),
    /// 장치 정보를 해석하지 못했다. 부트로더가 아닌 다른 장치일 수 있다.
    NoInfo,
    /// 페이지 크기나 플래시 크기가 이 프로그램이 아는 값과 다르다. 아무것도 쓰지 않았다.
    UnexpectedDevice(BootInfo),
    /// 영역의 시작 주소가 페이지 경계가 아니다.
    NotPageAligned { address: u32 },
    /// 쓰면 안 되는 주소다. 펌웨어 코드이거나 부트로더다. 아무것도 쓰지 않았다.
    OutsideDataArea { address: u32 },
    /// 지금 내용과 새 내용의 길이가 다르다.
    LengthMismatch { current: usize, wanted: usize },
    /// 쓸 페이지가 없다.
    NothingToWrite,
}

impl<E: fmt::Display> fmt::Display for FlashError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FlashError::Transport(error) => write!(f, "{error}"),
            FlashError::NoInfo => write!(f, "부트로더의 장치 정보를 읽지 못했습니다"),
            FlashError::UnexpectedDevice(info) => write!(
                f,
                "이 프로그램이 아는 부트로더가 아닙니다 (페이지 {}바이트, 플래시 {}바이트). 아무것도 쓰지 않았습니다",
                info.page_size, info.flash_size
            ),
            FlashError::NotPageAligned { address } => {
                write!(f, "주소 0x{address:04X} 는 페이지 경계가 아닙니다")
            }
            FlashError::OutsideDataArea { address } => write!(
                f,
                "주소 0x{address:04X} 는 설정이 저장되는 영역이 아닙니다. 아무것도 쓰지 않았습니다"
            ),
            FlashError::LengthMismatch { current, wanted } => {
                write!(f, "지금 내용({current}바이트)과 새 내용({wanted}바이트)의 길이가 다릅니다")
            }
            FlashError::NothingToWrite => write!(f, "쓸 페이지가 없습니다"),
        }
    }
}

impl<E: fmt::Debug + fmt::Display> std::error::Error for FlashError<E> {}

/// 영역 하나를 페이지로 나눈다. 마지막 페이지의 남는 자리는 `0xFF`(지워진 플래시의 값)로 둔다.
///
/// 예전 클라이언트도 남는 자리를 `0xFF` 로 썼다.
pub fn pages_for<E>(address: u32, data: &[u8]) -> Result<Vec<Page>, FlashError<E>> {
    if address as usize % PAGE_SIZE != 0 {
        return Err(FlashError::NotPageAligned { address });
    }
    Ok(data
        .chunks(PAGE_SIZE)
        .enumerate()
        .map(|(index, chunk)| {
            let mut page = Page { address: address + (index * PAGE_SIZE) as u32, data: [0xFF; PAGE_SIZE] };
            page.data[..chunk.len()].copy_from_slice(chunk);
            page
        })
        .collect())
}

/// 영역 하나를 쓰는 계획.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashPlan {
    /// 영역 전체의 페이지.
    pub pages: Vec<Page>,
    /// 지금 내용과 다른 페이지의 번호(`pages` 안에서의 위치).
    pub changed: Vec<usize>,
}

impl FlashPlan {
    /// 지금 내용 `current` 를 `wanted` 로 바꾸는 계획을 세운다. 둘의 길이는 같아야 한다.
    pub fn new<E>(address: u32, current: &[u8], wanted: &[u8]) -> Result<Self, FlashError<E>> {
        if current.len() != wanted.len() {
            return Err(FlashError::LengthMismatch { current: current.len(), wanted: wanted.len() });
        }
        let pages = pages_for(address, wanted)?;
        let changed = current
            .chunks(PAGE_SIZE)
            .zip(wanted.chunks(PAGE_SIZE))
            .enumerate()
            .filter(|(_, (old, new))| old != new)
            .map(|(index, _)| index)
            .collect();
        Ok(FlashPlan { pages, changed })
    }

    /// 쓸 페이지. `all` 이 참이면 바뀌지 않은 페이지도 포함한다.
    pub fn pages_to_write(&self, all: bool) -> Vec<Page> {
        if all {
            self.pages.clone()
        } else {
            self.changed.iter().map(|&index| self.pages[index].clone()).collect()
        }
    }
}

/// 이 페이지에 써도 되는지 본다.
///
/// 설정이 저장되는 영역(듀얼 액션의 시작부터 부트로더 바로 앞까지)만 허락한다. 그 아래는
/// 펌웨어 코드이고, 그 위는 부트로더다.
pub fn check_page<E>(layout: &BoardLayout, page: &Page) -> Result<(), FlashError<E>> {
    let address = page.address;
    if address as usize % PAGE_SIZE != 0 {
        return Err(FlashError::NotPageAligned { address });
    }
    let end = address + PAGE_SIZE as u32;
    if address < layout.data_area_start() || end > BOOTLOADER_ADDRESS {
        return Err(FlashError::OutsideDataArea { address });
    }
    Ok(())
}

/// 통로 하나를 통해 부트로더와 이야기한다.
pub struct Bootloader<T: FeatureTransport> {
    transport: T,
}

impl<T: FeatureTransport> Bootloader<T> {
    pub fn new(transport: T) -> Self {
        Bootloader { transport }
    }

    /// 페이지 크기와 플래시 크기를 읽는다.
    pub fn read_info(&self) -> Result<BootInfo, FlashError<T::Error>> {
        let data = self
            .transport
            .get_feature(REPORT_ID_INFO, INFO_GET_LENGTH)
            .map_err(FlashError::Transport)?;
        BootInfo::parse(&data).ok_or(FlashError::NoInfo)
    }

    /// 페이지들을 차례로 쓴다.
    ///
    /// 보내기 전에 장치 정보와 모든 페이지의 주소를 먼저 본다. 하나라도 맞지 않으면 아무것도
    /// 쓰지 않는다. `progress` 는 페이지 하나를 쓸 때마다 (쓴 수, 전체 수)로 불린다.
    pub fn write_pages(
        &self,
        layout: &BoardLayout,
        pages: &[Page],
        mut progress: impl FnMut(usize, usize),
    ) -> Result<(), FlashError<T::Error>> {
        if pages.is_empty() {
            return Err(FlashError::NothingToWrite);
        }
        let info = self.read_info()?;
        if !info.is_expected() {
            return Err(FlashError::UnexpectedDevice(info));
        }
        for page in pages {
            check_page(layout, page)?;
        }
        for (index, page) in pages.iter().enumerate() {
            self.transport.set_feature(&page.report()).map_err(FlashError::Transport)?;
            progress(index + 1, pages.len());
        }
        Ok(())
    }

    /// 페이지를 쓴 뒤에 펌웨어로 돌아간다.
    ///
    /// bootloadHID 와 `gbmgr` 이 쓰는 형태 그대로다. 마지막으로 보낸 페이지 리포트의 앞 7바이트에서
    /// 리포트 ID 만 1 로 바꾼 것이다. 둘째 바이트는 페이지 주소의 아래 바이트라서 항상 `0x00`
    /// 이나 `0x80` 이고, 금지된 명령 값과 겹치지 않는다.
    ///
    /// 키보드가 응답하기 전에 재시작하면 이 요청은 실패로 돌아온다. 실패해도 문제가 아니다.
    pub fn leave_after(&self, last: &Page) -> Result<(), T::Error> {
        self.transport.set_feature(&leave_after_report(last))
    }

    /// 아무것도 쓰지 않고 펌웨어로 돌아간다. 예전 클라이언트의 "Set Keyboard" 와 같은 명령이다.
    pub fn leave(&self) -> Result<(), T::Error> {
        self.transport.set_feature(&leave_report())
    }
}

/// `Bootloader::leave_after` 가 보내는 7바이트.
pub fn leave_after_report(last: &Page) -> [u8; COMMAND_SIZE] {
    let page_report = last.report();
    let mut report = [0u8; COMMAND_SIZE];
    report.copy_from_slice(&page_report[..COMMAND_SIZE]);
    report[0] = REPORT_ID_INFO;
    report
}

/// `Bootloader::leave` 가 보내는 7바이트.
pub fn leave_report() -> [u8; COMMAND_SIZE] {
    [REPORT_ID_INFO, command::LEAVE, 0, 0, 0, 0, 0]
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::*;
    use crate::device_info::FirmwareKind;

    type Plain = FlashError<Infallible>;

    fn gb() -> BoardLayout {
        BoardLayout::for_firmware(FirmwareKind::Gb).unwrap()
    }

    #[test]
    fn info_is_little_endian() {
        let info = BootInfo::parse(&[1, 0x80, 0x00, 0x00, 0x80, 0x00, 0x00]).unwrap();

        assert_eq!(info, BootInfo { page_size: 128, flash_size: 32768 });
        assert!(info.is_expected());
    }

    #[test]
    fn info_from_another_device_is_not_accepted() {
        assert_eq!(BootInfo::parse(&[1, 0x80, 0x00]), None);
        assert_eq!(BootInfo::parse(&[2, 0x80, 0x00, 0x00, 0x80, 0x00, 0x00]), None);
        // ATmega328P 의 bootloadHID 는 플래시 크기가 같아도 이 키보드가 아니다. 페이지 크기로 가른다.
        let other = BootInfo::parse(&[1, 0x40, 0x00, 0x00, 0x40, 0x00, 0x00]).unwrap();
        assert!(!other.is_expected());
    }

    #[test]
    fn page_report_layout() {
        let mut page = Page { address: 0x6780, data: [0; PAGE_SIZE] };
        page.data[0] = 0xAB;
        page.data[127] = 0xCD;

        let report = page.report();

        assert_eq!(report.len(), 132);
        assert_eq!(report[..5], [2, 0x80, 0x67, 0x00, 0xAB]);
        assert_eq!(report[131], 0xCD);
    }

    #[test]
    fn keymap_is_four_pages_and_the_tail_is_erased_flash() {
        let layout = gb();
        let keymap = vec![0x11; layout.keymap_size()];

        let pages = pages_for::<Infallible>(layout.keymap_address, &keymap).unwrap();

        let addresses: Vec<u32> = pages.iter().map(|page| page.address).collect();
        assert_eq!(addresses, [0x6600, 0x6680, 0x6700, 0x6780]);
        assert!(pages[3].data[..96].iter().all(|&byte| byte == 0x11));
        assert!(pages[3].data[96..].iter().all(|&byte| byte == 0xFF));
    }

    #[test]
    fn every_region_of_every_board_passes_the_page_check() {
        for kind in [FirmwareKind::Gb, FirmwareKind::Gb4u, FirmwareKind::Gb4uAikon] {
            let layout = BoardLayout::for_firmware(kind).unwrap();
            let regions = [
                (layout.dual_action_address, 128),
                (layout.keymap_address, layout.keymap_size()),
                (layout.custom_macro_address, 12 * 168),
            ];
            for (address, size) in regions {
                for page in pages_for::<Infallible>(address, &vec![0; size]).unwrap() {
                    assert!(check_page::<Infallible>(&layout, &page).is_ok(), "{kind} {page:?}");
                }
            }
        }
    }

    #[test]
    fn custom_macro_ends_exactly_at_the_bootloader() {
        let pages = pages_for::<Infallible>(0x6800, &vec![0; 12 * 168]).unwrap();

        assert_eq!(pages.len(), 16);
        assert_eq!(pages.last().unwrap().address + PAGE_SIZE as u32, BOOTLOADER_ADDRESS);
    }

    #[test]
    fn pages_outside_the_data_area_are_refused() {
        let layout = gb();
        let page = |address: u32| Page { address, data: [0; PAGE_SIZE] };

        // 펌웨어 코드
        assert!(matches!(check_page(&layout, &page(0x0000)), Err(Plain::OutsideDataArea { .. })));
        assert!(matches!(check_page(&layout, &page(0x6500)), Err(Plain::OutsideDataArea { .. })));
        // 부트로더
        assert!(matches!(check_page(&layout, &page(0x7000)), Err(Plain::OutsideDataArea { .. })));
        assert!(matches!(check_page(&layout, &page(0x7F80)), Err(Plain::OutsideDataArea { .. })));
        // 페이지 중간
        assert!(matches!(check_page(&layout, &page(0x6601)), Err(Plain::NotPageAligned { .. })));
        // 허락되는 처음과 끝
        assert!(check_page::<Infallible>(&layout, &page(0x6580)).is_ok());
        assert!(check_page::<Infallible>(&layout, &page(0x6F80)).is_ok());
    }

    #[test]
    fn plan_finds_only_the_pages_that_differ() {
        let current = vec![0x11; 480];
        let mut wanted = current.clone();
        wanted[130] = 0x22; // 둘째 페이지
        wanted[479] = 0x33; // 넷째 페이지

        let plan = FlashPlan::new::<Infallible>(0x6600, &current, &wanted).unwrap();

        assert_eq!(plan.changed, [1, 3]);
        let addresses: Vec<u32> = plan.pages_to_write(false).iter().map(|page| page.address).collect();
        assert_eq!(addresses, [0x6680, 0x6780]);
        assert_eq!(plan.pages_to_write(true).len(), 4);
    }

    #[test]
    fn plan_refuses_data_of_another_length() {
        assert!(matches!(
            FlashPlan::new::<Infallible>(0x6600, &[0; 480], &[0; 544]),
            Err(FlashError::LengthMismatch { current: 480, wanted: 544 })
        ));
    }

    #[test]
    fn leave_reports_never_carry_a_forbidden_command() {
        assert_eq!(leave_report(), [1, 0x01, 0, 0, 0, 0, 0]);
        assert!(!command::FORBIDDEN.contains(&leave_report()[1]));

        // 페이지 주소의 아래 바이트는 0x00 아니면 0x80 이다.
        for address in (0x6480..0x7000).step_by(PAGE_SIZE) {
            let report = leave_after_report(&Page { address, data: [0xFF; PAGE_SIZE] });
            assert_eq!(report[0], REPORT_ID_INFO);
            assert!(report[1] == 0x00 || report[1] == 0x80);
            assert!(!command::FORBIDDEN.contains(&report[1]));
        }
    }

    #[test]
    fn leave_after_matches_what_the_old_tool_sends() {
        let mut page = Page { address: 0x6780, data: [0; PAGE_SIZE] };
        page.data[..3].copy_from_slice(&[0xA1, 0xA2, 0xA3]);

        assert_eq!(leave_after_report(&page), [1, 0x80, 0x67, 0x00, 0xA1, 0xA2, 0xA3]);
    }
}
