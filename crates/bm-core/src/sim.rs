//! 시험용 가짜 키보드. 펌웨어 `vusb.c` 의 요청 처리 순서를 그대로 흉내 낸다.
//!
//! 흉내 내는 범위는 이 프로그램이 쓰는 요청뿐이다.
//!
//! - 쓰기 데이터를 8바이트씩 나눠 받고, 옵션 쓰기에서는 패킷마다 둘째 바이트를 옵션 번호로 읽는다.
//!   둘째 바이트가 0 이고 길이가 8 이면 부트로더로 넘어간다. (`usbFunctionWrite`)
//! - 리포트 ID 2 쓰기는 바로 앞의 준비 요청에 따라 무지개 색이나 퀵 매크로로 받는다.
//!   준비 요청이 없었으면 버린다. (`usbFunctionSetup` 의 `readyForNext`)
//! - 퀵 매크로는 첫 패킷의 앞 2바이트를 버리고 이어서 쓰며, 영역 끝을 넘는 부분은 버린다.
//!   (`updateQuickMacro`, `updateQuickMacroExtra`)

use std::cell::RefCell;
use std::convert::Infallible;

use crate::device_info::{
    BIT_ESC_TO_TILDE, BIT_LED_OFF_DEFAULT, OFFSET_COLORS, OFFSET_DEBOUNCE, OFFSET_ENABLE_OPTION,
    OFFSET_FADE_TYPE, OFFSET_FIRMWARE, OFFSET_FN_LOCK, OFFSET_FULL_LED_BRIGHTNESS,
    OFFSET_FULL_LED_MODE, OFFSET_KEY_COLOR, OFFSET_KEY_EVENT_MODE, OFFSET_LOCK_LED,
    OFFSET_NUMLOCK_LAYER, OFFSET_RAINBOW, OFFSET_RGB_BRIGHTNESS, OFFSET_RGB_MODE, OFFSET_SIZE,
    OFFSET_TRANSITION_DELAY, OFFSET_VERSION,
};
use crate::layout::{
    QUICK_MACRO_BASE_SIZE, QUICK_MACRO_COUNT, QUICK_MACRO_EXTRA_SIZE, QUICK_MACRO_SIZE,
};
use crate::protocol::{
    get_length, option_index, ready_length, INFO_SIZE, REPORT_ID_BOOT, REPORT_ID_OPTION,
    WRITE_CHUNK_SIZE,
};
use crate::transport::FeatureTransport;

/// 가짜 키보드가 받은 요청 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    Get { report_id: u8, length: usize },
    Set(Vec<u8>),
}

/// 리포트 ID 2 쓰기를 무엇으로 받을지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ready {
    Nothing,
    Rainbow,
    QuickBase(usize),
    QuickExtra(usize),
}

pub(crate) struct State {
    pub info: Vec<u8>,
    /// 퀵 매크로의 앞 48바이트 영역. 12칸이 이어져 있다.
    pub base: Vec<u8>,
    /// 퀵 매크로의 뒤 28바이트 영역. 12칸이 이어져 있다.
    pub extra: Vec<u8>,
    pub log: Vec<Request>,
    pub entered_bootloader: bool,
    /// 부트로더로 넘어갈 때 EEPROM 에 '머물라'는 표시를 썼는가.
    pub stay_flag_written: bool,
    pub bootmapper_changed: bool,
    /// 영역 끝을 넘어서 버린 바이트 수.
    pub dropped: usize,
    /// 준비 요청 없이 온 리포트 ID 2 쓰기의 수.
    pub unprepared_writes: usize,
    ready: Ready,
    rainbow_count: u8,
}

pub(crate) struct SimKeyboard {
    pub state: RefCell<State>,
    /// OS 가 짧은 쓰기를 이 길이까지 이 값으로 채워서 내보내는 경우를 흉내 낸다.
    pub padding: Option<(usize, u8)>,
    /// 참이면 쓰기를 받고도 아무것도 바꾸지 않는다. 확인 단계가 잡아내는지 시험할 때 쓴다.
    pub ignore_writes: bool,
    /// RGB 밝기의 한도. 펌웨어는 LED 개수에 따라 이 값을 넘는 밝기를 낮춘다.
    pub rgb_brightness_limit: u8,
}

