//! 키보드 옵션 하나를 바꾸는 패킷.
//!
//! 옵션 쓰기는 리포트 ID 1 로 8바이트 한 패킷을 보낸다. 형식은 `[1, 옵션 번호, 값...]` 이다.
//! 값의 단위는 설정 정보(`DeviceInfo`)가 돌려주는 것과 같다. 그래서 읽은 값을 그대로 다시
//! 쓰면 아무것도 바뀌지 않는다. (펌웨어 `ledrender.c` 의 `setLedOptions` / `getLedOptions`,
//! `options.c` 의 `setOptions` / `getOptions`)
//!
//! RGB LED 개수는 여기서 다루지 않는다. 개수에 따라 펌웨어가 전류 한도를 다시 계산하므로,
//! 잘못 넣으면 LED 가 과하게 밝아질 수 있다. 화면을 만들 때 확인 절차와 함께 넣는다.

use std::fmt;

use crate::device_info::{DeviceInfo, Rgb};
use crate::layout::LAYERS;
use crate::protocol::{option_index, OPTION_PACKET_SIZE, REPORT_ID_OPTION};

/// 잠금 LED 세 개.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockKey {
    Num,
    Caps,
    Scroll,
}

impl LockKey {
    fn offset(self) -> usize {
        match self {
            LockKey::Num => 0,
            LockKey::Caps => 1,
            LockKey::Scroll => 2,
        }
    }
}

/// FN 잠금 표시에서 "표시 안 함"을 뜻하는 값. (`ledrender.c` 의 `FN_LOCK_LED_NONE`)
pub const FN_LOCK_LED_NONE: u8 = 15;

/// 바꿀 옵션 하나와 새 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// RGB LED 모드. 0 끔, 1 무지개, 2~4 색 1~3.
    RgbMode(u8),
    /// RGB LED 밝기. 1~255. LED 개수에 따른 한도를 넘으면 펌웨어가 낮춘다.
    RgbBrightness(u8),
    /// RGB 색. `slot` 은 1~3.
    RgbColor { slot: u8, color: Rgb },
    /// 키를 누를 때의 RGB 효과. 0 끔, 1 색, 2 보색.
    KeyEventMode(u8),
    /// 키를 누를 때 쓰는 색.
    KeyColor(Rgb),
    /// 무지개 모드의 전환 방식. 0 서서히, 1 바로, 2 차례로, 3 고정, 4 흐름.
    FadeType(u8),
    /// RGB 전환 속도. 1~250.
    TransitionDelay(u8),
    /// 풀 LED 모드. 0 끔, 1 숨쉬기, 2 켬, 3 누르면 밝게, 4 누르면 어둡게.
    FullLedMode(u8),
    /// 풀 LED 밝기. 1~255.
    FullLedBrightness(u8),
    /// `Shift + Esc` 를 `~` 로 바꾼다.
    EscToTilde(bool),
    /// 전원을 켤 때 LED 를 끈 상태로 시작한다.
    LedOffAtPowerOn(bool),
    /// FN2, FN3 잠금을 표시할 RGB 색 번호. 0~2 는 색 1~3, 15 는 표시 안 함.
    FnLockLed { fn2: u8, fn3: u8 },
    /// 잠금 LED 의 동작 방식. 0 잠금 표시, 1 항상 켬, 2 항상 끔, 3 반대로,
    /// 4 FN2 잠금 표시, 5 FN3 잠금 표시, 6 FN2/FN3 잠금 표시.
    LockLed { key: LockKey, mode: u8 },
    /// NumLock 이 켜졌을 때 쓸 레이어. 0 쓰지 않음, 1 FN, 2 FN2, 3 FN3.
    NumlockLayer(u8),
    /// 디바운스 값. 0~100. 예전 클라이언트는 1~10 만 고를 수 있었다.
    Debounce(u8),
}

/// 값이 범위를 벗어났다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingError {
    pub name: &'static str,
    pub value: u8,
    pub allowed: &'static str,
}

impl fmt::Display for SettingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} 값 {} 은(는) 쓸 수 없습니다. 쓸 수 있는 값: {}", self.name, self.value, self.allowed)
    }
}

impl std::error::Error for SettingError {}

fn check(
    name: &'static str,
    value: u8,
    ok: bool,
    allowed: &'static str,
) -> Result<(), SettingError> {
    if ok {
        Ok(())
    } else {
        Err(SettingError { name, value, allowed })
    }
}

fn fn_lock_ok(value: u8) -> bool {
    value <= 2 || value == FN_LOCK_LED_NONE
}

