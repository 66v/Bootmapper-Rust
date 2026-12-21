//! 설정 정보(`option_info_t`, 53바이트) 해석.
//!
//! 펌웨어의 `options.h` 구조체를 바이트 순서 그대로 옮긴 것이다.
//! 색은 펌웨어가 초록, 빨강, 파랑 순서로 보낸다.

use std::fmt;

use crate::protocol::INFO_SIZE;

/// LED 색 하나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// 펌웨어 순서(초록, 빨강, 파랑) 3바이트에서 만든다.
    fn from_grb(bytes: &[u8]) -> Self {
        Rgb { g: bytes[0], r: bytes[1], b: bytes[2] }
    }

    /// 펌웨어 순서(초록, 빨강, 파랑) 3바이트로 바꾼다.
    pub fn to_grb(self) -> [u8; 3] {
        [self.g, self.r, self.b]
    }

    /// `RRGGBB` 여섯 글자에서 만든다. 앞에 `#` 이 있어도 된다.
    pub fn from_hex(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let part = |start: usize| u8::from_str_radix(&digits[start..start + 2], 16).ok();
        Some(Rgb { r: part(0)?, g: part(2)?, b: part(4)? })
    }
}

impl fmt::Display for Rgb {
    /// `RRGGBB` 여섯 글자로 쓴다.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// 펌웨어 종류. (`version.h` 의 `FIRMWARE_*`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareKind {
    Gb,
    Gb4u,
    GbSplit,
    Gb4uSplit,
    Gb4uAikon,
    /// 이 프로그램이 모르는 값.
    Unknown(u8),
}

impl FirmwareKind {
    fn from_byte(value: u8) -> Self {
        match value {
            0 => FirmwareKind::Gb,
            1 => FirmwareKind::Gb4u,
            2 => FirmwareKind::GbSplit,
            3 => FirmwareKind::Gb4uSplit,
            4 => FirmwareKind::Gb4uAikon,
            other => FirmwareKind::Unknown(other),
        }
    }

    /// 키맵의 행 수. 열은 모두 8이다. (`hardwareinfo.h` 의 `ROWS`)
    pub fn rows(self) -> Option<usize> {
        match self {
            FirmwareKind::Gb | FirmwareKind::GbSplit => Some(15),
            FirmwareKind::Gb4u | FirmwareKind::Gb4uSplit => Some(17),
            FirmwareKind::Gb4uAikon => Some(18),
            FirmwareKind::Unknown(_) => None,
        }
    }
}

impl fmt::Display for FirmwareKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FirmwareKind::Gb => write!(f, "ps2avrGB"),
            FirmwareKind::Gb4u => write!(f, "ps2avrGB4U"),
            FirmwareKind::GbSplit => write!(f, "ps2avrGB split"),
            FirmwareKind::Gb4uSplit => write!(f, "ps2avrGB4U split"),
            FirmwareKind::Gb4uAikon => write!(f, "ps2avrGB4U AIKON"),
            FirmwareKind::Unknown(value) => write!(f, "unknown ({value})"),
        }
    }
}

/// 설정 정보 한 벌.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub led_count: u8,
    pub rgb_mode: u8,
    pub rgb_brightness: u8,
    pub colors: [Rgb; 3],
    pub rainbow: [Rgb; 7],
    pub key_event_mode: u8,
    pub key_color: Rgb,
    pub fade_type: u8,
    pub transition_delay: u8,
    pub full_led_mode: u8,
    pub full_led_brightness: u8,
    /// `Shift + Esc` 를 `~` 로 바꾸는 옵션.
    pub esc_to_tilde: bool,
    /// 전원을 켤 때 LED 를 끈 상태로 시작하는 옵션.
    pub led_off_at_power_on: bool,
    /// FN2 잠금 표시 색 번호. 15 는 표시 안 함.
    pub fn2_lock_led: u8,
    /// FN3 잠금 표시 색 번호. 15 는 표시 안 함.
    pub fn3_lock_led: u8,
    /// 펌웨어 버전 (major, minor, patch).
    pub version: (u8, u8, u8),
    pub firmware: FirmwareKind,
    /// Num / Caps / Scroll 잠금 LED 의 동작 방식.
    pub lock_led_modes: [u8; 3],
    pub numlock_layer: u8,
    pub debounce: u8,
    /// 스플릿 키보드에서 USB 가 없는 반쪽과의 통신 상태. 펌웨어 2.0.1 이상의 스플릿만 알려 준다.
    pub split_link: Option<SplitLink>,
    /// 키보드가 멈췄을 때 스스로 풀린 기록. 펌웨어 2.0.2 이상만 알려 준다(스플릿과 일반 모두).
    pub recovery: Option<Recovery>,
}

