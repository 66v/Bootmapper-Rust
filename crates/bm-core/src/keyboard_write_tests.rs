//! 쓰기 동작의 시험. 가짜 키보드(`sim`)에 보내고, 펌웨어가 받았을 결과를 본다.

use crate::device_info::Rgb;
use crate::keyboard::{Keyboard, WriteError};
use crate::layout::{
    QUICK_MACRO_BASE_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_EXTRA_SIZE, QUICK_MACRO_SIZE,
};
use crate::options::{LockKey, Setting};
use crate::protocol::{
    get_length, BOOT_REPORT_SIZE, OPTION_PACKET_SIZE, REPORT_ID_BOOT, REPORT_ID_OPTION,
    WRITE_PADDING,
};
use crate::sim::{Request, SimKeyboard};

/// 쓰기가 그대로 나가는 경우와, 통로가 가장 긴 리포트 길이까지 뒤를 채워서 내보내는 경우.
///
/// 지금 통로는 뒤를 채우지 않는다. 그래도 채우는 통로를 만나도 결과가 같은지 함께 본다.
fn both_wire_behaviours() -> [SimKeyboard; 2] {
    [SimKeyboard::new(), SimKeyboard::new().with_padding(BOOT_REPORT_SIZE, WRITE_PADDING)]
}

/// 칸마다, 자리마다 값이 달라서 한 바이트라도 밀리면 드러나는 퀵 매크로 12칸.
fn sample_quick_macros() -> Vec<u8> {
    (0..QUICK_MACRO_COUNT * QUICK_MACRO_SIZE)
        .map(|position| {
            let slot = position / QUICK_MACRO_SIZE;
            let offset = position % QUICK_MACRO_SIZE;
            (slot * 16 + offset + 4) as u8
        })
        .collect()
}

fn sample_rainbow() -> [Rgb; 7] {
    std::array::from_fn(|index| {
        let base = (index as u8 + 1) * 10;
        Rgb { r: base, g: base + 1, b: base + 2 }
    })
}

fn every_setting() -> Vec<Setting> {
    let color = Rgb { r: 0x12, g: 0x34, b: 0x56 };
    vec![
        Setting::RgbMode(3),
        Setting::RgbBrightness(90),
        Setting::RgbColor { slot: 1, color },
        Setting::RgbColor { slot: 2, color },
        Setting::RgbColor { slot: 3, color },
        Setting::KeyEventMode(2),
        Setting::KeyColor(color),
        Setting::FadeType(4),
        Setting::TransitionDelay(77),
        Setting::FullLedMode(2),
        Setting::FullLedBrightness(128),
        Setting::EscToTilde(true),
        Setting::LedOffAtPowerOn(true),
        Setting::FnLockLed { fn2: 1, fn3: 15 },
        Setting::LockLed { key: LockKey::Num, mode: 1 },
        Setting::LockLed { key: LockKey::Caps, mode: 4 },
        Setting::LockLed { key: LockKey::Scroll, mode: 6 },
        Setting::NumlockLayer(2),
        Setting::Debounce(9),
    ]
}

#[test]
fn every_setting_is_one_packet_and_shows_up_in_the_info() {
    for sim in both_wire_behaviours() {
        let keyboard = Keyboard::new(&sim);
        for setting in every_setting() {
            let info = keyboard.apply_setting(&setting).unwrap();
            assert!(setting.is_reflected_in(&info), "{setting:?}");
        }

        let writes = sim.writes();
        assert_eq!(writes.len(), every_setting().len());
        for write in &writes {
            assert_eq!(write.len(), OPTION_PACKET_SIZE);
            assert_eq!(write[0], REPORT_ID_OPTION);
        }
        let state = sim.state.borrow();
        assert!(!state.entered_bootloader);
        assert!(!state.bootmapper_changed);
    }
}

#[test]
fn a_setting_changes_only_its_own_field() {
    for sim in both_wire_behaviours() {
        let before = sim.state.borrow().info.clone();

        Keyboard::new(&sim).apply_setting(&Setting::TransitionDelay(77)).unwrap();

        let after = sim.state.borrow().info.clone();
        let changed: Vec<usize> = (0..before.len()).filter(|&at| before[at] != after[at]).collect();
        assert_eq!(changed, [39]);
    }
}

/// 채움 값을 0 으로 두면 안 되는 이유를 보여 준다.
#[test]
fn zero_padding_from_the_os_would_enter_the_bootloader() {
    let sim = SimKeyboard::new().with_padding(BOOT_REPORT_SIZE, 0);

    let _ = Keyboard::new(&sim).apply_setting(&Setting::TransitionDelay(77));

    assert!(sim.state.borrow().entered_bootloader);
}

