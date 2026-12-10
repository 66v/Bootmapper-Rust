//! 플래시 쓰기의 시험. 가짜 부트로더(`sim::SimBootloader`)에 보내고 플래시가 어떻게 됐는지 본다.

use std::convert::Infallible;

use crate::bootloader::{Bootloader, FlashError, FlashPlan, Page, PAGE_REPORT_SIZE, PAGE_SIZE};
use crate::device_info::FirmwareKind;
use crate::keyboard::{enter_bootloader_packet, restart_packet, Keyboard};
use crate::layout::{BoardLayout, BOOTLOADER_ADDRESS, CUSTOM_MACRO_COUNT, CUSTOM_MACRO_SIZE};
use crate::sim::{Request, SimBootloader, SimKeyboard};

/// 시험 전에 플래시 전체를 채워 두는 값. 건드리지 않은 자리를 알아보는 데 쓴다.
const UNTOUCHED: u8 = 0x55;

fn gb() -> BoardLayout {
    BoardLayout::for_firmware(FirmwareKind::Gb).unwrap()
}

/// 자리마다 값이 다른 데이터.
fn pattern(length: usize, seed: usize) -> Vec<u8> {
    (0..length).map(|position| ((position * 7 + seed) % 251) as u8).collect()
}

fn plan(address: u32, current: &[u8], wanted: &[u8]) -> FlashPlan {
    FlashPlan::new::<Infallible>(address, current, wanted).unwrap()
}

#[test]
fn keymap_lands_at_its_address_and_neighbours_stay() {
    let layout = gb();
    let sim = SimBootloader::new(UNTOUCHED);
    let keymap = pattern(layout.keymap_size(), 1);
    let pages = plan(layout.keymap_address, &vec![0; keymap.len()], &keymap).pages_to_write(true);

    Bootloader::new(&sim).write_pages(&layout, &pages, |_, _| {}).unwrap();

    assert_eq!(sim.flash(layout.keymap_address, keymap.len()), keymap);
    // 마지막 페이지의 남는 32바이트는 지워진 플래시의 값이다.
    assert!(sim.flash(0x67E0, 32).iter().all(|&byte| byte == 0xFF));
    // 바로 앞(듀얼 액션)과 바로 뒤(커스텀 매크로)는 그대로다.
    assert!(sim.flash(layout.dual_action_address, 128).iter().all(|&byte| byte == UNTOUCHED));
    assert!(sim.flash(layout.custom_macro_address, 128).iter().all(|&byte| byte == UNTOUCHED));
    assert_eq!(sim.state.borrow().erased_pages, [0x6600, 0x6680, 0x6700, 0x6780]);
}

#[test]
fn only_changed_pages_are_erased() {
    let layout = gb();
    let sim = SimBootloader::new(UNTOUCHED);
    let current = pattern(CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE, 3);
    let mut wanted = current.clone();
    wanted[168 * 4 + 10] ^= 0x01; // 5번 매크로. 0x6800 + 682 는 여섯째 페이지(0x6A80)다.
    let pages = plan(layout.custom_macro_address, &current, &wanted).pages_to_write(false);

    Bootloader::new(&sim).write_pages(&layout, &pages, |_, _| {}).unwrap();

    assert_eq!(sim.state.borrow().erased_pages, [0x6A80]);
    assert_eq!(sim.flash(0x6A80, PAGE_SIZE), wanted[5 * PAGE_SIZE..6 * PAGE_SIZE]);
}

#[test]
fn requests_are_info_first_then_one_report_per_page() {
    let layout = gb();
    let sim = SimBootloader::new(UNTOUCHED);
    let table = pattern(128, 9);
    let pages = plan(layout.dual_action_address, &[0; 128], &table).pages_to_write(true);
    let mut progress = Vec::new();

    Bootloader::new(&sim)
        .write_pages(&layout, &pages, |done, total| progress.push((done, total)))
        .unwrap();

    let log = sim.state.borrow().log.clone();
    assert_eq!(log[0], Request::Get { report_id: 1, length: 132 });
    match &log[1] {
        Request::Set(report) => {
            assert_eq!(report.len(), PAGE_REPORT_SIZE);
            assert_eq!(report[..4], [2, 0x80, 0x65, 0x00]);
            assert_eq!(report[4..], table[..]);
        }
        other => panic!("페이지 쓰기가 와야 할 자리에 {other:?}"),
    }
    assert_eq!(log.len(), 2);
    assert_eq!(progress, [(1, 1)]);
}

#[test]
fn unknown_bootloader_gets_no_writes() {
    let layout = gb();
    let mut sim = SimBootloader::new(UNTOUCHED);
    sim.page_size = 64;
    let pages = plan(layout.keymap_address, &[0; 480], &pattern(480, 1)).pages_to_write(true);

    let result = Bootloader::new(&sim).write_pages(&layout, &pages, |_, _| {});

    assert!(matches!(result, Err(FlashError::UnexpectedDevice(_))));
    assert!(sim.writes().is_empty());
}