/// 키보드가 멈췄을 때 스스로 풀린 기록 (펌웨어 2.0.2 의 자동 복구).
///
/// 통신 상태 8바이트 뒤에 8바이트로 붙어 온다(`usbmain.h` 의 `recovery_diag_t`).
/// 두 횟수는 EEPROM 에 남아 USB 를 다시 꽂아도 사라지지 않고, 1000 에서 멈춘다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recovery {
    /// PC 가 키 보고를 가져가지 않아 키보드가 USB 를 다시 연결한 일. 이어서 여러 번 다시 연결해도 한 번으로 센다.
    pub stalls: u16,
    /// 펌웨어가 멈춰 워치독이 칩을 다시 시작한 일.
    pub hangs: u16,
    /// 이번에 켜진 뒤 USB 를 다시 연결한 횟수 (최대 255).
    pub reconnects_since_power_on: u8,
    /// 이번에 켜질 때의 리셋 원인 (ATmega32 MCUCSR).
    pub reset_flags: u8,
}

/// 횟수가 멈추는 값. 이 값이면 "1000 번 이상"이다.
pub const RECOVERY_COUNT_MAX: u16 = 1000;

impl Recovery {
    /// 전원을 새로 넣어 켜졌는가 (PORF).
    pub fn powered_on(&self) -> bool {
        self.reset_flags & 0x01 != 0
    }
    /// 워치독으로 다시 시작했는가 (WDRF). 부트로더를 거쳐 펌웨어를 올린 뒤에도 켜져 있다.
    pub fn watchdog_reset(&self) -> bool {
        self.reset_flags & 0x08 != 0
    }
}

/// 스플릿 키보드의 메인 칩과 반대쪽 절반(I2C 로 연결된 MCP23018) 사이의 통신 상태.
///
/// 펌웨어 2.0.1 부터 설정 정보(53바이트) 바로 뒤에 8바이트로 붙어 온다(`i2c.h` 의 `i2c_diag_t`).
/// 값은 키보드가 켜진 뒤부터 센 것이고, USB 를 다시 꽂으면 0 부터 다시 센다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitLink {
    /// 지난 스캔에서 반대쪽 절반이 응답했는가.
    pub responding: bool,
    /// 응답하던 반대쪽이 응답하지 않게 된 횟수. 케이블을 뽑았다 꽂아도 늘어난다.
    pub disconnects: u16,
    /// 통신이 멈춰 펌웨어가 버스를 되살린 횟수. 2.0.0 까지는 이때 USB 를 다시 꽂아야 했다.
    pub recoveries: u16,
    /// 마지막으로 멈췄을 때의 TWI 상태 값(TWSR). 멈춘 적이 없으면 0.
    pub last_status: u8,
    /// 마지막으로 멈춘 단계. 멈춘 적이 없으면 `None`.
    pub last_step: Option<LinkStep>,
    /// 밑판 LED 를 맡는 두 칩(왼쪽 0xB0, 오른쪽 0xB8)이 마지막 LED 데이터를 받았는가.
    /// 켜진 뒤 LED 데이터를 아직 보내지 않았으면 `None`.
    pub led_chips: Option<LedChips>,
}

/// 두 LED 칩이 마지막 LED 데이터를 받았는지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedChips {
    pub left: bool,
    pub right: bool,
}

/// 통신이 멈춘 단계.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStep {
    Start,
    Address,
    Send,
    Receive,
    Unknown(u8),
}

impl LinkStep {
    fn from_byte(value: u8) -> Option<Self> {
        match value {
            0 => None,
            1 => Some(LinkStep::Start),
            2 => Some(LinkStep::Address),
            3 => Some(LinkStep::Send),
            4 => Some(LinkStep::Receive),
            other => Some(LinkStep::Unknown(other)),
        }
    }
}