#[test]
fn out_of_range_setting_sends_nothing() {
    let sim = SimKeyboard::new();

    let result = Keyboard::new(&sim).apply_setting(&Setting::NumlockLayer(4));

    assert!(matches!(result, Err(WriteError::Setting(_))));
    assert!(sim.log().is_empty());
}

#[test]
fn a_setting_the_keyboard_ignores_is_reported() {
    let mut sim = SimKeyboard::new();
    sim.ignore_writes = true;

    let result = Keyboard::new(&sim).apply_setting(&Setting::Debounce(9));

    assert!(matches!(result, Err(WriteError::NotApplied)));
}

#[test]
fn rgb_brightness_lowered_by_the_firmware_is_accepted() {
    let mut sim = SimKeyboard::new();
    sim.rgb_brightness_limit = 120;

    let info = Keyboard::new(&sim).apply_setting(&Setting::RgbBrightness(200)).unwrap();

    assert_eq!(info.rgb_brightness, 120);
}

#[test]
fn rainbow_colors_arrive_in_order() {
    for sim in both_wire_behaviours() {
        let colors = sample_rainbow();

        let info = Keyboard::new(&sim).write_rainbow(&colors).unwrap();

        assert_eq!(info.rainbow, colors);
        assert_eq!(sim.state.borrow().info[13..34], [
            11, 10, 12, 21, 20, 22, 31, 30, 32, 41, 40, 42, 51, 50, 52, 61, 60, 62, 71, 70, 72
        ]);
        let state = sim.state.borrow();
        assert!(!state.entered_bootloader);
        assert_eq!(state.unprepared_writes, 0);
    }
}

#[test]
fn rainbow_write_is_prepared_and_changes_nothing_else() {
    let sim = SimKeyboard::new();
    let before = sim.state.borrow().info.clone();

    Keyboard::new(&sim).write_rainbow(&sample_rainbow()).unwrap();

    let log = sim.log();
    assert_eq!(log[0], Request::Get { report_id: REPORT_ID_BOOT, length: 133 });
    assert!(matches!(&log[1], Request::Set(data) if data.len() == BOOT_REPORT_SIZE && data[0] == REPORT_ID_BOOT));
    let after = sim.state.borrow().info.clone();
    assert!((0..before.len()).all(|at| before[at] == after[at] || (13..34).contains(&at)));
}

#[test]
fn rainbow_the_keyboard_ignores_is_reported() {
    let mut sim = SimKeyboard::new();
    sim.ignore_writes = true;

    let result = Keyboard::new(&sim).write_rainbow(&sample_rainbow());

    assert!(matches!(result, Err(WriteError::RainbowMismatch)));
}

#[test]
fn quick_macros_land_in_both_regions() {
    for sim in both_wire_behaviours() {
        let data = sample_quick_macros();

        Keyboard::new(&sim).write_quick_macros(&data).unwrap();

        assert_eq!(sim.quick_macros(), data);
        let state = sim.state.borrow();
        assert!(!state.entered_bootloader);
        assert_eq!(state.unprepared_writes, 0);
        // 마지막 쓰기에서 영역 끝을 넘은 부분만 버려진다. 앞 영역 34바이트, 뒤 영역 18바이트.
        assert_eq!(state.dropped, 34 + 18);
    }
}

#[test]
fn quick_macro_writes_are_prepared_one_by_one_with_fixed_length() {
    let sim = SimKeyboard::new();

    Keyboard::new(&sim).write_quick_macros(&sample_quick_macros()).unwrap();

    // 처음 요청은 펌웨어 버전 확인, 그 뒤로 (준비, 쓰기) 9쌍, 마지막은 확인용 읽기다.
    let log = sim.log();
    assert_eq!(log[0], Request::Get { report_id: REPORT_ID_OPTION, length: get_length::INFO });
    let ready_lengths = [180, 182, 184, 186, 188, 190, 192, 196, 200];
    for (pair, &ready) in ready_lengths.iter().enumerate() {
        assert_eq!(log[1 + pair * 2], Request::Get { report_id: REPORT_ID_BOOT, length: ready });
        match &log[2 + pair * 2] {
            Request::Set(data) => {
                assert_eq!(data.len(), BOOT_REPORT_SIZE);
                assert_eq!(data[0], REPORT_ID_BOOT);
            }
            other => panic!("쓰기가 와야 할 자리에 {other:?}"),
        }
    }
    assert_eq!(sim.writes().len(), ready_lengths.len());
    // 확인용 읽기는 칸마다 앞 영역과 뒤 영역 한 번씩이다.
    assert_eq!(log.len(), 1 + ready_lengths.len() * 2 + QUICK_MACRO_COUNT * 2);
}