impl SimKeyboard {
    /// 펌웨어 1.5.2 (GB 스플릿) 로 만든다.
    pub fn new() -> Self {
        let mut info = vec![0u8; get_length::INFO];
        info[OFFSET_SIZE] = INFO_SIZE as u8;
        info[OFFSET_ENABLE_OPTION] = 0xFF;
        info[OFFSET_FN_LOCK] = 0xFF;
        info[OFFSET_VERSION..OFFSET_VERSION + 3].copy_from_slice(&[1, 5, 2]);
        info[OFFSET_FIRMWARE] = 2;
        SimKeyboard {
            state: RefCell::new(State {
                info,
                base: vec![0xFF; QUICK_MACRO_COUNT * QUICK_MACRO_BASE_SIZE],
                extra: vec![0xFF; QUICK_MACRO_COUNT * QUICK_MACRO_EXTRA_SIZE],
                log: Vec::new(),
                entered_bootloader: false,
                stay_flag_written: false,
                bootmapper_changed: false,
                dropped: 0,
                unprepared_writes: 0,
                ready: Ready::Nothing,
                rainbow_count: 0,
            }),
            padding: None,
            ignore_writes: false,
            rgb_brightness_limit: 255,
        }
    }

    pub fn with_version(self, major: u8, minor: u8, patch: u8) -> Self {
        self.state.borrow_mut().info[OFFSET_VERSION..OFFSET_VERSION + 3]
            .copy_from_slice(&[major, minor, patch]);
        self
    }

    pub fn with_padding(mut self, length: usize, value: u8) -> Self {
        self.padding = Some((length, value));
        self
    }

    /// 퀵 매크로 12칸(칸마다 76바이트)을 EEPROM 에 미리 넣어 둔다.
    pub fn load_quick_macros(&self, data: &[u8]) {
        let mut state = self.state.borrow_mut();
        for (index, slot) in data.chunks(QUICK_MACRO_SIZE).enumerate() {
            let base = index * QUICK_MACRO_BASE_SIZE;
            let extra = index * QUICK_MACRO_EXTRA_SIZE;
            state.base[base..base + QUICK_MACRO_BASE_SIZE]
                .copy_from_slice(&slot[..QUICK_MACRO_BASE_SIZE]);
            state.extra[extra..extra + QUICK_MACRO_EXTRA_SIZE]
                .copy_from_slice(&slot[QUICK_MACRO_BASE_SIZE..]);
        }
    }

    /// EEPROM 에 있는 퀵 매크로 12칸을 칸마다 76바이트로 이어 붙여 돌려준다.
    pub fn quick_macros(&self) -> Vec<u8> {
        let state = self.state.borrow();
        let mut all = Vec::new();
        for index in 0..QUICK_MACRO_COUNT {
            let base = index * QUICK_MACRO_BASE_SIZE;
            let extra = index * QUICK_MACRO_EXTRA_SIZE;
            all.extend(&state.base[base..base + QUICK_MACRO_BASE_SIZE]);
            all.extend(&state.extra[extra..extra + QUICK_MACRO_EXTRA_SIZE]);
        }
        all
    }

    pub fn log(&self) -> Vec<Request> {
        self.state.borrow().log.clone()
    }

    /// 받은 쓰기만 차례로 돌려준다.
    pub fn writes(&self) -> Vec<Vec<u8>> {
        self.log()
            .into_iter()
            .filter_map(|request| match request {
                Request::Set(data) => Some(data),
                Request::Get { .. } => None,
            })
            .collect()
    }