impl Setting {
    /// 값이 펌웨어와 예전 클라이언트가 쓰던 범위 안인지 본다.
    pub fn validate(&self) -> Result<(), SettingError> {
        match *self {
            Setting::RgbMode(value) => check("RGB 모드", value, value <= 4, "0~4"),
            Setting::RgbBrightness(value) => check("RGB 밝기", value, value >= 1, "1~255"),
            Setting::RgbColor { slot, .. } => {
                check("RGB 색 번호", slot, (1..=3).contains(&slot), "1~3")
            }
            Setting::KeyEventMode(value) => check("키 효과 모드", value, value <= 2, "0~2"),
            Setting::KeyColor(_) => Ok(()),
            Setting::FadeType(value) => check("무지개 전환 방식", value, value <= 4, "0~4"),
            Setting::TransitionDelay(value) => {
                check("RGB 전환 속도", value, (1..=250).contains(&value), "1~250")
            }
            Setting::FullLedMode(value) => check("풀 LED 모드", value, value <= 4, "0~4"),
            Setting::FullLedBrightness(value) => check("풀 LED 밝기", value, value >= 1, "1~255"),
            Setting::EscToTilde(_) | Setting::LedOffAtPowerOn(_) => Ok(()),
            Setting::FnLockLed { fn2, fn3 } => {
                check("FN2 잠금 표시", fn2, fn_lock_ok(fn2), "0~2, 15")?;
                check("FN3 잠금 표시", fn3, fn_lock_ok(fn3), "0~2, 15")
            }
            Setting::LockLed { mode, .. } => check("잠금 LED 모드", mode, mode <= 6, "0~6"),
            Setting::NumlockLayer(value) => {
                check("NumLock 레이어", value, usize::from(value) < LAYERS, "0~3")
            }
            Setting::Debounce(value) => check("디바운스", value, value <= 100, "0~100"),
        }
    }

    /// 옵션 번호와 값 바이트.
    fn index_and_values(&self) -> (u8, [u8; 3]) {
        match *self {
            Setting::RgbMode(value) => (option_index::RGB_MODE, [value, 0, 0]),
            Setting::RgbBrightness(value) => (option_index::RGB_BRIGHTNESS, [value, 0, 0]),
            Setting::RgbColor { slot, color } => (option_index::COLOR_1 + slot - 1, color.to_grb()),
            Setting::KeyEventMode(value) => (option_index::KEY_EVENT_MODE, [value, 0, 0]),
            Setting::KeyColor(color) => (option_index::KEY_COLOR, color.to_grb()),
            Setting::FadeType(value) => (option_index::FADE_TYPE, [value, 0, 0]),
            Setting::TransitionDelay(value) => (option_index::TRANSITION_DELAY, [value, 0, 0]),
            Setting::FullLedMode(value) => (option_index::FULL_LED_MODE, [value, 0, 0]),
            Setting::FullLedBrightness(value) => {
                (option_index::FULL_LED_BRIGHTNESS, [value, 0, 0])
            }
            Setting::EscToTilde(on) => (option_index::ESC_TO_TILDE, [u8::from(on), 0, 0]),
            Setting::LedOffAtPowerOn(on) => {
                (option_index::LED_OFF_AT_POWER_ON, [u8::from(on), 0, 0])
            }
            Setting::FnLockLed { fn2, fn3 } => {
                (option_index::FN_LOCK_LED, [(fn2 << 4) | (fn3 & 0x0F), 0, 0])
            }
            Setting::LockLed { key, mode } => {
                (option_index::LOCK_LED_NUM + key.offset() as u8, [mode, 0, 0])
            }
            Setting::NumlockLayer(value) => (option_index::NUMLOCK_LAYER, [value, 0, 0]),
            Setting::Debounce(value) => (option_index::DEBOUNCE, [value, 0, 0]),
        }
    }

    /// 키보드에 보낼 8바이트. 값이 범위 밖이면 만들지 않는다.
    pub fn packet(&self) -> Result<[u8; OPTION_PACKET_SIZE], SettingError> {
        self.validate()?;
        let (index, values) = self.index_and_values();
        debug_assert!(index != option_index::BOOTLOADER && index != option_index::BOOTMAPPER);
        Ok([REPORT_ID_OPTION, index, values[0], values[1], values[2], 0, 0, 0])
    }

