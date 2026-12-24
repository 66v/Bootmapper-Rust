//! 매크로 한 칸의 바이트를 풀고 만드는 일.
//!
//! 매크로는 두 가지다.
//!
//! - **커스텀 매크로**: 한 칸 168바이트. 키 번호 1바이트와 속성 1바이트가 한 쌍이다.
//!   속성의 아래 7비트는 이 단계 뒤에 쉴 시간(0.1초 단위)이다.
//! - **퀵 매크로**: 한 칸 76바이트(1.5.0 이전은 48바이트). 키 번호만 1바이트씩 적는다.
//!
//! 두 가지 모두 펌웨어는 누름과 뗌을 따로 적지 않는다. 같은 번호가 처음 나오면 누름,
//! 다시 나오면 뗌으로 본다(`macrobuffer.c`). 커스텀 매크로 속성의 맨 위 비트에 누름 표시가
//! 있지만 펌웨어는 읽지 않는다(`custommacro.c`). 그래서 여기서도 나온 순서로 누름과 뗌을 정한다.
//!
//! 칸의 끝은 키 번호 0 또는 255 다. 펌웨어는 여기서 재생을 멈춘다.
//!
//! 펌웨어 2.0.0 부터 키보드에서 녹화한 퀵 매크로는 새 형식이다. `decode` 는 칸의 첫 바이트로
//! 형식을 가려 둘 다 읽는다. 새 형식의 자세한 모양과 칸 이어 읽기는 `quick` 모듈에 있다.
//! `encode` 는 예전 형식만 만든다. 예전 형식은 2.0.0 에서도 그대로 재생된다.

use std::fmt;

use crate::keys;

/// 커스텀 매크로의 쉬는 시간 한 단위(밀리초).
pub const DELAY_UNIT_MS: u32 = 100;
/// 속성 바이트에 적을 수 있는 가장 긴 쉬는 시간.
pub const DELAY_MAX: u8 = 0x7F;

const DOWN_BIT: u8 = 0x80;

/// 매크로의 한 단계. 키 하나를 누르거나 뗀다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroStep {
    pub key: u8,
    /// 참이면 누름, 거짓이면 뗌.
    pub press: bool,
    /// 이 단계 뒤에 쉴 시간. 0.1초 단위다. 퀵 매크로는 항상 0 이다.
    pub delay: u8,
}

impl MacroStep {
    pub fn press(key: u8) -> Self {
        MacroStep { key, press: true, delay: 0 }
    }

    pub fn release(key: u8) -> Self {
        MacroStep { key, press: false, delay: 0 }
    }

    pub fn with_delay(self, delay: u8) -> Self {
        MacroStep { delay, ..self }
    }
}

/// 매크로 종류. 한 단계가 차지하는 바이트 수가 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroKind {
    Custom,
    Quick,
}

impl MacroKind {
    /// 한 단계의 바이트 수.
    pub fn step_size(self) -> usize {
        match self {
            MacroKind::Custom => 2,
            MacroKind::Quick => 1,
        }
    }
}

/// 칸 하나를 푼 결과.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decoded {
    pub steps: Vec<MacroStep>,
    /// 끝 표시 앞까지 쓴 바이트 수.
    pub used_bytes: usize,
    /// 매크로가 끝났는데 뗌이 나오지 않은 키. 비어 있어야 정상이다.
    pub held_at_end: Vec<u8>,
    /// 커스텀 매크로에서, 저장된 누름 표시가 실제 순서와 다른 단계의 수.
    pub flag_mismatches: usize,
    /// 앞 칸에서 이어지는 칸인가. 퀵 매크로 새 형식과, 커스텀 매크로(펌웨어 2.0.0)에 있다.
    pub resume: bool,
    /// 이 칸이 끝나면 다음 칸으로 이어지는가.
    pub continues: bool,
}