    fn apply_option(&self, state: &mut State, chunk: &[u8]) {
        let at = |position: usize| chunk.get(position).copied().unwrap_or(0);
        let index = at(1);
        let value = at(2);
        let color = [at(2), at(3), at(4)];
        let set_bit = |byte: &mut u8, bit: u8, on: bool| {
            // 0 이 켜짐이다.
            if on {
                *byte &= !(1 << bit);
            } else {
                *byte |= 1 << bit;
            }
        };

        match index {
            option_index::COLOR_RAINBOW => {
                let count = usize::from(state.rainbow_count);
                if (1..4).contains(&count) {
                    let first = OFFSET_RAINBOW + (count * 2 - 2) * 3;
                    state.info[first..first + 3].copy_from_slice(&color);
                    state.info[first + 3..first + 6].copy_from_slice(&[at(5), at(6), at(7)]);
                } else if count == 4 {
                    let last = OFFSET_RAINBOW + 6 * 3;
                    state.info[last..last + 3].copy_from_slice(&color);
                }
                state.rainbow_count = state.rainbow_count.saturating_add(1);
            }
            0x11..=0x13 => {
                let first = OFFSET_COLORS + usize::from(index - option_index::COLOR_1) * 3;
                state.info[first..first + 3].copy_from_slice(&color);
            }
            option_index::RGB_MODE => state.info[OFFSET_RGB_MODE] = if value >= 5 { 0 } else { value },
            option_index::RGB_BRIGHTNESS => {
                state.info[OFFSET_RGB_BRIGHTNESS] = value.max(1).min(self.rgb_brightness_limit)
            }
            option_index::KEY_EVENT_MODE => state.info[OFFSET_KEY_EVENT_MODE] = value,
            option_index::KEY_COLOR => {
                state.info[OFFSET_KEY_COLOR..OFFSET_KEY_COLOR + 3].copy_from_slice(&color)
            }
            option_index::FADE_TYPE => state.info[OFFSET_FADE_TYPE] = value,
            option_index::TRANSITION_DELAY => state.info[OFFSET_TRANSITION_DELAY] = value,
            option_index::FULL_LED_MODE => state.info[OFFSET_FULL_LED_MODE] = value,
            option_index::FULL_LED_BRIGHTNESS => state.info[OFFSET_FULL_LED_BRIGHTNESS] = value,
            option_index::ESC_TO_TILDE => {
                set_bit(&mut state.info[OFFSET_ENABLE_OPTION], BIT_ESC_TO_TILDE, value != 0)
            }
            option_index::LED_OFF_AT_POWER_ON => {
                set_bit(&mut state.info[OFFSET_ENABLE_OPTION], BIT_LED_OFF_DEFAULT, value != 0)
            }
            option_index::FN_LOCK_LED => state.info[OFFSET_FN_LOCK] = value,
            0x85..=0x87 => {
                state.info[OFFSET_LOCK_LED + usize::from(index - option_index::LOCK_LED_NUM)] = value
            }
            option_index::NUMLOCK_LAYER => {
                if value < 4 {
                    state.info[OFFSET_NUMLOCK_LAYER] = value;
                }
            }
            option_index::DEBOUNCE => state.info[OFFSET_DEBOUNCE] = value.min(100),
            _ => {} // 모르는 옵션 번호는 아무 일도 하지 않는다.
        }
    }

    /// 퀵 매크로 영역에 이어서 쓴다. 영역 끝을 넘는 부분은 버린다.
    fn write_quick(&self, state: &mut State, to_extra: bool, first_slot: usize, wire: &[u8]) {
        let slot_size = if to_extra { QUICK_MACRO_EXTRA_SIZE } else { QUICK_MACRO_BASE_SIZE };
        let mut address = first_slot * slot_size;
        let mut is_head = true;
        for chunk in wire.chunks(WRITE_CHUNK_SIZE) {
            let mut bytes = chunk;
            if is_head {
                is_head = false;
                if bytes.len() < 2 {
                    continue;
                }
                bytes = &bytes[2..];
            }
            let region = if to_extra { &mut state.extra } else { &mut state.base };
            let room = region.len().saturating_sub(address);
            let kept = bytes.len().min(room);
            if !self.ignore_writes {
                region[address..address + kept].copy_from_slice(&bytes[..kept]);
            }
            state.dropped += bytes.len() - kept;
            address += kept;
        }
    }
}

