//! 펌웨어 쪽 상수. 출처는 ps2avrU 저장소의 `firmware/ps2avrGB/` 이다.
//!
//! 이 펌웨어는 HID Feature 리포트를 표준과 다르게 쓴다.
//!
//! - 읽기(GET_REPORT)에서는 **요청 길이(wLength)가 명령 번호**다. 길이 100 으로 요청하면
//!   설정 정보를, 121 로 요청하면 키맵 1번 레이어를 돌려준다. (`vusb.c` 의 `usbFunctionSetup`)
//! - 응답 앞에 리포트 ID 가 붙지 않는다. 첫 바이트부터 데이터다.
//! - 쓰기(SET_REPORT)는 8바이트 패킷마다 따로 해석한다. 그래서 **보내는 길이가 정확해야 한다.**
//!   옵션 쓰기 뒤에 0 으로 채운 바이트가 붙으면 부트로더 진입 명령으로 읽힌다.
//!   Windows 의 `HidD_SetFeature` 는 8바이트를 그대로 받는다. (넘패드와 스플릿에서 확인)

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

/// 리포트 ID 2 로 읽을 때 쓰는 요청 길이. 데이터를 돌려주지 않고, **바로 다음에 오는
/// 리포트 ID 2 쓰기를 무엇으로 받을지**만 정한다. (`vusb.c` 의 `readyForNext`)
///
/// 퀵 매크로 쓰기의 준비 요청은 읽을 때와 같은 번호(`get_length::QUICK_MACRO_1` 등)를 쓴다.
pub mod ready_length {
    /// 다음 쓰기를 무지개 색 7개로 받는다. (`OPTION_GET_REPORT_LENGTH_RAINBOW`)
    pub const RAINBOW: usize = 133;
}

/// 설정 정보 응답의 길이. (`options.h` 의 `option_info_t`)
pub const INFO_SIZE: usize = 53;

/// 펌웨어가 쓰기 데이터를 나눠 받는 단위. 저속 USB 의 패킷 크기다.
///
/// 펌웨어는 패킷마다 `usbFunctionWrite` 를 따로 부르고, 옵션 쓰기에서는 **패킷마다 둘째
/// 바이트를 옵션 번호로 읽는다.** 그래서 옵션 쓰기는 한 패킷 안에 끝나야 한다.
pub const WRITE_CHUNK_SIZE: usize = 8;

/// 옵션 쓰기(리포트 ID 1) 한 번의 길이. 리포트 ID 1바이트와 데이터 7바이트다.
/// (`custom_hid_report` 의 `REPORT_COUNT (7)`)
pub const OPTION_PACKET_SIZE: usize = 8;

/// 리포트 ID 2 쓰기 한 번의 길이. 리포트 ID 1바이트와 데이터 131바이트다.
/// (`custom_hid_report` 의 `REPORT_COUNT (131)`)
pub const BOOT_REPORT_SIZE: usize = 132;

/// 리포트 ID 2 쓰기에서 실제 데이터가 시작하는 위치. 펌웨어가 앞 2바이트(리포트 ID 와
/// 번호 자리)를 버린다. (`updateQuickMacro` 의 `IsAddressHead`)
pub const BOOT_REPORT_HEADER_SIZE: usize = 2;

/// 리포트 안에서 쓰지 않는 패킷을 채우는 값. 무지개 색 쓰기의 뒷부분에 쓴다.
///
/// 0 으로 채우면 안 된다. 펌웨어는 8바이트 패킷마다 둘째 바이트를 옵션 번호로 읽는데,
/// 옵션 번호 0 은 부트로더 진입 명령이다. 0xFF 는 펌웨어가 모르는 옵션 번호라 아무 일도
/// 하지 않는다.
///
/// 이 값은 펌웨어에만 쓴다. 부트로더에서는 `0xFF` 가 "LED 개수 지우기" 명령이다.
pub const WRITE_PADDING: u8 = 0xFF;

/// 옵션 번호. 쓰기 패킷의 둘째 바이트다. (`options.h` 의 `OPTION_INDEX_*`)
pub mod option_index {
    /// 부트로더로 넘어간다. 옵션을 쓰는 함수로는 보내지 않는다.
    pub const BOOTLOADER: u8 = 0x00;
    /// 부트매퍼 모드를 켜고 끈다. 옵션을 쓰는 함수로는 보내지 않는다.
    pub const BOOTMAPPER: u8 = 0x01;
    /// 무지개 색. 리포트 ID 2 로 준비 요청 뒤에 보낸다.
    pub const COLOR_RAINBOW: u8 = 0x10;
    /// RGB 색 1번. 3번까지 1씩 늘어난다.
    pub const COLOR_1: u8 = 0x11;
    pub const RGB_MODE: u8 = 0x20;
    pub const KEY_EVENT_MODE: u8 = 0x21;
    pub const FADE_TYPE: u8 = 0x23;
    pub const RGB_BRIGHTNESS: u8 = 0x40;
    pub const FULL_LED_MODE: u8 = 0x80;
    pub const FULL_LED_BRIGHTNESS: u8 = 0x81;
    pub const ESC_TO_TILDE: u8 = 0x82;
    pub const TRANSITION_DELAY: u8 = 0x84;
    /// NumLock LED 의 동작 방식. CapsLock, ScrollLock 순으로 1씩 늘어난다.
    pub const LOCK_LED_NUM: u8 = 0x85;
    pub const NUMLOCK_LAYER: u8 = 0x88;
    pub const DEBOUNCE: u8 = 0x89;
    pub const FN_LOCK_LED: u8 = 0x8A;
    pub const LED_OFF_AT_POWER_ON: u8 = 0x8B;
    pub const KEY_COLOR: u8 = 0xA1;

    /// 펌웨어가 받아들이는 옵션 번호 전부. 채움 값이 여기에 없어야 한다.
    pub const ALL: [u8; 26] = [
        BOOTLOADER,
        BOOTMAPPER,
        COLOR_RAINBOW,
        COLOR_1,
        COLOR_1 + 1,
        COLOR_1 + 2,
        0x1F, // 무지개 색 받기 시작. 펌웨어가 스스로 넣는 값이다.
        RGB_MODE,
        KEY_EVENT_MODE,
        FADE_TYPE,
        0x30, // RGB LED 개수. 이 프로그램은 아직 쓰지 않는다.
        RGB_BRIGHTNESS,
        FULL_LED_MODE,
        FULL_LED_BRIGHTNESS,
        ESC_TO_TILDE,
        TRANSITION_DELAY,
        LOCK_LED_NUM,
        LOCK_LED_NUM + 1,
        LOCK_LED_NUM + 2,
        NUMLOCK_LAYER,
        DEBOUNCE,
        FN_LOCK_LED,
        LED_OFF_AT_POWER_ON,
        KEY_COLOR,
        0x90, // 헤더에만 있고 펌웨어가 쓰지 않는 값. (OPTION_INDEX_READY)
        0x91, // 위와 같다. (OPTION_INDEX_ACTION)
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_is_not_an_option_the_firmware_knows() {
        assert!(!option_index::ALL.contains(&WRITE_PADDING));
        assert_ne!(WRITE_PADDING, option_index::BOOTLOADER);
    }

    #[test]
    fn option_write_fits_in_one_packet() {
        assert_eq!(OPTION_PACKET_SIZE, WRITE_CHUNK_SIZE);
    }
}