/// 커스텀 매크로의 칸 이어 쓰기(펌웨어 2.0.0). 키 자리에 퀵 매크로와 같은 표를 쓴다.
///
/// - 칸의 첫 쌍이 `(HEAD_CONTINUE, 0)` 이면 앞 칸에서 이어지는 칸이다. 그 칸의 키(CST MacN)로는 재생하지 않는다.
/// - `(NEXT, 0)` 쌍에서 칸이 끝난다. 다음 칸이 이어지는 칸이면 그 칸의 머리 쌍 다음부터 이어서 재생한다.
///
/// 누름과 뗌은 칸을 넘어서도 나온 순서로 정한다. 그래서 앞 칸에서 누른 키를 다음 칸에서 뗄 수 있다.
/// 예전 펌웨어(1.5.x)는 이 표를 키로 보고 재생하므로, 그런 키보드에는 올리지 않는다.
///
/// 2.0.0 개발 빌드 가운데 이 기능을 넣기 전에 올린 것은 버전이 같아 가려내지 못한다.
/// 그런 키보드는 펌웨어를 다시 올린 뒤에 이어 쓰기가 든 커스텀 매크로를 올린다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Chain<'a> {
    /// 앞 칸에서 눌린 채 넘어온 키.
    pub held_in: &'a [u8],
    pub resume: bool,
    pub continues: bool,
}

/// 커스텀 매크로의 칸 이어 쓰기를 아는 첫 펌웨어 버전.
pub const CUSTOM_CHAIN_FIRMWARE: (u8, u8, u8) = (2, 0, 0);

/// 매크로를 만들 수 없는 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroError {
    /// 칸에 들어가지 않는다.
    TooLong { needed: usize, capacity: usize },
    /// 매크로에 넣을 수 없는 키 번호다.
    InvalidKey { position: usize, key: u8 },
    /// 이미 눌린 키를 또 누르거나, 눌리지 않은 키를 떼려 한다. 펌웨어는 이것을 적을 방법이 없다.
    WrongOrder { position: usize, key: u8 },
    /// 쉬는 시간이 적을 수 있는 값보다 길다.
    DelayTooLong { position: usize, delay: u8 },
    /// 퀵 매크로에는 쉬는 시간을 적을 수 없다.
    DelayNotSupported { position: usize },
    /// 매크로가 끝날 때 눌린 채 남는 키가 있다.
    KeyLeftHeld { key: u8 },
    /// 글자를 입력할 키가 없다.
    UnsupportedCharacter { position: usize, character: char },
}

impl fmt::Display for MacroError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MacroError::TooLong { needed, capacity } => {
                write!(f, "매크로가 {needed}바이트인데 칸은 {capacity}바이트입니다")
            }
            MacroError::InvalidKey { position, key } => {
                write!(f, "{}번째 단계의 키 번호 {key} 는 매크로에 넣을 수 없습니다", position + 1)
            }
            MacroError::WrongOrder { position, key } => write!(
                f,
                "{}번째 단계에서 키 {} 의 누름과 뗌 순서가 맞지 않습니다",
                position + 1,
                keys::label(*key)
            ),
            MacroError::DelayTooLong { position, delay } => write!(
                f,
                "{}번째 단계의 쉬는 시간 {delay} 가 한도 {DELAY_MAX} 보다 깁니다",
                position + 1
            ),
            MacroError::DelayNotSupported { position } => {
                write!(f, "{}번째 단계: 퀵 매크로에는 쉬는 시간을 넣을 수 없습니다", position + 1)
            }
            MacroError::KeyLeftHeld { key } => {
                write!(f, "키 {} 가 눌린 채로 매크로가 끝납니다", keys::label(*key))
            }
            MacroError::UnsupportedCharacter { position, character } => {
                write!(f, "{}번째 글자 {character:?} 는 입력할 수 있는 키가 없습니다", position + 1)
            }
        }
    }
}

impl std::error::Error for MacroError {}

fn is_end(key: u8) -> bool {
    key == 0 || key == 0xFF
}