impl FeatureTransport for &SimKeyboard {
    type Error = Infallible;

    fn get_feature(&self, report_id: u8, length: usize) -> Result<Vec<u8>, Infallible> {
        let mut state = self.state.borrow_mut();
        state.log.push(Request::Get { report_id, length });

        // OS 는 응답이 없는 자리를 건드리지 않는다. 버퍼의 첫 바이트는 호출자가 넣은 리포트 ID 다.
        let mut response = vec![0u8; length];
        response[0] = report_id;

        let base_slots = get_length::QUICK_MACRO_1..get_length::QUICK_MACRO_1 + QUICK_MACRO_COUNT;
        let extra_slots =
            get_length::QUICK_MACRO_EXTRA_1..get_length::QUICK_MACRO_EXTRA_1 + QUICK_MACRO_COUNT;

        if report_id == REPORT_ID_BOOT {
            if length == ready_length::RAINBOW {
                state.ready = Ready::Rainbow;
            } else if base_slots.contains(&length) {
                state.ready = Ready::QuickBase(length - get_length::QUICK_MACRO_1);
            } else if extra_slots.contains(&length) {
                state.ready = Ready::QuickExtra(length - get_length::QUICK_MACRO_EXTRA_1);
            }
        } else if report_id == REPORT_ID_OPTION {
            if length == get_length::INFO {
                response.copy_from_slice(&state.info);
            } else if length == get_length::TOGGLE_BOOTMAPPER {
                state.bootmapper_changed = true;
            } else if base_slots.contains(&length) {
                let start = (length - get_length::QUICK_MACRO_1) * QUICK_MACRO_BASE_SIZE;
                response[..QUICK_MACRO_BASE_SIZE]
                    .copy_from_slice(&state.base[start..start + QUICK_MACRO_BASE_SIZE]);
            } else if extra_slots.contains(&length) {
                let start = (length - get_length::QUICK_MACRO_EXTRA_1) * QUICK_MACRO_EXTRA_SIZE;
                response[..QUICK_MACRO_EXTRA_SIZE]
                    .copy_from_slice(&state.extra[start..start + QUICK_MACRO_EXTRA_SIZE]);
            }
        }
        Ok(response)
    }