impl fmt::Display for LinkStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkStep::Start => write!(f, "START"),
            LinkStep::Address => write!(f, "address"),
            LinkStep::Send => write!(f, "send"),
            LinkStep::Receive => write!(f, "receive"),
            LinkStep::Unknown(value) => write!(f, "step {value}"),
        }
    }
}

/// 반대쪽 절반 상태를 알려 주는 첫 펌웨어 버전.
pub const SPLIT_LINK_FIRMWARE: (u8, u8, u8) = (2, 0, 1);
// 설정 정보 뒤의 통신 상태 묶음 (`i2c_diag_t`).
const OFFSET_LINK: usize = INFO_SIZE;
const LINK_SIZE: usize = 8;
const LINK_MARKER: u8 = 0xD1;
const LINK_RESPONDING: u8 = 0x01;
const LINK_LED_LEFT: u8 = 0x02;
const LINK_LED_RIGHT: u8 = 0x04;
const LINK_LED_SENT: u8 = 0x08;
const LINK_SPLIT: u8 = 0x80;

/// 설정 정보 뒤의 통신 상태를 읽는다. 없거나(예전 펌웨어, 스플릿이 아님) 표시가 맞지 않으면 `None`.
fn parse_split_link(data: &[u8], version: (u8, u8, u8)) -> Option<SplitLink> {
    if version < SPLIT_LINK_FIRMWARE {
        return None;
    }
    let link = data.get(OFFSET_LINK..OFFSET_LINK + LINK_SIZE)?;
    if link[0] != LINK_MARKER || link[1] & LINK_SPLIT == 0 {
        return None;
    }
    Some(SplitLink {
        responding: link[1] & LINK_RESPONDING != 0,
        disconnects: u16::from_le_bytes([link[2], link[3]]),
        recoveries: u16::from_le_bytes([link[4], link[5]]),
        last_status: link[6],
        last_step: LinkStep::from_byte(link[7]),
        led_chips: (link[1] & LINK_LED_SENT != 0).then(|| LedChips {
            left: link[1] & LINK_LED_LEFT != 0,
            right: link[1] & LINK_LED_RIGHT != 0,
        }),
    })
}

// RGB 밝기 한도 (`ledrender.c` 의 LED2_MAX_400MA_SUM, 762, LED_NUM_MAX). USB 로 연결했을 때의 값이다.
const RGB_SUM_BUDGET: u16 = 5580;
const RGB_SUM_PER_LED_MAX: u16 = 762;
const RGB_LED_COUNT_MAX: u8 = 24;

/// 자동 복구 기록을 알려 주는 첫 펌웨어 버전.
pub const RECOVERY_FIRMWARE: (u8, u8, u8) = (2, 0, 2);
// 통신 상태 뒤의 자동 복구 기록 (`recovery_diag_t`).
const OFFSET_RECOVERY: usize = OFFSET_LINK + LINK_SIZE;
const RECOVERY_SIZE: usize = 8;
const RECOVERY_MARKER: u8 = 0xD2;

/// 통신 상태 뒤의 자동 복구 기록을 읽는다. 없거나(2.0.1 이하) 표시가 맞지 않으면 `None`.
fn parse_recovery(data: &[u8], version: (u8, u8, u8)) -> Option<Recovery> {
    if version < RECOVERY_FIRMWARE {
        return None;
    }
    let record = data.get(OFFSET_RECOVERY..OFFSET_RECOVERY + RECOVERY_SIZE)?;
    if record[0] != RECOVERY_MARKER {
        return None;
    }
    Some(Recovery {
        stalls: u16::from_le_bytes([record[1], record[2]]),
        hangs: u16::from_le_bytes([record[3], record[4]]),
        reset_flags: record[5],
        reconnects_since_power_on: record[6],
    })
}

/// 설정 정보를 해석하지 못한 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// 받은 데이터가 53바이트보다 짧다.
    TooShort { actual: usize },
    /// 첫 바이트(구조체 크기)가 53 이 아니다. 펌웨어 1.2 보다 오래됐거나 다른 장치다.
    UnexpectedSize { reported: u8 },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::TooShort { actual } => {
                write!(f, "설정 정보가 {INFO_SIZE}바이트보다 짧습니다 ({actual}바이트)")
            }
            ParseError::UnexpectedSize { reported } => {
                write!(f, "설정 정보의 크기 값이 {INFO_SIZE} 이 아닙니다 ({reported})")
            }
        }
    }
}

