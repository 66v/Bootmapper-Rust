//! 퀵 매크로의 새 저장 형식. 펌웨어 2.0.0 부터 키보드에서 녹화하면 이 형식으로 저장된다.
//!
//! 출처는 ps2avrU 저장소 `source/quickmacro.h` 의 설명이다.
//!
//! 칸 하나는 76바이트이고 첫 바이트가 머리표다.
//!
//! - `HEAD_START`(0xFB): 이 칸에서 녹화를 시작했다.
//! - `HEAD_CONTINUE`(0xFD): 앞 칸에서 넘쳐 이어 쓴 칸이다. 이 칸의 매크로 키는 눌러도 재생하지 않는다.
//! - 그 밖의 값: 1.5.x 까지의 예전 형식이다. `macros` 모듈이 다룬다.
//!
//! 머리표 뒤의 바이트는 이렇다.
//!
//! - 1–188: 키. 조합 키(Ctrl·Shift·Alt·GUI)는 처음 나오면 누름, 다시 나오면 뗌이다.
//!   그 밖의 키는 한 바이트가 눌렀다 뗌이다.
//! - `DELAY_FIRST`–`DELAY_LAST`(0xC0–0xEA): 쉼. 0.5초 단위로 1–43개(21.5초까지).
//!   펌웨어는 21.5초가 넘으면 쉼 바이트를 하나 더 쓴다. 이어진 쉼 바이트는 차례로 모두 쉬므로,
//!   쉼 키를 누른 만큼 쉰다. 여기서는 이어진 쉼을 합쳐 한 항목으로 푼다.
//! - `NEXT`(0xFE): 다음 칸에서 이어진다. 다음 칸의 머리표가 `HEAD_CONTINUE` 일 때만 이어 재생한다.
//! - 0, 255: 끝. 칸을 다 채웠으면 끝 표시 없이 끝난다.

use std::fmt;

use crate::keys::{self, KeyKind};
use crate::layout::QUICK_MACRO_SIZE;
use crate::macros::MacroStep;

pub const HEAD_START: u8 = 0xFB;
pub const HEAD_CONTINUE: u8 = 0xFD;
pub const NEXT: u8 = 0xFE;
pub const DELAY_FIRST: u8 = 0xC0;
pub const DELAY_LAST: u8 = 0xEA;
/// 쉼 한 단위(밀리초).
pub const DELAY_UNIT_MS: u32 = 500;
/// 이 형식을 읽고 쓰는 첫 펌웨어 버전.
pub const FIRST_FIRMWARE: (u8, u8, u8) = (2, 0, 0);

/// 녹화 중에 누를 때마다 0.5초 쉼을 더하는 키의 번호. (`keymap.h` 의 `KEY_QUICK_DELAY`)
pub const KEY_DELAY: u8 = keys::QUICK_MACRO_DELAY;

/// 칸의 형식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotFormat {
    /// 1.5.x 까지의 형식. 모든 바이트가 누름과 뗌을 번갈아 뜻한다.
    Legacy,
    /// 새 형식이고, 이 칸에서 녹화를 시작했다.
    Start,
    /// 새 형식이고, 앞 칸에서 이어 쓴 칸이다.
    Continuation,
}

/// 칸의 첫 바이트로 형식을 가른다.
pub fn format_of(slot: &[u8]) -> SlotFormat {
    match slot.first() {
        Some(&HEAD_START) => SlotFormat::Start,
        Some(&HEAD_CONTINUE) => SlotFormat::Continuation,
        _ => SlotFormat::Legacy,
    }
}

/// 퀵 매크로 12칸 가운데 새 형식인 칸이 있는가.
pub fn uses_new_format(data: &[u8]) -> bool {
    uses_new_format_in(data, QUICK_MACRO_SIZE)
}

/// `uses_new_format` 과 같지만 칸 크기를 준다. (펌웨어 2.1.0 은 56바이트, `quick_layout`)
pub fn uses_new_format_in(data: &[u8], slot_size: usize) -> bool {
    data.chunks(slot_size).any(|slot| format_of(slot) != SlotFormat::Legacy)
}