#[test]
fn quick_macro_write_overlap_carries_the_next_slots_real_data() {
    let sim = SimKeyboard::new();
    let data = sample_quick_macros();

    Keyboard::new(&sim).write_quick_macros(&data).unwrap();

    // 첫 쓰기는 1번, 2번 칸의 앞 48바이트와 3번 칸의 앞 34바이트를 싣는다.
    let first = &sim.writes()[0];
    assert_eq!(first[2..50], data[..QUICK_MACRO_BASE_SIZE]);
    assert_eq!(first[50..98], data[QUICK_MACRO_SIZE..QUICK_MACRO_SIZE + QUICK_MACRO_BASE_SIZE]);
    assert_eq!(first[98..132], data[2 * QUICK_MACRO_SIZE..2 * QUICK_MACRO_SIZE + 34]);
    // 뒤 영역의 첫 쓰기는 1~4번 칸의 뒤 28바이트와 5번 칸의 뒤 18바이트를 싣는다.
    let extra = &sim.writes()[6];
    assert_eq!(extra[2..30], data[QUICK_MACRO_BASE_SIZE..QUICK_MACRO_SIZE]);
    let fifth = 4 * QUICK_MACRO_SIZE + QUICK_MACRO_BASE_SIZE;
    assert_eq!(extra[2 + 4 * QUICK_MACRO_EXTRA_SIZE..132], data[fifth..fifth + 18]);
}

#[test]
fn quick_macro_write_replaces_what_was_there() {
    for sim in both_wire_behaviours() {
        sim.load_quick_macros(&vec![0xAA; QUICK_MACRO_COUNT * QUICK_MACRO_SIZE]);
        let data = sample_quick_macros();

        Keyboard::new(&sim).write_quick_macros(&data).unwrap();

        assert_eq!(sim.quick_macros(), data);
    }
}

#[test]
fn quick_macro_wrong_length_sends_nothing() {
    let sim = SimKeyboard::new();

    // 48바이트 형식 그대로는 받지 않는다. 호출하는 쪽이 76바이트로 맞춰야 한다.
    let result = Keyboard::new(&sim).write_quick_macros(&vec![0; QUICK_MACRO_COUNT * QUICK_MACRO_BASE_SIZE]);

    assert!(matches!(result, Err(WriteError::WrongLength { expected: 912, found: 576 })));
    assert!(sim.log().is_empty());
}

#[test]
fn new_format_needs_firmware_1_6_0() {
    let mut data = vec![0u8; QUICK_MACRO_COUNT * QUICK_MACRO_SIZE];
    data[QUICK_MACRO_SIZE * 3] = crate::quick::HEAD_START;
    data[QUICK_MACRO_SIZE * 3 + 1] = 4;

    let old = SimKeyboard::new().with_version(1, 5, 2);
    let result = Keyboard::new(&old).write_quick_macros(&data);
    assert!(matches!(result, Err(WriteError::NewFormatNotSupported { version: (1, 5, 2) })));
    assert!(old.writes().is_empty());

    let new = SimKeyboard::new().with_version(1, 6, 0);
    Keyboard::new(&new).write_quick_macros(&data).unwrap();
    assert_eq!(new.quick_macros(), data);
}

#[test]
fn old_firmware_is_refused_before_any_write() {
    let sim = SimKeyboard::new().with_version(1, 4, 9);

    let result = Keyboard::new(&sim).write_quick_macros(&sample_quick_macros());

    assert!(matches!(result, Err(WriteError::FirmwareTooOld { version: (1, 4, 9) })));
    assert!(sim.writes().is_empty());
    assert_eq!(sim.log().len(), 1);
}

#[test]
fn quick_macros_that_do_not_stick_are_reported_by_slot() {
    let mut sim = SimKeyboard::new();
    sim.ignore_writes = true;
    let mut on_keyboard = sample_quick_macros();
    sim.load_quick_macros(&on_keyboard);
    // 4번 칸의 앞 영역과 8번 칸의 뒤 영역만 바꿔서 올린다.
    on_keyboard[3 * QUICK_MACRO_SIZE] ^= 0x01;
    on_keyboard[7 * QUICK_MACRO_SIZE + 70] ^= 0x01;

    let result = Keyboard::new(&sim).write_quick_macros(&on_keyboard);

    match result {
        Err(WriteError::QuickMacroMismatch { slots }) => assert_eq!(slots, [3, 7]),
        other => panic!("다른 칸을 알려 줘야 하는데 {other:?}"),
    }
}

#[test]
fn writes_never_touch_the_bootmapper_toggle() {
    let sim = SimKeyboard::new();
    let keyboard = Keyboard::new(&sim);

    keyboard.apply_setting(&Setting::EscToTilde(true)).unwrap();
    keyboard.write_rainbow(&sample_rainbow()).unwrap();
    keyboard.write_quick_macros(&sample_quick_macros()).unwrap();

    assert!(!sim.state.borrow().bootmapper_changed);
    assert!(sim.log().iter().all(|request| !matches!(
        request,
        Request::Get { length, .. } if *length == get_length::TOGGLE_BOOTMAPPER
    )));
}