#[test]
fn one_bad_page_stops_every_write() {
    let layout = gb();
    let sim = SimBootloader::new(UNTOUCHED);
    let mut pages = plan(layout.keymap_address, &[0; 480], &pattern(480, 1)).pages_to_write(true);
    // 마지막에 부트로더 주소가 끼어든 경우. 앞의 정상 페이지도 쓰지 않아야 한다.
    pages.push(Page { address: BOOTLOADER_ADDRESS, data: [0; PAGE_SIZE] });

    let result = Bootloader::new(&sim).write_pages(&layout, &pages, |_, _| {});

    assert!(matches!(result, Err(FlashError::OutsideDataArea { address: 0x7000 })));
    assert!(sim.writes().is_empty());
    assert!(sim.flash(0, 32768).iter().all(|&byte| byte == UNTOUCHED));
}

#[test]
fn firmware_code_is_refused_too() {
    let layout = gb();
    let sim = SimBootloader::new(UNTOUCHED);
    let pages = [Page { address: 0x0000, data: [0; PAGE_SIZE] }];

    let result = Bootloader::new(&sim).write_pages(&layout, &pages, |_, _| {});

    assert!(matches!(result, Err(FlashError::OutsideDataArea { address: 0 })));
    assert!(sim.writes().is_empty());
}

#[test]
fn empty_page_list_is_an_error() {
    let sim = SimBootloader::new(UNTOUCHED);

    let result = Bootloader::new(&sim).write_pages(&gb(), &[], |_, _| {});

    assert!(matches!(result, Err(FlashError::NothingToWrite)));
    assert!(sim.state.borrow().log.is_empty());
}

#[test]
fn all_three_regions_never_touch_firmware_or_bootloader() {
    for kind in [FirmwareKind::Gb, FirmwareKind::Gb4u, FirmwareKind::Gb4uAikon] {
        let layout = BoardLayout::for_firmware(kind).unwrap();
        let sim = SimBootloader::new(UNTOUCHED);
        let bootloader = Bootloader::new(&sim);
        let regions = [
            (layout.dual_action_address, 128),
            (layout.keymap_address, layout.keymap_size()),
            (layout.custom_macro_address, CUSTOM_MACRO_COUNT * CUSTOM_MACRO_SIZE),
        ];
        for (address, size) in regions {
            let pages = plan(address, &vec![0; size], &pattern(size, 5)).pages_to_write(true);
            bootloader.write_pages(&layout, &pages, |_, _| {}).unwrap();
        }

        let start = layout.data_area_start();
        assert!(sim.flash(0, start as usize).iter().all(|&byte| byte == UNTOUCHED), "{kind}");
        assert!(sim.flash(BOOTLOADER_ADDRESS, 4096).iter().all(|&byte| byte == UNTOUCHED), "{kind}");
        let state = sim.state.borrow();
        assert!(state.erased_pages.iter().all(|&page| page >= start && page < BOOTLOADER_ADDRESS));
    }
}

#[test]
fn leaving_after_a_write_uses_the_old_tools_form() {
    let layout = gb();
    let sim = SimBootloader::new(UNTOUCHED);
    let bootloader = Bootloader::new(&sim);
    let keymap = pattern(layout.keymap_size(), 1);
    let pages = plan(layout.keymap_address, &vec![0; keymap.len()], &keymap).pages_to_write(true);
    bootloader.write_pages(&layout, &pages, |_, _| {}).unwrap();

    bootloader.leave_after(pages.last().unwrap()).unwrap();

    let state = sim.state.borrow();
    let last = &keymap[3 * PAGE_SIZE..];
    assert_eq!(state.left_with, Some(vec![1, 0x80, 0x67, 0x00, last[0], last[1], last[2]]));
    assert!(!state.eeprom_cleared && !state.led_count_cleared && !state.eeprom_written);
}

#[test]
fn leaving_without_a_write_is_the_set_keyboard_command() {
    let sim = SimBootloader::new(UNTOUCHED);

    Bootloader::new(&sim).leave().unwrap();

    let state = sim.state.borrow();
    assert_eq!(state.left_with, Some(vec![1, 0x01, 0, 0, 0, 0, 0]));
    assert!(!state.eeprom_cleared && !state.led_count_cleared && !state.eeprom_written);
    assert!(state.erased_pages.is_empty());
}

#[test]
fn entering_the_bootloader_sets_the_stay_flag_like_the_old_client() {
    let sim = SimKeyboard::new();

    Keyboard::new(&sim).enter_bootloader().unwrap();

    assert_eq!(enter_bootloader_packet(), [1, 0x00, 0xFF, 0, 0, 0, 0, 0]);
    assert_eq!(sim.writes(), [enter_bootloader_packet().to_vec()]);
    let state = sim.state.borrow();
    assert!(state.entered_bootloader);
    assert!(state.stay_flag_written);
}

#[test]
fn restart_does_not_set_the_stay_flag() {
    let sim = SimKeyboard::new();

    Keyboard::new(&sim).restart().unwrap();

    assert_eq!(restart_packet(), [1, 0x00, 0x00, 0, 0, 0, 0, 0]);
    let state = sim.state.borrow();
    assert!(state.entered_bootloader);
    assert!(!state.stay_flag_written);
}