/// 새 형식 칸의 한 항목.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// 눌렀다 뗀다.
    Tap(u8),
    /// 조합 키를 누른다.
    Press(u8),
    /// 조합 키를 뗀다.
    Release(u8),
    /// 0.5초 단위로 쉰다. 이어진 쉼 바이트는 합친 값이다.
    Wait(u16),
}

impl Item {
    /// 쉼이면 그 시간(밀리초).
    pub fn wait_ms(&self) -> Option<u32> {
        match *self {
            Item::Wait(count) => Some(u32::from(count) * DELAY_UNIT_MS),
            _ => None,
        }
    }
}

impl fmt::Display for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Item::Tap(key) => write!(f, "{}", keys::label(key)),
            Item::Press(key) => write!(f, "{} [down]", keys::label(key)),
            Item::Release(key) => write!(f, "{} [up]", keys::label(key)),
            Item::Wait(count) => {
                let ms = u32::from(count) * DELAY_UNIT_MS;
                write!(f, "wait {}.{}s", ms / 1000, ms % 1000 / 100)
            }
        }
    }
}

/// 새 형식 칸 하나를 푼 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub format: SlotFormat,
    pub items: Vec<Item>,
    /// 끝에 "다음 칸에서 이어짐" 표시가 있다.
    pub continues: bool,
    /// 머리표와 표시를 포함해 쓴 바이트 수.
    pub used_bytes: usize,
    /// 이 칸 안에서 누르고 떼지 않은 조합 키. 다음 칸으로 이어지면 거기서 뗄 수 있다.
    pub held_at_end: Vec<u8>,
    /// 뜻을 알 수 없는 바이트를 만나 거기서 멈췄다.
    pub unknown_byte: Option<u8>,
}

/// 새 형식 칸을 푼다. 예전 형식 칸이면 `None`.
///
/// 조합 키의 누름과 뗌은 이 칸 안에서만 센다. 앞 칸에서 누른 조합 키를 이 칸에서 떼면 누름으로
/// 보인다. 칸 여러 개를 이어서 풀려면 `decode_chain` 을 쓴다.
pub fn decode_slot(slot: &[u8]) -> Option<Slot> {
    decode_slot_with_held(slot, Vec::new())
}

/// 앞 칸에서 `held_in` 조합 키가 눌린 채 넘어왔을 때의 새 형식 칸을 푼다. (`held_before` 참고)
pub fn decode_slot_after(slot: &[u8], held_in: &[u8]) -> Option<Slot> {
    decode_slot_with_held(slot, held_in.to_vec())
}

fn decode_slot_with_held(slot: &[u8], mut held: Vec<u8>) -> Option<Slot> {
    let format = format_of(slot);
    if format == SlotFormat::Legacy {
        return None;
    }
    let mut decoded = Slot {
        format,
        items: Vec::new(),
        continues: false,
        used_bytes: 1,
        held_at_end: Vec::new(),
        unknown_byte: None,
    };
    for &byte in slot.iter().skip(1) {
        match byte {
            0 | 0xFF => break,
            NEXT => {
                decoded.continues = true;
                decoded.used_bytes += 1;
                break;
            }
            DELAY_FIRST..=DELAY_LAST => {
                let count = u16::from(byte - DELAY_FIRST + 1);
                match decoded.items.last_mut() {
                    Some(Item::Wait(total)) => *total = total.saturating_add(count),
                    _ => decoded.items.push(Item::Wait(count)),
                }
            }
            key if key < keys::KEY_MAX && keys::kind(key) == KeyKind::Modifier => {
                match held.iter().position(|&down| down == key) {
                    Some(position) => {
                        held.remove(position);
                        decoded.items.push(Item::Release(key));
                    }
                    None => {
                        held.push(key);
                        decoded.items.push(Item::Press(key));
                    }
                }
            }
            key if key < keys::KEY_MAX => decoded.items.push(Item::Tap(key)),
            other => {
                decoded.unknown_byte = Some(other);
                break;
            }
        }
        decoded.used_bytes += 1;
    }
    decoded.held_at_end = held;
    Some(decoded)
}