impl std::error::Error for ParseError {}

// option_info_t 안에서의 위치.
pub(crate) const OFFSET_SIZE: usize = 0;
pub(crate) const OFFSET_LED_COUNT: usize = 1;
pub(crate) const OFFSET_RGB_MODE: usize = 2;
pub(crate) const OFFSET_RGB_BRIGHTNESS: usize = 3;
pub(crate) const OFFSET_COLORS: usize = 4;
pub(crate) const OFFSET_RAINBOW: usize = 13;
pub(crate) const OFFSET_KEY_EVENT_MODE: usize = 34;
pub(crate) const OFFSET_KEY_COLOR: usize = 35;
pub(crate) const OFFSET_FADE_TYPE: usize = 38;
pub(crate) const OFFSET_TRANSITION_DELAY: usize = 39;
pub(crate) const OFFSET_FULL_LED_MODE: usize = 40;
pub(crate) const OFFSET_FULL_LED_BRIGHTNESS: usize = 41;
pub(crate) const OFFSET_ENABLE_OPTION: usize = 42;
pub(crate) const OFFSET_FN_LOCK: usize = 43;
pub(crate) const OFFSET_VERSION: usize = 44;
pub(crate) const OFFSET_FIRMWARE: usize = 47;
pub(crate) const OFFSET_LOCK_LED: usize = 48;
pub(crate) const OFFSET_NUMLOCK_LAYER: usize = 51;
pub(crate) const OFFSET_DEBOUNCE: usize = 52;

// enableoption 의 비트. 0 이 켜짐이다. (`eeprominfo.h` 의 `OPTION_ON`)
pub(crate) const BIT_ESC_TO_TILDE: u8 = 3;
pub(crate) const BIT_LED_OFF_DEFAULT: u8 = 5;

impl DeviceInfo {
    /// 키보드가 보낸 바이트에서 설정 정보를 읽는다.
    ///
    /// 요청 길이(100)가 응답(53)보다 길어서 뒤에 쓰지 않는 바이트가 붙어 온다. 앞 53바이트만 본다.
    pub fn parse(data: &[u8]) -> Result<Self, ParseError> {
        if data.len() < INFO_SIZE {
            return Err(ParseError::TooShort { actual: data.len() });
        }
        if usize::from(data[OFFSET_SIZE]) != INFO_SIZE {
            return Err(ParseError::UnexpectedSize { reported: data[OFFSET_SIZE] });
        }

        let version = (data[OFFSET_VERSION], data[OFFSET_VERSION + 1], data[OFFSET_VERSION + 2]);
        let rgb_at = |offset: usize| Rgb::from_grb(&data[offset..offset + 3]);
        let option_on = |bit: u8| (data[OFFSET_ENABLE_OPTION] >> bit) & 1 == 0;

        Ok(DeviceInfo {
            led_count: data[OFFSET_LED_COUNT],
            rgb_mode: data[OFFSET_RGB_MODE],
            rgb_brightness: data[OFFSET_RGB_BRIGHTNESS],
            colors: [
                rgb_at(OFFSET_COLORS),
                rgb_at(OFFSET_COLORS + 3),
                rgb_at(OFFSET_COLORS + 6),
            ],
            rainbow: std::array::from_fn(|i| rgb_at(OFFSET_RAINBOW + i * 3)),
            key_event_mode: data[OFFSET_KEY_EVENT_MODE],
            key_color: rgb_at(OFFSET_KEY_COLOR),
            fade_type: data[OFFSET_FADE_TYPE],
            transition_delay: data[OFFSET_TRANSITION_DELAY],
            full_led_mode: data[OFFSET_FULL_LED_MODE],
            full_led_brightness: data[OFFSET_FULL_LED_BRIGHTNESS],
            esc_to_tilde: option_on(BIT_ESC_TO_TILDE),
            led_off_at_power_on: option_on(BIT_LED_OFF_DEFAULT),
            fn2_lock_led: data[OFFSET_FN_LOCK] >> 4,
            fn3_lock_led: data[OFFSET_FN_LOCK] & 0x0F,
            version,
            firmware: FirmwareKind::from_byte(data[OFFSET_FIRMWARE]),
            lock_led_modes: [
                data[OFFSET_LOCK_LED],
                data[OFFSET_LOCK_LED + 1],
                data[OFFSET_LOCK_LED + 2],
            ],
            numlock_layer: data[OFFSET_NUMLOCK_LAYER],
            debounce: data[OFFSET_DEBOUNCE],
            split_link: parse_split_link(data, version),
            recovery: parse_recovery(data, version),
        })
    }