    /// 다시 읽은 설정 정보에 이 값이 들어 있는지 본다.
    ///
    /// RGB 밝기는 펌웨어가 LED 개수에 따른 한도로 낮출 수 있어서, 요청한 값 이하이면 맞는 것으로 본다.
    pub fn is_reflected_in(&self, info: &DeviceInfo) -> bool {
        match *self {
            Setting::RgbMode(value) => info.rgb_mode == value,
            Setting::RgbBrightness(value) => {
                info.rgb_brightness >= 1 && info.rgb_brightness <= value
            }
            Setting::RgbColor { slot, color } => info.colors[usize::from(slot) - 1] == color,
            Setting::KeyEventMode(value) => info.key_event_mode == value,
            Setting::KeyColor(color) => info.key_color == color,
            Setting::FadeType(value) => info.fade_type == value,
            Setting::TransitionDelay(value) => info.transition_delay == value,
            Setting::FullLedMode(value) => info.full_led_mode == value,
            Setting::FullLedBrightness(value) => info.full_led_brightness == value,
            Setting::EscToTilde(on) => info.esc_to_tilde == on,
            Setting::LedOffAtPowerOn(on) => info.led_off_at_power_on == on,
            Setting::FnLockLed { fn2, fn3 } => info.fn2_lock_led == fn2 && info.fn3_lock_led == fn3,
            Setting::LockLed { key, mode } => info.lock_led_modes[key.offset()] == mode,
            Setting::NumlockLayer(value) => info.numlock_layer == value,
            Setting::Debounce(value) => info.debounce == value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_match_the_firmware_layout() {
        let color = Rgb { r: 0x11, g: 0x22, b: 0x33 };
        let cases: [(Setting, [u8; 8]); 15] = [
            (Setting::RgbMode(4), [1, 0x20, 4, 0, 0, 0, 0, 0]),
            (Setting::RgbBrightness(200), [1, 0x40, 200, 0, 0, 0, 0, 0]),
            // 색은 초록, 빨강, 파랑 순서로 나간다.
            (Setting::RgbColor { slot: 1, color }, [1, 0x11, 0x22, 0x11, 0x33, 0, 0, 0]),
            (Setting::RgbColor { slot: 3, color }, [1, 0x13, 0x22, 0x11, 0x33, 0, 0, 0]),
            (Setting::KeyEventMode(2), [1, 0x21, 2, 0, 0, 0, 0, 0]),
            (Setting::KeyColor(color), [1, 0xA1, 0x22, 0x11, 0x33, 0, 0, 0]),
            (Setting::FadeType(3), [1, 0x23, 3, 0, 0, 0, 0, 0]),
            (Setting::TransitionDelay(250), [1, 0x84, 250, 0, 0, 0, 0, 0]),
            (Setting::FullLedMode(1), [1, 0x80, 1, 0, 0, 0, 0, 0]),
            (Setting::FullLedBrightness(255), [1, 0x81, 255, 0, 0, 0, 0, 0]),
            (Setting::EscToTilde(true), [1, 0x82, 1, 0, 0, 0, 0, 0]),
            (Setting::LedOffAtPowerOn(false), [1, 0x8B, 0, 0, 0, 0, 0, 0]),
            (Setting::FnLockLed { fn2: 1, fn3: 15 }, [1, 0x8A, 0x1F, 0, 0, 0, 0, 0]),
            (Setting::LockLed { key: LockKey::Scroll, mode: 6 }, [1, 0x87, 6, 0, 0, 0, 0, 0]),
            (Setting::Debounce(7), [1, 0x89, 7, 0, 0, 0, 0, 0]),
        ];
        for (setting, expected) in cases {
            assert_eq!(setting.packet().unwrap(), expected, "{setting:?}");
        }
        assert_eq!(Setting::NumlockLayer(3).packet().unwrap(), [1, 0x88, 3, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn no_setting_can_produce_the_bootloader_or_bootmapper_command() {
        let color = Rgb { r: 0, g: 0, b: 0 };
        let settings = [
            Setting::RgbMode(0),
            Setting::RgbBrightness(1),
            Setting::RgbColor { slot: 1, color },
            Setting::KeyEventMode(0),
            Setting::KeyColor(color),
            Setting::FadeType(0),
            Setting::TransitionDelay(1),
            Setting::FullLedMode(0),
            Setting::FullLedBrightness(1),
            Setting::EscToTilde(false),
            Setting::LedOffAtPowerOn(false),
            Setting::FnLockLed { fn2: 0, fn3: 0 },
            Setting::LockLed { key: LockKey::Num, mode: 0 },
            Setting::NumlockLayer(0),
            Setting::Debounce(0),
        ];
        for setting in settings {
            let packet = setting.packet().unwrap();
            assert_eq!(packet[0], REPORT_ID_OPTION);
            assert!(packet[1] > option_index::BOOTMAPPER, "{setting:?}");
            assert!(option_index::ALL.contains(&packet[1]), "{setting:?}");
        }
    }

    #[test]
    fn out_of_range_values_make_no_packet() {
        let color = Rgb { r: 0, g: 0, b: 0 };
        let bad = [
            Setting::RgbMode(5),
            Setting::RgbBrightness(0),
            Setting::RgbColor { slot: 0, color },
            Setting::RgbColor { slot: 4, color },
            Setting::KeyEventMode(3),
            Setting::FadeType(5),
            Setting::TransitionDelay(0),
            Setting::TransitionDelay(251),
            Setting::FullLedMode(5),
            Setting::FullLedBrightness(0),
            Setting::FnLockLed { fn2: 3, fn3: 0 },
            Setting::FnLockLed { fn2: 0, fn3: 14 },
            Setting::LockLed { key: LockKey::Caps, mode: 7 },
            Setting::NumlockLayer(4),
            Setting::Debounce(101),
        ];
        for setting in bad {
            assert!(setting.packet().is_err(), "{setting:?}");
        }
    }

    #[test]
    fn error_message_names_the_option_and_the_allowed_values() {
        let message = Setting::NumlockLayer(9).packet().unwrap_err().to_string();
        assert!(message.contains("NumLock 레이어"), "{message}");
        assert!(message.contains("0~3"), "{message}");
    }
}