/// `start` 번 칸에서 시작하는 매크로를 펌웨어가 재생하는 순서대로 푼다.
///
/// 칸 끝에 "다음 칸에서 이어짐"이 있고 다음 칸이 이어 쓴 칸이면 이어서 푼다. 돌려주는 값은
/// 칸마다 하나다. `start` 칸이 새 형식으로 녹화를 시작한 칸이 아니면 빈 목록이다.
pub fn decode_chain(data: &[u8], start: usize) -> Vec<(usize, Slot)> {
    decode_chain_in(data, start, QUICK_MACRO_SIZE)
}

/// `decode_chain` 과 같지만 칸 크기를 준다. (펌웨어 2.1.0 은 56바이트, `quick_layout`)
pub fn decode_chain_in(data: &[u8], start: usize, slot_size: usize) -> Vec<(usize, Slot)> {
    let mut chain = Vec::new();
    let mut held = Vec::new();
    let mut index = start;
    loop {
        let Some(slot) = data.get(index * slot_size..(index + 1) * slot_size) else {
            break;
        };
        let expected = if index == start { SlotFormat::Start } else { SlotFormat::Continuation };
        if format_of(slot) != expected {
            break;
        }
        let Some(decoded) = decode_slot_with_held(slot, held) else {
            break;
        };
        held = decoded.held_at_end.clone();
        let continues = decoded.continues;
        chain.push((index, decoded));
        if !continues {
            break;
        }
        index += 1;
    }
    chain
}

/// 쉼 바이트 하나가 담는 최대 단위 수(21.5초).
pub const WAIT_UNITS_PER_BYTE: u16 = (DELAY_LAST - DELAY_FIRST + 1) as u16;

/// 새 형식 칸을 만들 수 없는 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// 칸(76바이트)에 들어가지 않는다. `needed` 는 머리표와 이어짐 표시를 포함한 바이트 수다.
    TooLong { needed: usize, max: usize },
    /// 새 형식은 조합 키만 누름과 뗌을 나눠 적을 수 있다. 다른 키는 눌렀다 뗌만 된다.
    SplitNonModifier(u8),
    /// 0.5초보다 짧은 쉼.
    EmptyWait,
    /// 매크로에 쓸 수 없는 키 번호.
    BadKey(u8),
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::TooLong { needed, max } => write!(f, "{needed}바이트가 필요한데 칸은 {max}바이트입니다"),
            EncodeError::SplitNonModifier(key) => {
                write!(f, "{} 는 조합 키가 아니어서 누름과 뗌을 나눌 수 없습니다", keys::label(*key))
            }
            EncodeError::EmptyWait => write!(f, "쉼은 0.5초 이상이어야 합니다"),
            EncodeError::BadKey(key) => write!(f, "매크로에 쓸 수 없는 키 번호입니다: {key}"),
        }
    }
}

impl std::error::Error for EncodeError {}

fn is_modifier(key: u8) -> bool {
    key < keys::KEY_MAX && keys::kind(key) == KeyKind::Modifier
}

/// 쉼 `count` 단위(0.5초씩)를 쉼 바이트로 바꾼다. 한 바이트에 21.5초까지 담고, 넘으면 이어서 쓴다.
pub fn wait_bytes(count: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut left = count;
    while left > 0 {
        let part = left.min(WAIT_UNITS_PER_BYTE);
        bytes.push(DELAY_FIRST + (part - 1) as u8);
        left -= part;
    }
    bytes
}

/// 항목들을 새 형식 바이트로 바꾼다. 머리표와 이어짐 표시는 넣지 않는다.
fn item_bytes(items: &[Item]) -> Result<Vec<u8>, EncodeError> {
    let mut bytes = Vec::new();
    for item in items {
        match *item {
            Item::Tap(key) | Item::Press(key) | Item::Release(key) if !keys::is_macro_key(key) => {
                return Err(EncodeError::BadKey(key))
            }
            // 조합 키는 처음 나오면 누름, 다시 나오면 뗌이라 눌렀다 떼려면 두 번 적는다.
            Item::Tap(key) if is_modifier(key) => bytes.extend([key, key]),
            Item::Tap(key) => bytes.push(key),
            Item::Press(key) | Item::Release(key) if !is_modifier(key) => {
                return Err(EncodeError::SplitNonModifier(key))
            }
            Item::Press(key) | Item::Release(key) => bytes.push(key),
            Item::Wait(0) => return Err(EncodeError::EmptyWait),
            Item::Wait(count) => bytes.extend(wait_bytes(count)),
        }
    }
    Ok(bytes)
}