/// 칸 하나의 바이트를 단계로 푼다.
///
/// 끝 표시에서 멈춘다. 예전 클라이언트는 끝 표시 뒤의 바이트도 내용으로 보여 줬다. (버그 목록 C-26)
/// 누름과 뗌을 짝짓는 상태는 호출할 때마다 새로 만든다. (버그 목록 C-10, C-13)
pub fn decode(kind: MacroKind, slot: &[u8]) -> Decoded {
    // 펌웨어 2.0.0 의 새 형식 퀵 매크로. 예전 형식과 같은 모양의 단계로 바꿔 돌려준다.
    if kind == MacroKind::Quick {
        if let Some(slot) = crate::quick::decode_slot(slot) {
            return Decoded {
                steps: crate::quick::to_steps(&slot.items),
                used_bytes: slot.used_bytes,
                held_at_end: slot.held_at_end,
                flag_mismatches: 0,
                resume: slot.format == crate::quick::SlotFormat::Continuation,
                continues: slot.continues,
            };
        }
    }
    decode_after(kind, slot, &[])
}

/// `decode` 와 같지만, 앞 칸에서 눌린 채 넘어온 키(`held_in`)를 셈에 넣는다. 커스텀 매크로의 이어지는 칸에 쓴다.
/// 퀵 매크로의 새 형식은 풀지 않는다(`quick` 모듈).
pub fn decode_after(kind: MacroKind, slot: &[u8], held_in: &[u8]) -> Decoded {
    let mut decoded = Decoded::default();
    let mut held: Vec<u8> = held_in.to_vec();

    for (index, entry) in slot.chunks_exact(kind.step_size()).enumerate() {
        let key = entry[0];
        if kind == MacroKind::Custom {
            if index == 0 && key == crate::quick::HEAD_CONTINUE {
                decoded.resume = true;
                decoded.used_bytes += kind.step_size();
                continue;
            }
            if key == crate::quick::NEXT {
                decoded.continues = true;
                decoded.used_bytes += kind.step_size();
                break;
            }
        }
        if is_end(key) {
            break;
        }
        let press = match held.iter().position(|&down| down == key) {
            Some(position) => {
                held.remove(position);
                false
            }
            None => {
                held.push(key);
                true
            }
        };
        let delay = match kind {
            MacroKind::Custom => {
                if (entry[1] & DOWN_BIT != 0) != press {
                    decoded.flag_mismatches += 1;
                }
                entry[1] & DELAY_MAX
            }
            MacroKind::Quick => 0,
        };
        decoded.steps.push(MacroStep { key, press, delay });
        decoded.used_bytes += kind.step_size();
    }
    decoded.held_at_end = held;
    decoded
}

/// 단계들을 칸 하나의 바이트로 만든다. 남는 자리는 0 으로 채운다.
///
/// 칸 크기를 넘으면 만들지 않는다. 예전 클라이언트는 넘친 만큼 뒤 매크로를 모두 밀어냈다. (버그 목록 C-03)
/// 눌린 채 끝나는 키가 있어도 만들지 않는다.
pub fn encode(kind: MacroKind, steps: &[MacroStep], capacity: usize) -> Result<Vec<u8>, MacroError> {
    encode_chained(kind, steps, capacity, Chain::default())
}

/// `encode` 와 같지만 커스텀 매크로의 칸 이어 쓰기(`Chain`)를 함께 적는다.
///
/// 다음 칸으로 이어지면 눌린 채 끝나는 키가 있어도 된다. 다음 칸에서 뗀다.
/// 퀵 매크로에는 이어 쓰기를 적지 않는다(새 형식은 `quick::encode_slot`).
pub fn encode_chained(
    kind: MacroKind,
    steps: &[MacroStep],
    capacity: usize,
    chain: Chain<'_>,
) -> Result<Vec<u8>, MacroError> {
    let chain = if kind == MacroKind::Custom { chain } else { Chain::default() };
    let marks = usize::from(chain.resume) + usize::from(chain.continues);
    let needed = (steps.len() + marks) * kind.step_size();
    if needed > capacity {
        return Err(MacroError::TooLong { needed, capacity });
    }

    let mut held: Vec<u8> = chain.held_in.to_vec();
    let mut slot = Vec::with_capacity(capacity);
    if chain.resume {
        slot.extend_from_slice(&[crate::quick::HEAD_CONTINUE, 0]);
    }
    for (position, step) in steps.iter().enumerate() {
        if !keys::is_macro_key(step.key) {
            return Err(MacroError::InvalidKey { position, key: step.key });
        }
        let already_held = held.iter().position(|&down| down == step.key);
        match (step.press, already_held) {
            (true, None) => held.push(step.key),
            (false, Some(index)) => {
                held.remove(index);
            }
            _ => return Err(MacroError::WrongOrder { position, key: step.key }),
        }

        slot.push(step.key);
        match kind {
            MacroKind::Custom => {
                if step.delay > DELAY_MAX {
                    return Err(MacroError::DelayTooLong { position, delay: step.delay });
                }
                slot.push(if step.press { DOWN_BIT } else { 0 } | step.delay);
            }
            MacroKind::Quick => {
                if step.delay != 0 {
                    return Err(MacroError::DelayNotSupported { position });
                }
            }
        }
    }
    if chain.continues {
        slot.extend_from_slice(&[crate::quick::NEXT, 0]);
    } else if let Some(&key) = held.first() {
        return Err(MacroError::KeyLeftHeld { key });
    }

    slot.resize(capacity, 0);
    Ok(slot)
}

