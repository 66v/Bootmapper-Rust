//! 펌웨어 쪽 상수. 출처는 ps2avrU 저장소의 `firmware/ps2avrGB/` 이다.
//!
//! 이 펌웨어는 HID Feature 리포트를 표준과 다르게 쓴다.
//!
//! - 읽기(GET_REPORT)에서는 **요청 길이(wLength)가 명령 번호**다. 길이 100 으로 요청하면
//!   설정 정보를, 121 로 요청하면 키맵 1번 레이어를 돌려준다. (`vusb.c` 의 `usbFunctionSetup`)
//! - 응답 앞에 리포트 ID 가 붙지 않는다. 첫 바이트부터 데이터다.
//! - 쓰기(SET_REPORT)는 8바이트 패킷마다 따로 해석한다. 그래서 **보내는 길이가 정확해야 한다.**
//!   옵션 쓰기 뒤에 0 으로 채운 바이트가 붙으면 부트로더 진입 명령으로 읽힌다.

/// USB 벤더 ID. (`usbconfig.h` 의 `USB_CFG_VENDOR_ID`)
pub const VENDOR_ID: u16 = 0x20A0;
/// USB 제품 ID. GB 와 GB4U 가 같은 값을 쓴다. (`usbconfig.h` 의 `USB_CFG_DEVICE_ID`)
pub const PRODUCT_ID: u16 = 0x422D;

/// 설정용 Feature 리포트가 속한 HID 컬렉션의 usage page. (`vusb.c` 의 `custom_hid_report`)
pub const VENDOR_USAGE_PAGE: u16 = 0xFF00;

/// 옵션 읽기/쓰기용 리포트 ID. (`hardwareconfig.h` 의 `REPORT_ID_INFO`)
pub const REPORT_ID_OPTION: u8 = 1;
/// 무지개 색·퀵 매크로 쓰기용 리포트 ID. (`hardwareconfig.h` 의 `REPORT_ID_BOOT`)
pub const REPORT_ID_BOOT: u8 = 2;

/// 리포트 ID 1 로 읽을 때 쓰는 요청 길이. (`options.h` 의 `OPTION_GET_REPORT_LENGTH_*`)
pub mod get_length {
    /// 설정 정보 53바이트. 읽기만 한다.
    pub const INFO: usize = 100;
    /// 주의: 읽기 요청이지만 **부트매퍼 모드를 켜고 끈다.**
    pub const TOGGLE_BOOTMAPPER: usize = 101;
    /// 듀얼 액션 표 128바이트.
    pub const DUAL_ACTION: usize = 150;
    /// 커스텀 매크로 1번. 12번까지 1씩 늘어난다. 응답은 168바이트.
    pub const CUSTOM_MACRO_1: usize = 168;
    /// 퀵 매크로 1번의 앞 48바이트. 12번까지 1씩 늘어난다.
    pub const QUICK_MACRO_1: usize = 180;
    /// 퀵 매크로 1번의 뒤 28바이트. 12번까지 1씩 늘어난다. (펌웨어 1.5.0 이상)
    pub const QUICK_MACRO_EXTRA_1: usize = 192;
}

/// 설정 정보 응답의 길이. (`options.h` 의 `option_info_t`)
pub const INFO_SIZE: usize = 53;