/// 새 형식으로 적었을 때의 바이트 수. 머리표와(`continues` 면) 이어짐 표시를 포함한다.
pub fn encoded_len(items: &[Item], continues: bool) -> Result<usize, EncodeError> {
    Ok(1 + item_bytes(items)?.len() + usize::from(continues))
}

/// 새 형식 칸 하나(76바이트)를 만든다.
///
/// - `resume` 이면 머리표가 `HEAD_CONTINUE` 다. 앞 칸에서 이어지는 칸이고, 이 칸의 키로는 재생하지 않는다.
/// - `continues` 면 끝에 `NEXT` 를 둔다. 다음 칸이 `resume` 칸이어야 펌웨어가 이어 재생한다.
///
/// 남는 바이트는 0(끝 표시)으로 채운다. 조합 키의 누름과 뗌이 짝이 맞는지는 `check_held` 로 본다.
pub fn encode_slot(items: &[Item], resume: bool, continues: bool) -> Result<Vec<u8>, EncodeError> {
    encode_slot_sized(items, resume, continues, QUICK_MACRO_SIZE)
}

/// `encode_slot` 과 같지만 칸 크기를 준다. (펌웨어 2.1.0 은 56바이트, `quick_layout`)
pub fn encode_slot_sized(items: &[Item], resume: bool, continues: bool, size: usize) -> Result<Vec<u8>, EncodeError> {
    let body = item_bytes(items)?;
    let needed = 1 + body.len() + usize::from(continues);
    if needed > size {
        return Err(EncodeError::TooLong { needed, max: size });
    }
    let mut slot = Vec::with_capacity(size);
    slot.push(if resume { HEAD_CONTINUE } else { HEAD_START });
    slot.extend(body);
    if continues {
        slot.push(NEXT);
    }
    slot.resize(size, 0);
    Ok(slot)
}

/// 조합 키의 누름과 뗌이 맞지 않는 곳.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeldError {
    /// 이미 눌린 조합 키를 또 누른다.
    PressedTwice(u8),
    /// 눌리지 않은 조합 키를 뗀다.
    NotPressed(u8),
    /// 다음 칸으로 이어지지 않는데 조합 키가 눌린 채 끝난다.
    HeldAtEnd(Vec<u8>),
}

/// 조합 키의 누름과 뗌을 따라가 본다. `held_in` 은 앞 칸에서 눌린 채 넘어온 키다.
///
/// 맞으면 칸이 끝날 때 눌려 있는 키를 돌려준다. 다음 칸으로 이어지면 거기서 뗄 수 있다.
pub fn check_held(items: &[Item], held_in: &[u8], continues: bool) -> Result<Vec<u8>, HeldError> {
    let mut held = held_in.to_vec();
    for item in items {
        match *item {
            Item::Press(key) => {
                if held.contains(&key) {
                    return Err(HeldError::PressedTwice(key));
                }
                held.push(key);
            }
            Item::Release(key) => match held.iter().position(|&down| down == key) {
                Some(position) => {
                    held.remove(position);
                }
                None => return Err(HeldError::NotPressed(key)),
            },
            // 눌린 조합 키를 눌렀다 떼면 펌웨어는 뗌으로 읽는다.
            Item::Tap(key) if held.contains(&key) => return Err(HeldError::PressedTwice(key)),
            _ => {}
        }
    }
    if !continues && !held.is_empty() {
        return Err(HeldError::HeldAtEnd(held));
    }
    Ok(held)
}

/// `slot` 번 칸이 앞 칸에서 이어지는 칸일 때, 앞 칸들에서 눌린 채 넘어오는 조합 키.
///
/// 이어지는 칸들을 거슬러 올라가 녹화를 시작한 칸을 찾고, 거기서부터 풀어서 구한다. 이어지지 않으면 빈 목록이다.
pub fn held_before(data: &[u8], slot: usize) -> Vec<u8> {
    held_before_in(data, slot, QUICK_MACRO_SIZE)
}