    /// 퀵 매크로의 새 형식(쉼, 칸 이어 쓰기)을 아는 펌웨어인가. (2.0.0 이상)
    pub fn has_quick_macro_v2(&self) -> bool {
        self.version >= crate::quick::FIRST_FIRMWARE
    }

    /// 커스텀 매크로의 칸 이어 쓰기를 아는 펌웨어인가. (2.0.0 이상, `macros::Chain`)
    pub fn has_custom_macro_chain(&self) -> bool {
        self.version >= crate::macros::CUSTOM_CHAIN_FIRMWARE
    }

    /// RGB 밝기로 쓸 수 있는 가장 큰 값. 이보다 크게 보내면 펌웨어가 이 값으로 낮춘다.
    ///
    /// 펌웨어(`ledrender.c`)는 밑판 LED 전체가 쓰는 R+G+B 합을 5580(약 400mA)으로 묶고, LED 개수로 나눠
    /// LED 하나의 R+G+B 합 한도로 삼는다(762 를 넘지 않게). 밝기 값은 그 합을 3 으로 나눈 값이다.
    /// 그래서 LED 가 18개면 5580 / 18 = 310 → 103, 4개면 762 → 254 다.
    pub fn rgb_brightness_max(&self) -> u8 {
        (self.rgb_sum_limit() / 3) as u8
    }

    /// RGB 밝기의 한도가 LED 개수 때문에 정해졌는가. (LED 가 8개 이상이면 그렇다)
    pub fn rgb_brightness_limited_by_led_count(&self) -> bool {
        self.led_count > 0 && RGB_SUM_BUDGET / u16::from(self.led_count.min(RGB_LED_COUNT_MAX)) < RGB_SUM_PER_LED_MAX
    }

    fn rgb_sum_limit(&self) -> u16 {
        if self.led_count == 0 {
            return RGB_SUM_PER_LED_MAX;
        }
        (RGB_SUM_BUDGET / u16::from(self.led_count.min(RGB_LED_COUNT_MAX))).min(RGB_SUM_PER_LED_MAX)
    }

    /// 퀵 매크로의 뒤 28바이트 영역을 쓰는 펌웨어인가. (1.5.0 이상)
    pub fn has_quick_macro_extra(&self) -> bool {
        self.version >= (1, 5, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 값이 서로 달라서 자리가 하나라도 밀리면 드러나는 예시 데이터.
    fn sample() -> Vec<u8> {
        let mut data = vec![0u8; 100];
        data[0] = 53;
        data[1] = 12; // LED 개수
        data[2] = 1; // RGB 모드
        data[3] = 80; // RGB 밝기
        data[4..13].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]); // 색 1~3 (g, r, b)
        for i in 0..21 {
            data[13 + i] = 100 + i as u8; // 무지개 7색
        }
        data[34] = 2; // 키 이벤트 모드
        data[35..38].copy_from_slice(&[30, 31, 32]); // 키 색
        data[38] = 4; // 페이드 종류
        data[39] = 120; // 전환 지연
        data[40] = 2; // 풀 LED 모드
        data[41] = 255; // 풀 LED 밝기
        data[42] = 0b1101_0111; // 비트 3 = 0 (esc to ~ 켜짐), 비트 5 = 0 (전원 켤 때 LED 끔)
        data[43] = 0x1F; // FN2 = 1, FN3 = 15
        data[44..47].copy_from_slice(&[1, 5, 2]); // 버전
        data[47] = 2; // GB split
        data[48..51].copy_from_slice(&[0, 4, 6]); // 잠금 LED
        data[51] = 3; // NumLock 레이어
        data[52] = 9; // 디바운스
        data
    }