/// 화면에 보여 줄 한 줄. 누름 바로 뒤에 같은 키의 뗌이 오면 "눌렀다 뗌" 하나로 묶는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 눌렀다 뗌.
    Tap { key: u8, delay: u8 },
    Press { key: u8, delay: u8 },
    Release { key: u8, delay: u8 },
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (key, suffix, delay) = match *self {
            Action::Tap { key, delay } => (key, "", delay),
            Action::Press { key, delay } => (key, " [down]", delay),
            Action::Release { key, delay } => (key, " [up]", delay),
        };
        write!(f, "{}{suffix}", keys::label(key))?;
        if delay > 0 {
            write!(f, " +{}.{}s", delay / 10, delay % 10)?;
        }
        Ok(())
    }
}

/// 단계들을 화면용 줄로 묶는다.
///
/// 누름 쪽에 쉬는 시간이 있으면 묶지 않는다. 묶으면 그 시간이 가려지기 때문이다.
/// 예전 클라이언트는 이때 누름 쪽 시간을 뗌 쪽 값으로 덮어썼다. (버그 목록 C-09)
pub fn actions(steps: &[MacroStep]) -> Vec<Action> {
    let mut actions = Vec::new();
    let mut index = 0;
    while index < steps.len() {
        let step = steps[index];
        let next = steps.get(index + 1);
        match next {
            Some(next) if step.press && !next.press && next.key == step.key && step.delay == 0 => {
                actions.push(Action::Tap { key: step.key, delay: next.delay });
                index += 2;
            }
            _ => {
                actions.push(if step.press {
                    Action::Press { key: step.key, delay: step.delay }
                } else {
                    Action::Release { key: step.key, delay: step.delay }
                });
                index += 1;
            }
        }
    }
    actions
}