    fn set_feature(&self, data: &[u8]) -> Result<(), Infallible> {
        let mut state = self.state.borrow_mut();
        state.log.push(Request::Set(data.to_vec()));

        let mut wire = data.to_vec();
        if let Some((length, value)) = self.padding {
            if wire.len() < length {
                wire.resize(length, value);
            }
        }

        match wire[0] {
            REPORT_ID_OPTION => {
                for chunk in wire.chunks(WRITE_CHUNK_SIZE) {
                    let index = chunk.get(1).copied().unwrap_or(0);
                    if index == option_index::BOOTLOADER && chunk.len() == WRITE_CHUNK_SIZE {
                        state.entered_bootloader = true;
                        if chunk[2] == crate::bootloader::ENTER_AND_STAY {
                            state.stay_flag_written = true;
                        }
                    } else if index == option_index::BOOTMAPPER {
                        state.bootmapper_changed = true;
                    } else if !self.ignore_writes {
                        self.apply_option(&mut state, chunk);
                    }
                }
            }
            REPORT_ID_BOOT => {
                let ready = std::mem::replace(&mut state.ready, Ready::Nothing);
                match ready {
                    Ready::Nothing => state.unprepared_writes += 1,
                    Ready::Rainbow => {
                        state.rainbow_count = 0;
                        for chunk in wire.chunks(WRITE_CHUNK_SIZE) {
                            if !self.ignore_writes {
                                self.apply_option(&mut state, chunk);
                            }
                        }
                    }
                    Ready::QuickBase(slot) => self.write_quick(&mut state, false, slot, &wire),
                    Ready::QuickExtra(slot) => self.write_quick(&mut state, true, slot, &wire),
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// 시험용 가짜 부트로더. bootloadHID 의 처리 순서에, 이 키보드의 부트로더가 더한 명령을 얹었다.
pub(crate) struct SimBootloader {
    pub state: RefCell<BootState>,
    /// 장치 정보로 돌려줄 페이지 크기와 플래시 크기.
    pub page_size: u16,
    pub flash_size: u32,
}

pub(crate) struct BootState {
    pub flash: Vec<u8>,
    pub log: Vec<Request>,
    /// 지운 페이지의 시작 주소. 쓴 순서대로다.
    pub erased_pages: Vec<u32>,
    /// 펌웨어로 돌아가라는 명령을 받았을 때의 리포트.
    pub left_with: Option<Vec<u8>>,
    pub eeprom_cleared: bool,
    pub led_count_cleared: bool,
    pub eeprom_written: bool,
}

impl SimBootloader {
    /// 플래시 전체를 `fill` 로 채운 ATmega32A 부트로더를 만든다.
    pub fn new(fill: u8) -> Self {
        SimBootloader {
            state: RefCell::new(BootState {
                flash: vec![fill; crate::bootloader::FLASH_SIZE as usize],
                log: Vec::new(),
                erased_pages: Vec::new(),
                left_with: None,
                eeprom_cleared: false,
                led_count_cleared: false,
                eeprom_written: false,
            }),
            page_size: crate::bootloader::PAGE_SIZE as u16,
            flash_size: crate::bootloader::FLASH_SIZE,
        }
    }

    pub fn flash(&self, start: u32, length: usize) -> Vec<u8> {
        self.state.borrow().flash[start as usize..start as usize + length].to_vec()
    }

    pub fn writes(&self) -> Vec<Vec<u8>> {
        self.state
            .borrow()
            .log
            .iter()
            .filter_map(|request| match request {
                Request::Set(data) => Some(data.clone()),
                Request::Get { .. } => None,
            })
            .collect()
    }
}

impl FeatureTransport for &SimBootloader {
    type Error = Infallible;

    fn get_feature(&self, report_id: u8, length: usize) -> Result<Vec<u8>, Infallible> {
        self.state.borrow_mut().log.push(Request::Get { report_id, length });
        // bootloadHID 는 어떤 읽기 요청에도 장치 정보 7바이트를 돌려준다.
        let mut response = vec![0u8; length];
        response[0] = 1;
        response[1..3].copy_from_slice(&self.page_size.to_le_bytes());
        response[3..7].copy_from_slice(&self.flash_size.to_le_bytes());
        Ok(response)
    }

    fn set_feature(&self, data: &[u8]) -> Result<(), Infallible> {
        let mut state = self.state.borrow_mut();
        state.log.push(Request::Set(data.to_vec()));

        if data[0] == crate::bootloader::REPORT_ID_PAGE {
            // 주소는 아래 2바이트만 쓴다. (플래시가 64KB 이하인 칩)
            let mut address = usize::from(u16::from_le_bytes([data[1], data[2]]));
            let page_size = usize::from(self.page_size);
            for &byte in &data[4..] {
                if address % page_size == 0 {
                    state.erased_pages.push(address as u32);
                    let end = (address + page_size).min(state.flash.len());
                    state.flash[address..end].fill(0xFF);
                }
                if address < state.flash.len() {
                    state.flash[address] = byte;
                }
                address += 1;
            }
        } else {
            match data.get(1).copied() {
                Some(crate::bootloader::command::CLEAR_LED_COUNT) => state.led_count_cleared = true,
                Some(crate::bootloader::command::CLEAR_EEPROM) => state.eeprom_cleared = true,
                Some(crate::bootloader::command::WRITE_EEPROM) => state.eeprom_written = true,
                _ => state.left_with = Some(data.to_vec()),
            }
        }
        Ok(())
    }
}