    #[test]
    fn parses_every_field_at_its_offset() {
        let info = DeviceInfo::parse(&sample()).unwrap();

        assert_eq!(info.led_count, 12);
        assert_eq!(info.rgb_mode, 1);
        assert_eq!(info.rgb_brightness, 80);
        assert_eq!(info.colors[0], Rgb { g: 1, r: 2, b: 3 });
        assert_eq!(info.colors[2], Rgb { g: 7, r: 8, b: 9 });
        assert_eq!(info.rainbow[0], Rgb { g: 100, r: 101, b: 102 });
        assert_eq!(info.rainbow[6], Rgb { g: 118, r: 119, b: 120 });
        assert_eq!(info.key_event_mode, 2);
        assert_eq!(info.key_color, Rgb { g: 30, r: 31, b: 32 });
        assert_eq!(info.fade_type, 4);
        assert_eq!(info.transition_delay, 120);
        assert_eq!(info.full_led_mode, 2);
        assert_eq!(info.full_led_brightness, 255);
        assert!(info.esc_to_tilde);
        assert!(info.led_off_at_power_on);
        assert_eq!(info.fn2_lock_led, 1);
        assert_eq!(info.fn3_lock_led, 15);
        assert_eq!(info.version, (1, 5, 2));
        assert_eq!(info.firmware, FirmwareKind::GbSplit);
        assert_eq!(info.lock_led_modes, [0, 4, 6]);
        assert_eq!(info.numlock_layer, 3);
        assert_eq!(info.debounce, 9);
        assert_eq!(info.split_link, None, "1.5.2 에는 통신 상태가 없다");
    }

    fn with_link(version: [u8; 3], link: [u8; 8]) -> Vec<u8> {
        let mut data = sample();
        data[44..47].copy_from_slice(&version);
        data[53..61].copy_from_slice(&link);
        data
    }

    #[test]
    fn split_link_status_follows_the_info_from_2_0_1() {
        // 응답 중, 끊김 3번, 복구 258번(0x0102), 마지막으로 받다가 멈춤(TWSR 0x50).
        let data = with_link([2, 0, 1], [0xD1, 0x81, 3, 0, 0x02, 0x01, 0x50, 4]);
        let link = DeviceInfo::parse(&data).unwrap().split_link.unwrap();
        assert!(link.responding);
        assert_eq!(link.disconnects, 3);
        assert_eq!(link.recoveries, 258);
        assert_eq!(link.last_status, 0x50);
        assert_eq!(link.last_step, Some(LinkStep::Receive));
        assert_eq!(link.led_chips, None, "LED 데이터를 보낸 적이 없으면 모른다");

        let quiet = with_link([2, 0, 1], [0xD1, 0x80, 0, 0, 0, 0, 0, 0]);
        let link = DeviceInfo::parse(&quiet).unwrap().split_link.unwrap();
        assert!(!link.responding);
        assert_eq!(link.last_step, None);
    }

    #[test]
    fn split_link_tells_which_led_chip_took_the_last_frame() {
        // 보냄(0x08) + 왼쪽 받음(0x02), 오른쪽은 받지 않음.
        let data = with_link([2, 0, 1], [0xD1, 0x8B, 0, 0, 0, 0, 0, 0]);
        let link = DeviceInfo::parse(&data).unwrap().split_link.unwrap();
        assert_eq!(link.led_chips, Some(LedChips { left: true, right: false }));

        let both = with_link([2, 0, 1], [0xD1, 0x8F, 0, 0, 0, 0, 0, 0]);
        let link = DeviceInfo::parse(&both).unwrap().split_link.unwrap();
        assert_eq!(link.led_chips, Some(LedChips { left: true, right: true }));
    }

    #[test]
    fn split_link_needs_the_marker_the_split_flag_and_2_0_1() {
        let link = [0xD1, 0x81, 1, 0, 1, 0, 0x08, 1];
        assert!(DeviceInfo::parse(&with_link([2, 0, 0], link)).unwrap().split_link.is_none(), "2.0.0 은 보내지 않는다");
        let mut wrong = link;
        wrong[0] = 0;
        assert!(DeviceInfo::parse(&with_link([2, 0, 1], wrong)).unwrap().split_link.is_none(), "표시가 없으면 무시");
        let mut normal = link;
        normal[1] = 0x01;
        assert!(DeviceInfo::parse(&with_link([2, 0, 1], normal)).unwrap().split_link.is_none(), "스플릿이 아니면 없음");
        // 53바이트만 왔을 때도 문제없다.
        let short = &with_link([2, 0, 1], link)[..53];
        assert!(DeviceInfo::parse(short).unwrap().split_link.is_none());
    }