/// `held_before` 와 같지만 칸 크기를 준다. (펌웨어 2.1.0 은 56바이트, `quick_layout`)
pub fn held_before_in(data: &[u8], slot: usize, slot_size: usize) -> Vec<u8> {
    let mut start = slot;
    while start > 0 {
        let Some(bytes) = data.get(start * slot_size..(start + 1) * slot_size) else {
            return Vec::new();
        };
        if format_of(bytes) != SlotFormat::Continuation {
            break;
        }
        start -= 1;
    }
    if start == slot {
        return Vec::new();
    }
    decode_chain_in(data, start, slot_size)
        .into_iter()
        .take_while(|(index, _)| *index < slot)
        .last()
        .filter(|(index, decoded)| *index + 1 == slot && decoded.continues)
        .map(|(_, decoded)| decoded.held_at_end)
        .unwrap_or_default()
}

/// 항목들을 누름과 뗌의 단계로 바꾼다. 쉼은 바로 앞 단계의 쉬는 시간(0.1초 단위)에 더한다.
///
/// 단계 수를 세거나 예전 형식과 같은 모양으로 보여 줄 때 쓴다. 맨 앞의 쉼은 붙일 단계가 없어 빠진다.
pub fn to_steps(items: &[Item]) -> Vec<MacroStep> {
    let mut steps: Vec<MacroStep> = Vec::new();
    for item in items {
        match *item {
            Item::Tap(key) => {
                steps.push(MacroStep::press(key));
                steps.push(MacroStep::release(key));
            }
            Item::Press(key) => steps.push(MacroStep::press(key)),
            Item::Release(key) => steps.push(MacroStep::release(key)),
            Item::Wait(count) => {
                if let Some(last) = steps.last_mut() {
                    let tenths = u8::try_from(count.saturating_mul(5)).unwrap_or(u8::MAX);
                    last.delay = last.delay.saturating_add(tenths);
                }
            }
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u8 = 4;
    const B: u8 = 5;
    const LSHIFT: u8 = 104;

    fn slot(bytes: &[u8]) -> Vec<u8> {
        let mut slot = bytes.to_vec();
        slot.resize(QUICK_MACRO_SIZE, 0);
        slot
    }

    #[test]
    fn header_decides_the_format() {
        assert_eq!(format_of(&slot(&[HEAD_START, A])), SlotFormat::Start);
        assert_eq!(format_of(&slot(&[HEAD_CONTINUE, A])), SlotFormat::Continuation);
        assert_eq!(format_of(&slot(&[A, A])), SlotFormat::Legacy);
        assert_eq!(format_of(&slot(&[])), SlotFormat::Legacy);
        assert_eq!(decode_slot(&slot(&[A, A])), None);
    }

    #[test]
    fn taps_modifiers_and_waits() {
        let decoded = decode_slot(&slot(&[HEAD_START, LSHIFT, A, LSHIFT, 0xC0, 0xC2, B])).unwrap();

        assert_eq!(
            decoded.items,
            [Item::Press(LSHIFT), Item::Tap(A), Item::Release(LSHIFT), Item::Wait(4), Item::Tap(B)]
        );
        assert_eq!(decoded.used_bytes, 7);
        assert!(!decoded.continues);
        assert!(decoded.held_at_end.is_empty());
        let labels: Vec<String> = decoded.items.iter().map(Item::to_string).collect();
        assert_eq!(labels, ["LShift [down]", "A", "LShift [up]", "wait 2.0s", "B"]);
    }

    #[test]
    fn longest_wait_in_one_byte_is_21_5_seconds() {
        let decoded = decode_slot(&slot(&[HEAD_START, DELAY_LAST])).unwrap();

        assert_eq!(decoded.items, [Item::Wait(43)]);
        assert_eq!(decoded.items[0].wait_ms(), Some(21_500));
    }

    #[test]
    fn waits_longer_than_one_byte_add_up() {
        // 쉼 키를 100번 누르면 펌웨어는 43 + 43 + 14 개의 쉼 바이트 셋을 쓴다. 모두 50초다.
        let decoded = decode_slot(&slot(&[HEAD_START, A, DELAY_LAST, DELAY_LAST, DELAY_FIRST + 13, B])).unwrap();

        assert_eq!(decoded.items, [Item::Tap(A), Item::Wait(100), Item::Tap(B)]);
        assert_eq!(decoded.items[1].wait_ms(), Some(50_000));
        assert_eq!(decoded.items[1].to_string(), "wait 50.0s");
    }

    #[test]
    fn a_full_slot_has_no_end_mark() {
        let mut bytes = vec![HEAD_START];
        bytes.extend(std::iter::repeat(A).take(QUICK_MACRO_SIZE - 1));

        let decoded = decode_slot(&bytes).unwrap();

        assert_eq!(decoded.items.len(), 75);
        assert_eq!(decoded.used_bytes, QUICK_MACRO_SIZE);
    }

    #[test]
    fn unknown_bytes_stop_decoding() {
        let decoded = decode_slot(&slot(&[HEAD_START, A, 0xF0, B])).unwrap();

        assert_eq!(decoded.items, [Item::Tap(A)]);
        assert_eq!(decoded.unknown_byte, Some(0xF0));
    }

    /// 12칸짜리 데이터에서 `index` 번 칸을 `bytes` 로 채운다.
    fn put(data: &mut [u8], index: usize, bytes: &[u8]) {
        data[index * QUICK_MACRO_SIZE..(index + 1) * QUICK_MACRO_SIZE].copy_from_slice(&slot(bytes));
    }

    #[test]
    fn chain_follows_continuation_slots_and_carries_held_modifiers() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * 12];
        put(&mut data, 2, &[HEAD_START, LSHIFT, A, NEXT]);
        put(&mut data, 3, &[HEAD_CONTINUE, B, LSHIFT, NEXT]);
        put(&mut data, 4, &[HEAD_CONTINUE, A]);
        put(&mut data, 5, &[HEAD_CONTINUE, B]); // 4번이 이어지지 않으므로 읽지 않는다.

        let chain = decode_chain(&data, 2);

        assert_eq!(chain.iter().map(|(index, _)| *index).collect::<Vec<_>>(), [2, 3, 4]);
        // 3번 칸의 LShift 는 2번 칸에서 누른 것을 떼는 것이다.
        assert_eq!(chain[1].1.items, [Item::Tap(B), Item::Release(LSHIFT)]);
        assert!(chain[2].1.held_at_end.is_empty());
    }

    #[test]
    fn chain_stops_when_the_next_slot_was_recorded_again() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * 12];
        put(&mut data, 0, &[HEAD_START, A, NEXT]);
        put(&mut data, 1, &[HEAD_START, B]);

        let chain = decode_chain(&data, 0);

        assert_eq!(chain.len(), 1);
        assert!(chain[0].1.continues);
    }

    #[test]
    fn chain_from_a_continuation_slot_is_empty() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * 12];
        put(&mut data, 0, &[HEAD_START, A, NEXT]);
        put(&mut data, 1, &[HEAD_CONTINUE, B]);

        assert!(decode_chain(&data, 1).is_empty());
    }

    #[test]
    fn the_last_slot_never_continues_past_the_end() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * 12];
        put(&mut data, 11, &[HEAD_START, A, NEXT]);

        assert_eq!(decode_chain(&data, 11).len(), 1);
    }

    #[test]
    fn steps_put_waits_on_the_step_before() {
        let steps = to_steps(&[Item::Wait(2), Item::Tap(A), Item::Wait(3), Item::Press(LSHIFT)]);

        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1], MacroStep::release(A).with_delay(15));
        assert_eq!(steps[2], MacroStep::press(LSHIFT));
    }

    #[test]
    fn new_format_is_found_in_any_slot() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * 12];
        assert!(!uses_new_format(&data));
        put(&mut data, 7, &[HEAD_CONTINUE, A]);
        assert!(uses_new_format(&data));
    }

    #[test]
    fn encoding_round_trips_through_decoding() {
        let items = vec![
            Item::Press(LSHIFT),
            Item::Tap(A),
            Item::Release(LSHIFT),
            Item::Wait(3),
            Item::Tap(B),
            Item::Tap(LSHIFT),
        ];
        let bytes = encode_slot(&items, false, false).unwrap();
        assert_eq!(bytes.len(), QUICK_MACRO_SIZE);
        assert_eq!(&bytes[..8], &[HEAD_START, LSHIFT, A, LSHIFT, DELAY_FIRST + 2, B, LSHIFT, LSHIFT]);
        assert_eq!(bytes[8], 0);
        let decoded = decode_slot(&bytes).unwrap();
        // 조합 키의 눌렀다 뗌은 누름과 뗌 두 항목으로 풀린다.
        let mut expected = items[..5].to_vec();
        expected.extend([Item::Press(LSHIFT), Item::Release(LSHIFT)]);
        assert_eq!(decoded.items, expected);
        assert!(!decoded.continues);
        assert_eq!(decoded.used_bytes, encoded_len(&items, false).unwrap());
    }

    #[test]
    fn resume_and_continue_set_the_head_and_the_next_mark() {
        let bytes = encode_slot(&[Item::Tap(A)], true, true).unwrap();
        assert_eq!(&bytes[..4], &[HEAD_CONTINUE, A, NEXT, 0]);
        let decoded = decode_slot(&bytes).unwrap();
        assert_eq!(decoded.format, SlotFormat::Continuation);
        assert!(decoded.continues);
    }

    #[test]
    fn long_waits_split_into_bytes_and_add_up_again() {
        assert_eq!(wait_bytes(43), vec![DELAY_LAST]);
        assert_eq!(wait_bytes(44), vec![DELAY_LAST, DELAY_FIRST]);
        assert_eq!(wait_bytes(100), vec![DELAY_LAST, DELAY_LAST, DELAY_FIRST + 13]);
        let bytes = encode_slot(&[Item::Tap(A), Item::Wait(100)], false, false).unwrap();
        assert_eq!(decode_slot(&bytes).unwrap().items, vec![Item::Tap(A), Item::Wait(100)]);
    }

    #[test]
    fn encoding_refuses_what_the_firmware_cannot_play() {
        assert_eq!(encode_slot(&[Item::Press(A)], false, false), Err(EncodeError::SplitNonModifier(A)));
        assert_eq!(encode_slot(&[Item::Wait(0)], false, false), Err(EncodeError::EmptyWait));
        assert_eq!(encode_slot(&[Item::Tap(240)], false, false), Err(EncodeError::BadKey(240)));
        let full = vec![Item::Tap(A); QUICK_MACRO_SIZE - 1];
        assert!(encode_slot(&full, false, false).is_ok());
        assert_eq!(
            encode_slot(&full, false, true),
            Err(EncodeError::TooLong { needed: QUICK_MACRO_SIZE + 1, max: QUICK_MACRO_SIZE })
        );
    }

    #[test]
    fn held_modifiers_must_be_released_unless_the_macro_continues() {
        let press = [Item::Press(LSHIFT), Item::Tap(A)];
        assert_eq!(check_held(&press, &[], false), Err(HeldError::HeldAtEnd(vec![LSHIFT])));
        assert_eq!(check_held(&press, &[], true), Ok(vec![LSHIFT]));
        assert_eq!(check_held(&[Item::Release(LSHIFT)], &[LSHIFT], false), Ok(vec![]));
        assert_eq!(check_held(&[Item::Release(LSHIFT)], &[], false), Err(HeldError::NotPressed(LSHIFT)));
        assert_eq!(check_held(&[Item::Tap(LSHIFT)], &[LSHIFT], true), Err(HeldError::PressedTwice(LSHIFT)));
    }

    #[test]
    fn held_before_follows_the_chain_back_to_its_start() {
        let mut data = vec![0u8; QUICK_MACRO_SIZE * 12];
        put(&mut data, 2, &[HEAD_START, LSHIFT, A, NEXT]);
        put(&mut data, 3, &[HEAD_CONTINUE, B, NEXT]);
        put(&mut data, 4, &[HEAD_CONTINUE, LSHIFT]);
        assert_eq!(held_before(&data, 2), Vec::<u8>::new());
        assert_eq!(held_before(&data, 3), vec![LSHIFT]);
        assert_eq!(held_before(&data, 4), vec![LSHIFT]);
        // 앞 칸이 이어지지 않으면 넘어오는 키가 없다.
        put(&mut data, 3, &[HEAD_CONTINUE, B]);
        assert_eq!(held_before(&data, 4), Vec::<u8>::new());
    }
}