/// 글을 그대로 입력하는 단계들을 만든다. 미국식 자판 기준이다.
///
/// 대문자와 Shift 가 필요한 기호가 이어지는 동안에는 왼쪽 Shift 를 누른 채로 둔다.
/// 글이 끝나면 Shift 를 반드시 뗀다.
pub fn steps_for_text(text: &str) -> Result<Vec<MacroStep>, MacroError> {
    let mut steps = Vec::new();
    let mut shift_held = false;

    for (position, character) in text.chars().enumerate() {
        let (key, needs_shift) = keys::for_char(character)
            .ok_or(MacroError::UnsupportedCharacter { position, character })?;
        if needs_shift != shift_held {
            steps.push(MacroStep { key: keys::LSHIFT, press: needs_shift, delay: 0 });
            shift_held = needs_shift;
        }
        steps.push(MacroStep::press(key));
        steps.push(MacroStep::release(key));
    }
    if shift_held {
        steps.push(MacroStep::release(keys::LSHIFT));
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u8 = 4;
    const B: u8 = 5;
    const LCTRL: u8 = 103;

    #[test]
    fn custom_macro_is_read_in_pairs_until_the_end_mark() {
        let mut slot = vec![0u8; 168];
        slot[..8].copy_from_slice(&[A, 0x80, A, 0x05, B, 0x80, B, 0x00]);

        let decoded = decode(MacroKind::Custom, &slot);

        assert_eq!(
            decoded.steps,
            vec![
                MacroStep::press(A),
                MacroStep::release(A).with_delay(5),
                MacroStep::press(B),
                MacroStep::release(B),
            ]
        );
        assert_eq!(decoded.used_bytes, 8);
        assert!(decoded.held_at_end.is_empty());
        assert_eq!(decoded.flag_mismatches, 0);
    }

    #[test]
    fn bytes_after_the_end_mark_are_not_macro_content() {
        // 버그 목록 C-26: 0 뒤에 남은 예전 내용을 보여 주면 안 된다.
        let slot = [A, 0x80, A, 0x00, 0x00, 0x00, B, 0x80, B, 0x00];
        assert_eq!(decode(MacroKind::Custom, &slot).steps.len(), 2);

        let erased = [A, A, 0xFF, B, B];
        assert_eq!(decode(MacroKind::Quick, &erased).steps.len(), 2);
    }

    #[test]
    fn quick_macro_pairs_presses_by_order() {
        let slot = [LCTRL, A, A, LCTRL, 0, 0];

        let decoded = decode(MacroKind::Quick, &slot);

        assert_eq!(
            decoded.steps,
            vec![
                MacroStep::press(LCTRL),
                MacroStep::press(A),
                MacroStep::release(A),
                MacroStep::release(LCTRL),
            ]
        );
        assert_eq!(decoded.used_bytes, 4);
    }

    #[test]
    fn each_slot_is_decoded_on_its_own() {
        // 버그 목록 C-10: 짝이 맞지 않는 키가 다음 매크로의 누름·뗌을 뒤집으면 안 된다.
        let unbalanced = [A, 0];
        let first = decode(MacroKind::Quick, &unbalanced);
        assert_eq!(first.held_at_end, vec![A]);

        let second = decode(MacroKind::Quick, &[A, A, 0]);
        assert_eq!(second.steps, vec![MacroStep::press(A), MacroStep::release(A)]);
        assert!(second.held_at_end.is_empty());
    }

    #[test]
    fn stored_down_flag_that_disagrees_with_the_order_is_counted() {
        // 펌웨어는 표시를 읽지 않으므로 순서를 따른다.
        let slot = [A, 0x00, A, 0x80, 0, 0];
        let decoded = decode(MacroKind::Custom, &slot);
        assert_eq!(decoded.steps, vec![MacroStep::press(A), MacroStep::release(A)]);
        assert_eq!(decoded.flag_mismatches, 2);
    }

    #[test]
    fn a_full_slot_has_no_end_mark() {
        let slot: Vec<u8> = (0..38).flat_map(|_| [A, A]).collect();
        assert_eq!(slot.len(), 76);
        let decoded = decode(MacroKind::Quick, &slot);
        assert_eq!(decoded.steps.len(), 76);
        assert_eq!(decoded.used_bytes, 76);
    }

    #[test]
    fn encode_then_decode_gives_back_the_steps() {
        let steps = vec![
            MacroStep::press(LCTRL).with_delay(3),
            MacroStep::press(A),
            MacroStep::release(A).with_delay(50),
            MacroStep::release(LCTRL),
        ];

        let slot = encode(MacroKind::Custom, &steps, 168).unwrap();

        assert_eq!(slot.len(), 168);
        assert_eq!(&slot[..8], &[LCTRL, 0x83, A, 0x80, A, 50, LCTRL, 0x00]);
        assert!(slot[8..].iter().all(|&byte| byte == 0));
        assert_eq!(decode(MacroKind::Custom, &slot).steps, steps);
    }

    #[test]
    fn delay_on_the_press_side_survives() {
        // 버그 목록 C-09
        let steps = vec![MacroStep::press(A).with_delay(7), MacroStep::release(A).with_delay(2)];
        let slot = encode(MacroKind::Custom, &steps, 168).unwrap();
        assert_eq!(decode(MacroKind::Custom, &slot).steps, steps);
        assert_eq!(
            actions(&steps),
            vec![Action::Press { key: A, delay: 7 }, Action::Release { key: A, delay: 2 }]
        );
    }

    #[test]
    fn a_macro_longer_than_the_slot_is_refused() {
        // 버그 목록 C-03
        let steps: Vec<MacroStep> =
            (0..39).flat_map(|_| [MacroStep::press(A), MacroStep::release(A)]).collect();
        assert_eq!(
            encode(MacroKind::Quick, &steps, 76),
            Err(MacroError::TooLong { needed: 78, capacity: 76 })
        );
        assert!(encode(MacroKind::Quick, &steps[..76], 76).is_ok());

        assert_eq!(
            encode(MacroKind::Custom, &steps[..76], 76),
            Err(MacroError::TooLong { needed: 152, capacity: 76 })
        );
    }

    #[test]
    fn a_macro_that_leaves_a_key_held_is_refused() {
        // 버그 목록 C-03: Shift 가 눌린 채 끝나는 매크로.
        let steps = [MacroStep::press(keys::LSHIFT), MacroStep::press(A), MacroStep::release(A)];
        assert_eq!(
            encode(MacroKind::Quick, &steps, 76),
            Err(MacroError::KeyLeftHeld { key: keys::LSHIFT })
        );
    }

    #[test]
    fn steps_the_firmware_cannot_store_are_refused() {
        assert_eq!(
            encode(MacroKind::Quick, &[MacroStep::press(A), MacroStep::press(A)], 76),
            Err(MacroError::WrongOrder { position: 1, key: A })
        );
        assert_eq!(
            encode(MacroKind::Quick, &[MacroStep::release(A)], 76),
            Err(MacroError::WrongOrder { position: 0, key: A })
        );
        // 매크로 키 안에 매크로 키를 넣을 수 없다. 0 과 255 는 끝 표시다.
        for key in [0u8, 255, 189, 201, 254] {
            assert_eq!(
                encode(MacroKind::Quick, &[MacroStep::press(key), MacroStep::release(key)], 76),
                Err(MacroError::InvalidKey { position: 0, key })
            );
        }
        assert_eq!(
            encode(MacroKind::Quick, &[MacroStep::press(A).with_delay(1), MacroStep::release(A)], 76),
            Err(MacroError::DelayNotSupported { position: 0 })
        );
        assert_eq!(
            encode(MacroKind::Custom, &[MacroStep::press(A).with_delay(200), MacroStep::release(A)], 168),
            Err(MacroError::DelayTooLong { position: 0, delay: 200 })
        );
    }

    #[test]
    fn press_followed_by_release_is_shown_as_one_tap() {
        let steps = [
            MacroStep::press(LCTRL),
            MacroStep::press(A),
            MacroStep::release(A).with_delay(12),
            MacroStep::release(LCTRL),
        ];
        let shown = actions(&steps);
        assert_eq!(
            shown,
            vec![
                Action::Press { key: LCTRL, delay: 0 },
                Action::Tap { key: A, delay: 12 },
                Action::Release { key: LCTRL, delay: 0 },
            ]
        );
        assert_eq!(shown[0].to_string(), "LCtrl [down]");
        assert_eq!(shown[1].to_string(), "A +1.2s");
        assert_eq!(shown[2].to_string(), "LCtrl [up]");
    }

    #[test]
    fn text_holds_shift_only_while_it_is_needed() {
        let steps = steps_for_text("aBC d").unwrap();
        let shown: Vec<String> = actions(&steps).iter().map(Action::to_string).collect();
        assert_eq!(shown, ["A", "LShift [down]", "B", "C", "LShift [up]", "Space", "D"]);
    }

    #[test]
    fn text_always_ends_with_shift_released() {
        let steps = steps_for_text("OK!").unwrap();
        assert_eq!(steps.last(), Some(&MacroStep::release(keys::LSHIFT)));
        assert!(encode(MacroKind::Quick, &steps, 76).is_ok());
    }

    #[test]
    fn text_with_a_backslash_is_typed() {
        // 버그 목록 C-14
        let steps = steps_for_text("a\\b").unwrap();
        assert_eq!(steps[2], MacroStep::press(49));
    }

    #[test]
    fn text_with_a_character_that_has_no_key_is_refused() {
        assert_eq!(
            steps_for_text("ab가"),
            Err(MacroError::UnsupportedCharacter { position: 2, character: '가' })
        );
    }
}

/// 사람이 읽는 단위(`Action`)의 목록을 단계로 되돌린다. `actions` 의 반대다.
///
/// "눌렀다 뗌"은 누름과 뗌 두 단계가 되고, 딜레이는 뗌 쪽에 붙는다.
pub fn steps_from_actions(actions: &[Action]) -> Vec<MacroStep> {
    let mut steps = Vec::new();
    for action in actions {
        match *action {
            Action::Tap { key, delay } => {
                steps.push(MacroStep::press(key));
                steps.push(MacroStep::release(key).with_delay(delay));
            }
            Action::Press { key, delay } => steps.push(MacroStep::press(key).with_delay(delay)),
            Action::Release { key, delay } => steps.push(MacroStep::release(key).with_delay(delay)),
        }
    }
    steps
}

/// 커스텀 매크로 12칸 가운데 칸 이어 쓰기(펌웨어 2.0.0)를 쓰는 칸이 있는가. (2.0.x 배치, 칸 168바이트)
pub fn uses_custom_chain(data: &[u8]) -> bool {
    uses_custom_chain_in(data, crate::layout::CUSTOM_MACRO_SIZE)
}

/// `uses_custom_chain` 과 같지만 칸 크기를 준다. (2.1.0 배치는 100바이트, `custom_layout`)
pub fn uses_custom_chain_in(data: &[u8], slot_size: usize) -> bool {
    data.chunks(slot_size).any(|slot| {
        let decoded = decode(MacroKind::Custom, slot);
        decoded.resume || decoded.continues
    })
}

/// `slot` 번 커스텀 매크로 칸이 앞 칸에서 이어지는 칸일 때, 앞 칸들에서 눌린 채 넘어오는 키.
///
/// 이어지는 칸들을 거슬러 올라가 시작 칸을 찾고, 거기서부터 차례로 풀어서 구한다. 중간에 이어지지 않으면 빈 목록이다.
pub fn custom_held_before(data: &[u8], slot: usize) -> Vec<u8> {
    custom_held_before_in(data, slot, crate::layout::CUSTOM_MACRO_SIZE)
}

/// `custom_held_before` 와 같지만 칸 크기를 준다. (2.1.0 배치는 100바이트, `custom_layout`)
pub fn custom_held_before_in(data: &[u8], slot: usize, size: usize) -> Vec<u8> {
    let bytes = |index: usize| data.get(index * size..(index + 1) * size);
    let mut start = slot;
    while start > 0 && bytes(start).is_some_and(|slot| slot.first() == Some(&crate::quick::HEAD_CONTINUE)) {
        start -= 1;
    }
    let mut held = Vec::new();
    for index in start..slot {
        let Some(slot) = bytes(index) else {
            return Vec::new();
        };
        let decoded = decode_after(MacroKind::Custom, slot, &held);
        if !decoded.continues {
            return Vec::new();
        }
        held = decoded.held_at_end;
    }
    held
}

#[cfg(test)]
mod chain_tests {
    use super::*;
    use crate::keys;
    use crate::layout::CUSTOM_MACRO_SIZE;

    const A: u8 = 4;

    #[test]
    fn a_key_pressed_in_one_slot_is_released_in_the_next() {
        let first = [MacroStep::press(keys::LSHIFT), MacroStep::press(A), MacroStep::release(A)];
        let chain = Chain { continues: true, ..Chain::default() };
        let one = encode_chained(MacroKind::Custom, &first, CUSTOM_MACRO_SIZE, chain).unwrap();
        // 끝에 (NEXT, 0) 쌍이 붙는다.
        assert_eq!(&one[6..10], &[crate::quick::NEXT, 0, 0, 0]);

        let held = [keys::LSHIFT];
        let second = [MacroStep::release(keys::LSHIFT).with_delay(3)];
        let chain = Chain { held_in: &held, resume: true, continues: false };
        let two = encode_chained(MacroKind::Custom, &second, CUSTOM_MACRO_SIZE, chain).unwrap();
        // 맨 앞에 (HEAD_CONTINUE, 0) 쌍이 오고, Shift 는 뗌으로 적힌다(누름 표시 없음).
        assert_eq!(&two[..4], &[crate::quick::HEAD_CONTINUE, 0, keys::LSHIFT, 3]);

        let mut data = vec![0u8; CUSTOM_MACRO_SIZE * 12];
        data[..CUSTOM_MACRO_SIZE].copy_from_slice(&one);
        data[CUSTOM_MACRO_SIZE..CUSTOM_MACRO_SIZE * 2].copy_from_slice(&two);
        assert!(uses_custom_chain(&data));
        assert_eq!(custom_held_before(&data, 1), vec![keys::LSHIFT]);
        assert_eq!(custom_held_before(&data, 0), Vec::<u8>::new());

        let decoded = decode_after(MacroKind::Custom, &two, &custom_held_before(&data, 1));
        assert!(decoded.resume && !decoded.continues);
        assert_eq!(decoded.steps, second.to_vec());
        assert_eq!(decoded.used_bytes, 4);
        assert!(decoded.held_at_end.is_empty());

        let first_decoded = decode(MacroKind::Custom, &one);
        assert!(first_decoded.continues);
        assert_eq!(first_decoded.held_at_end, vec![keys::LSHIFT]);
        assert_eq!(first_decoded.used_bytes, 8);
    }

    #[test]
    fn without_continue_a_held_key_is_still_refused() {
        let steps = [MacroStep::press(keys::LSHIFT)];
        assert_eq!(
            encode_chained(MacroKind::Custom, &steps, CUSTOM_MACRO_SIZE, Chain::default()),
            Err(MacroError::KeyLeftHeld { key: keys::LSHIFT })
        );
    }

    #[test]
    fn the_marks_count_against_the_slot_size() {
        let steps: Vec<MacroStep> = (0..41).flat_map(|_| [MacroStep::press(A), MacroStep::release(A)]).collect();
        assert_eq!(steps.len(), 82);
        let both = Chain { resume: true, continues: true, ..Chain::default() };
        assert!(encode_chained(MacroKind::Custom, &steps, CUSTOM_MACRO_SIZE, both).is_ok());
        let more: Vec<MacroStep> = steps.iter().copied().chain([MacroStep::press(A), MacroStep::release(A)]).collect();
        assert_eq!(
            encode_chained(MacroKind::Custom, &more, CUSTOM_MACRO_SIZE, both),
            Err(MacroError::TooLong { needed: 172, capacity: CUSTOM_MACRO_SIZE })
        );
    }

    #[test]
    fn a_chain_broken_in_the_middle_carries_nothing() {
        let mut data = vec![0u8; CUSTOM_MACRO_SIZE * 12];
        // 1번 칸은 Shift 를 누른 채 끝나지만 이어지지 않고, 2번 칸이 이어지는 칸이라고만 적혀 있다.
        data[..2].copy_from_slice(&[keys::LSHIFT, 0x80]);
        data[CUSTOM_MACRO_SIZE..CUSTOM_MACRO_SIZE + 2].copy_from_slice(&[crate::quick::HEAD_CONTINUE, 0]);
        assert!(custom_held_before(&data, 1).is_empty());
    }
}

#[cfg(test)]
mod action_tests {
    use super::*;
    use crate::keys;

    #[test]
    fn actions_and_steps_convert_both_ways() {
        let list = vec![
            Action::Press { key: keys::LSHIFT, delay: 0 },
            Action::Tap { key: 4, delay: 0 },
            Action::Tap { key: 5, delay: 12 },
            Action::Release { key: keys::LSHIFT, delay: 3 },
        ];

        let steps = steps_from_actions(&list);

        assert_eq!(steps.len(), 6);
        assert_eq!(actions(&steps), list);
    }

    #[test]
    fn text_survives_the_round_trip_through_actions() {
        let steps = steps_for_text("Hello, World!").unwrap();

        assert_eq!(steps_from_actions(&actions(&steps)), steps);
    }

    #[test]
    fn steps_made_from_actions_encode_and_decode_to_the_same_actions() {
        let list = vec![Action::Tap { key: 4, delay: 5 }, Action::Tap { key: 4, delay: 0 }];

        let bytes = encode(MacroKind::Custom, &steps_from_actions(&list), 168).unwrap();

        assert_eq!(actions(&decode(MacroKind::Custom, &bytes).steps), list);
    }
}