    fn with_recovery(version: [u8; 3], record: [u8; 8]) -> Vec<u8> {
        let mut data = sample();
        data[44..47].copy_from_slice(&version);
        data[61..69].copy_from_slice(&record);
        data
    }

    #[test]
    fn recovery_record_follows_the_link_status_from_2_0_2() {
        // 다시 연결 3번, 멈춤 258번(0x0102), 워치독으로 켜짐(0x08), 켜진 뒤 다시 연결 2번.
        let data = with_recovery([2, 0, 2], [0xD2, 3, 0, 0x02, 0x01, 0x08, 2, 0]);
        let recovery = DeviceInfo::parse(&data).unwrap().recovery.unwrap();
        assert_eq!(recovery.stalls, 3);
        assert_eq!(recovery.hangs, 258);
        assert_eq!(recovery.reconnects_since_power_on, 2);
        assert!(recovery.watchdog_reset());
        assert!(!recovery.powered_on());
    }

    #[test]
    fn recovery_record_needs_the_marker_and_2_0_2() {
        let record = [0xD2, 1, 0, 0, 0, 0x01, 0, 0];
        assert!(DeviceInfo::parse(&with_recovery([2, 0, 1], record)).unwrap().recovery.is_none(), "2.0.1 은 보내지 않는다");
        let mut wrong = record;
        wrong[0] = 0;
        assert!(DeviceInfo::parse(&with_recovery([2, 0, 2], wrong)).unwrap().recovery.is_none(), "표시가 없으면 무시");
        // 스플릿이 아니어도 온다. (통신 상태는 없음)
        let mut data = with_recovery([2, 0, 2], record);
        data[47] = 0; // 일반 기판
        let info = DeviceInfo::parse(&data).unwrap();
        assert!(info.split_link.is_none());
        assert!(info.recovery.unwrap().powered_on());
        // 61바이트만 왔을 때도 문제없다.
        let short = &with_recovery([2, 0, 2], record)[..61];
        assert!(DeviceInfo::parse(short).unwrap().recovery.is_none());
    }

    #[test]
    fn rgb_brightness_max_follows_the_led_count() {
        let mut info = DeviceInfo::parse(&sample()).unwrap();
        // (LED 개수, 최대 밝기, LED 개수 때문인가)
        for (leds, max, limited) in [(18, 103, true), (10, 186, true), (8, 232, true), (7, 254, false), (4, 254, false), (0, 254, false)] {
            info.led_count = leds;
            assert_eq!(info.rgb_brightness_max(), max, "LED {leds}개");
            assert_eq!(info.rgb_brightness_limited_by_led_count(), limited, "LED {leds}개");
        }
    }

    #[test]
    fn option_bits_are_on_when_zero() {
        let mut data = sample();
        data[42] = 0xFF;
        let info = DeviceInfo::parse(&data).unwrap();

        assert!(!info.esc_to_tilde);
        assert!(!info.led_off_at_power_on);
    }

    #[test]
    fn rejects_short_data() {
        assert_eq!(
            DeviceInfo::parse(&sample()[..52]),
            Err(ParseError::TooShort { actual: 52 })
        );
    }

    #[test]
    fn rejects_wrong_size_byte() {
        let mut data = sample();
        data[0] = 38; // 펌웨어 1.1 이전의 구조체 크기
        assert_eq!(
            DeviceInfo::parse(&data),
            Err(ParseError::UnexpectedSize { reported: 38 })
        );
    }

    #[test]
    fn quick_macro_extra_starts_at_1_5_0() {
        let mut data = sample();
        data[44..47].copy_from_slice(&[1, 4, 9]);
        assert!(!DeviceInfo::parse(&data).unwrap().has_quick_macro_extra());

        data[44..47].copy_from_slice(&[1, 5, 0]);
        assert!(DeviceInfo::parse(&data).unwrap().has_quick_macro_extra());
    }

    #[test]
    fn firmware_rows() {
        assert_eq!(FirmwareKind::GbSplit.rows(), Some(15));
        assert_eq!(FirmwareKind::Gb4u.rows(), Some(17));
        assert_eq!(FirmwareKind::Gb4uAikon.rows(), Some(18));
        assert_eq!(FirmwareKind::Unknown(9).rows(), None);
    }
}
