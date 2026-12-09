//! ps2avrGB 키보드용 명령줄 도구.
//!
//! 지금은 읽기만 하는 명령 두 개가 있다.
//!
//! - `bm list` : 연결된 키보드의 HID 컬렉션을 보여 준다.
//! - `bm info` : 펌웨어 버전과 설정 정보를 읽어 보여 준다.

use std::process::ExitCode;

use bm_core::protocol::{
    get_length, PRODUCT_ID, REPORT_ID_OPTION, VENDOR_ID, VENDOR_USAGE_PAGE,
};
use bm_core::DeviceInfo;
use bm_hid::FeatureTransport;

fn main() -> ExitCode {
    let command = std::env::args().nth(1).unwrap_or_default();
    let result = match command.as_str() {
        "list" => list(),
        "info" => info(),
        _ => {
            eprintln!("사용법: bm <list | info>");
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("오류: {error}");
            ExitCode::FAILURE
        }
    }
}

fn list() -> Result<(), Box<dyn std::error::Error>> {
    let entries = bm_hid::list_devices(VENDOR_ID, PRODUCT_ID)?;
    if entries.is_empty() {
        println!("연결된 ps2avrGB 키보드가 없습니다.");
        return Ok(());
    }
    for entry in entries {
        let note = if entry.usage_page == VENDOR_USAGE_PAGE { "  <- 설정용" } else { "" };
        println!(
            "usage page 0x{:04X}, usage 0x{:02X}, feature 길이 {:3}, 장치 버전 {:04X}{}",
            entry.usage_page, entry.usage, entry.feature_report_len, entry.release, note
        );
    }
    Ok(())
}

fn info() -> Result<(), Box<dyn std::error::Error>> {
    let (_, device) = bm_hid::open_by_usage_page(VENDOR_ID, PRODUCT_ID, VENDOR_USAGE_PAGE)?;
    let raw = device.get_feature(REPORT_ID_OPTION, get_length::INFO)?;
    let info = DeviceInfo::parse(&raw)?;

    let (major, minor, patch) = info.version;
    println!("펌웨어        : {} {major}.{minor}.{patch}", info.firmware);
    println!("RGB LED       : {}개, 모드 {}, 밝기 {}", info.led_count, info.rgb_mode, info.rgb_brightness);
    println!("풀 LED        : 모드 {}, 밝기 {}", info.full_led_mode, info.full_led_brightness);
    println!("Shift+Esc = ~ : {}", on_off(info.esc_to_tilde));
    println!("전원 켤 때 LED 끔 : {}", on_off(info.led_off_at_power_on));
    println!("NumLock 레이어 : {}", info.numlock_layer);
    println!("디바운스      : {}", info.debounce);
    println!(
        "잠금 LED 모드 : Num {}, Caps {}, Scroll {}",
        info.lock_led_modes[0], info.lock_led_modes[1], info.lock_led_modes[2]
    );
    println!("퀵 매크로 76바이트 : {}", on_off(info.has_quick_macro_extra()));
    Ok(())
}

fn on_off(value: bool) -> &'static str {
    if value {
        "켜짐"
    } else {
        "꺼짐"
    }
}
