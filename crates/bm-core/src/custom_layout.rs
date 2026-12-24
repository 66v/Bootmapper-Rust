//! 커스텀 매크로의 칸 배치. 펌웨어 2.1.0 에서 바뀌었다.
//!
//! 커스텀 매크로는 플래시 0x6800 부터 2016바이트에 들어 있다. 0x7000 부터는 부트로더라 더 늘릴 수 없다.
//!
//! | 펌웨어 | 칸 | 칸 크기 | 키 |
//! |---|---|---|---|
//! | 2.0.x 까지 | 12칸 | 168바이트(84단계) | CST Mac1–12 = 189–200 |
//! | 2.1.0 부터 | 20칸 | 100바이트(50단계) | CST Mac1–12 = 189–200, CST Mac13–20 = 177–184 |
//!
//! 키보드는 칸 크기와 상관없이 이 영역을 168바이트씩 12번 읽어 준다. 그래서 읽는 방법은 그대로이고,
//! 칸으로 나누는 방법만 펌웨어 버전에 따라 다르다.
//!
//! 2.0.x 키보드에 2.1.0 을 올려도 이 영역은 지워지지 않는다. 예전 배치의 바이트가 그대로 남아 새 배치로 읽히면
//! 매크로가 깨진다. 그래서 이 프로그램이 2.1.0 배치로 올릴 때는 쓰지 않는 마지막 16바이트에 표시(`V2_MARKER`)를
//! 적는다. 표시가 없으면 아직 예전 배치라는 뜻이고, `convert_v1_to_v2` 로 바꿔 올린다. 파일도 같다.

use std::fmt;

use crate::macros::{self, Chain, MacroError, MacroKind, MacroStep};
use crate::quick::HEAD_CONTINUE;

/// 커스텀 매크로 영역 전체의 크기. 키보드가 읽어 주는 크기이고 파일에 저장하는 크기다.
pub const REGION_SIZE: usize = 2016;

/// 커스텀 매크로의 칸 수와 칸 크기.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomLayout {
    pub count: usize,
    pub size: usize,
}

/// 펌웨어 2.0.x 까지의 배치. 12칸 × 168바이트.
pub const V1: CustomLayout = CustomLayout { count: 12, size: 168 };
/// 펌웨어 2.1.0 부터의 배치. 20칸 × 100바이트. 앞 2000바이트를 쓴다.
pub const V2: CustomLayout = CustomLayout { count: 20, size: 100 };
/// 20칸 배치를 쓰는 첫 펌웨어 버전.
pub const V2_FIRMWARE: (u8, u8, u8) = (2, 1, 0);

/// 2.1.0 배치로 올렸다는 표시. 영역의 마지막 16바이트(2000–2015)에 적는다. 펌웨어는 이 자리를 읽지 않는다.
pub const V2_MARKER: [u8; 16] = *b"BM-CSTMAC-20x100";
const MARKER_AT: usize = REGION_SIZE - 16;

impl CustomLayout {
    /// 펌웨어 버전이 쓰는 배치.
    pub fn for_firmware(version: (u8, u8, u8)) -> Self {
        if version >= V2_FIRMWARE {
            V2
        } else {
            V1
        }
    }

    /// 칸 `slot` 의 바이트. 영역이 짧으면 있는 만큼만.
    pub fn slot<'a>(&self, region: &'a [u8], slot: usize) -> &'a [u8] {
        let start = (slot * self.size).min(region.len());
        let end = ((slot + 1) * self.size).min(region.len());
        &region[start..end]
    }

    /// 칸 `slot`(0부터)을 재생하는 키 번호.
    pub fn slot_key(&self, slot: usize) -> u8 {
        slot_key(slot)
    }
}

/// 커스텀 매크로 칸 `slot`(0부터)을 재생하는 키 번호. 1–12번은 189–200, 13–20번은 177–184.
pub fn slot_key(slot: usize) -> u8 {
    if slot < 12 {
        189 + slot as u8
    } else {
        177 + (slot - 12) as u8
    }
}

/// 영역에 2.1.0 배치 표시가 있는가.
pub fn has_v2_marker(region: &[u8]) -> bool {
    region.get(MARKER_AT..REGION_SIZE) == Some(&V2_MARKER[..])
}

/// 영역에 2.1.0 배치 표시를 적는다. 영역이 짧으면 늘린다.
pub fn put_v2_marker(region: &mut Vec<u8>) {
    if region.len() < REGION_SIZE {
        region.resize(REGION_SIZE, 0);
    }
    region[MARKER_AT..REGION_SIZE].copy_from_slice(&V2_MARKER);
}

/// 커스텀 매크로가 하나도 없는가. (모든 칸의 첫 바이트가 끝 표시)
pub fn is_empty(region: &[u8], layout: CustomLayout) -> bool {
    (0..layout.count).all(|slot| matches!(layout.slot(region, slot).first(), None | Some(0) | Some(0xFF)))
}

/// 예전 배치를 새 배치로 바꾼 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// 새 배치의 영역 2016바이트. 표시까지 적혀 있다.
    pub data: Vec<u8>,
    /// 자리가 바뀐 매크로 키 (예전 키, 새 키). 키맵에서 이 키들을 바꿔야 같은 매크로가 재생된다.
    /// 새 키가 0 이면 그 키는 예전에도 재생하지 않던 이어지는 칸의 키다.
    pub moved: Vec<(u8, u8)>,
    /// 예전 매크로 번호(0부터)마다 새 칸에서 몇 칸을 쓰는지. 이어 쓴 칸이 있으면 화면에 알린다.
    pub slots_used: Vec<(usize, usize, usize)>,
}

/// 바꿀 수 없는 이유.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConvertError {
    /// 영역의 크기가 맞지 않는다.
    WrongSize { found: usize },
    /// 칸을 다시 만들지 못했다. (예전 바이트가 이미 깨져 있을 때)
    Slot { slot: usize, error: MacroError },
    /// 20칸에 다 들어가지 않는다.
    NoRoom { needed: usize },
    /// 퀵 매크로: `count` 칸에 다 들어가지 않는다.
    NoRoomIn { needed: usize, count: usize },
    /// 퀵 매크로: 예전 형식 칸이 새 칸에 넘치는데, 일반 키를 누름·뗌으로 나눈 단계가 있어 새 형식으로 적을 수 없다.
    QuickSplitKey { slot: usize },
    /// 퀵 매크로: 칸을 다시 만들지 못했다.
    QuickEncode { slot: usize, error: String },
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConvertError::WrongSize { found } => {
                write!(f, "커스텀 매크로 영역이 {REGION_SIZE}바이트여야 하는데 {found}바이트입니다")
            }
            ConvertError::Slot { slot, error } => write!(f, "CST Mac{} 을 새 칸으로 옮기지 못했습니다: {error}", slot + 1),
            ConvertError::NoRoom { needed } => write!(
                f,
                "새 배치에는 {}칸이 있는데 매크로를 옮기려면 {needed}칸이 필요합니다. 긴 매크로를 줄인 뒤 다시 하세요",
                V2.count
            ),
            ConvertError::NoRoomIn { needed, count } => write!(
                f,
                "새 배치에는 {count}칸이 있는데 매크로를 옮기려면 {needed}칸이 필요합니다. 긴 매크로를 줄인 뒤 다시 하세요"
            ),
            ConvertError::QuickSplitKey { slot } => write!(
                f,
                "Qck Macro{} 은 새 칸(56바이트)에 넘치는데, 일반 키를 누름·뗌으로 나눈 단계가 있어 새 형식으로 옮길 수 없습니다. 줄인 뒤 다시 하세요",
                slot + 1
            ),
            ConvertError::QuickEncode { slot, error } => {
                write!(f, "Qck Macro{} 을 새 칸으로 옮기지 못했습니다: {error}", slot + 1)
            }
        }
    }
}

impl std::error::Error for ConvertError {}

/// 예전 배치(12칸 × 168바이트)의 영역을 새 배치(20칸 × 100바이트)로 바꾼다.
///
/// - 매크로마다 단계를 풀어(앞 칸에서 이어 쓴 칸은 한 매크로로 합쳐) 새 칸에 다시 적는다. 한 칸(100바이트)에
///   들어가지 않으면 칸 이어 쓰기로 다음 칸에 잇는다.
/// - 칸은 예전 순서대로 채운다. 매크로는 가능하면 같은 번호의 칸에 두고, 앞 매크로가 두 칸을 쓰면 그 뒤가 한 칸씩 밀린다.
///   밀린 매크로의 키는 `moved` 에 적는다. 키맵을 그대로 쓰려면 `remap_keys` 로 키맵도 바꾼다.
pub fn convert_v1_to_v2(region: &[u8]) -> Result<Converted, ConvertError> {
    if region.len() != REGION_SIZE {
        return Err(ConvertError::WrongSize { found: region.len() });
    }
    let mut data = vec![0u8; REGION_SIZE];
    let mut moved = Vec::new();
    let mut slots_used = Vec::new();
    let mut cursor = 0usize;
    // 예전에도 아무것도 재생하지 않던 키의 칸 번호(빈 칸, 이어지는 칸). 새 배치에서 그 번호가 다른 매크로의
    // 시작 칸이 되면 키를 비워, 예전처럼 아무것도 하지 않게 한다.
    let mut silent: Vec<usize> = Vec::new();

    let mut old = 0usize;
    while old < V1.count {
        let head = V1.slot(region, old);
        // 앞 매크로 없이 남은 이어지는 칸은 재생하지 않는 칸이다.
        if head.first() == Some(&HEAD_CONTINUE) {
            silent.push(old);
            old += 1;
            continue;
        }
        // 이어 쓴 칸들을 모아 한 매크로로 푼다.
        let mut steps: Vec<MacroStep> = Vec::new();
        let mut held: Vec<u8> = Vec::new();
        let mut last = old;
        loop {
            let decoded = macros::decode_after(MacroKind::Custom, V1.slot(region, last), &held);
            steps.extend(decoded.steps.iter().copied());
            held = decoded.held_at_end;
            let next_resumes =
                last + 1 < V1.count && V1.slot(region, last + 1).first() == Some(&HEAD_CONTINUE);
            if decoded.continues && next_resumes {
                last += 1;
                silent.push(last);
            } else {
                break;
            }
        }
        // 빈 매크로는 칸을 차지하지 않는다. 앞 매크로가 밀려 와도 빈 칸이 받아 주어 뒤 매크로가 덜 밀린다.
        if steps.is_empty() {
            silent.push(old);
            old = last + 1;
            continue;
        }

        let start = cursor.max(old);
        let chunks = encode_over_slots(&steps).map_err(|error| ConvertError::Slot { slot: old, error })?;
        if start + chunks.len() > V2.count {
            let needed = start + chunks.len();
            return Err(ConvertError::NoRoom { needed });
        }
        for (offset, chunk) in chunks.iter().enumerate() {
            let at = (start + offset) * V2.size;
            data[at..at + V2.size].copy_from_slice(chunk);
        }
        if start != old {
            moved.push((slot_key(old), slot_key(start)));
        }
        slots_used.push((old, start, chunks.len()));
        cursor = start + chunks.len();
        old = last + 1;
    }
    for slot in silent {
        if slots_used.iter().any(|&(_, start, _)| start == slot) {
            moved.push((slot_key(slot), 0));
        }
    }
    moved.sort_unstable();
    put_v2_marker(&mut data);
    Ok(Converted { data, moved, slots_used })
}

/// 단계들을 100바이트 칸 여러 개로 나눠 적는다. 빈 매크로는 빈 칸 하나다.
fn encode_over_slots(steps: &[MacroStep]) -> Result<Vec<Vec<u8>>, MacroError> {
    let pairs = V2.size / MacroKind::Custom.step_size();
    let mut chunks = Vec::new();
    let mut held: Vec<u8> = Vec::new();
    let mut at = 0usize;
    loop {
        let resume = !chunks.is_empty();
        let room = pairs - usize::from(resume);
        let rest = steps.len() - at;
        let (take, continues) = if rest <= room { (rest, false) } else { (room - 1, true) };
        let part = &steps[at..at + take];
        let chunk =
            macros::encode_chained(MacroKind::Custom, part, V2.size, Chain { held_in: &held, resume, continues })?;
        for step in part {
            match held.iter().position(|&down| down == step.key) {
                Some(index) => {
                    held.remove(index);
                }
                None => held.push(step.key),
            }
        }
        chunks.push(chunk);
        at += take;
        if !continues {
            return Ok(chunks);
        }
    }
}

/// 키맵(또는 다른 키 번호 표)에서 `moved` 의 예전 키를 새 키로 한 번에 바꾼다. 바꾼 칸의 수를 돌려준다.
pub fn remap_keys(keys: &mut [u8], moved: &[(u8, u8)]) -> usize {
    let mut changed = 0;
    for key in keys.iter_mut() {
        if let Some(&(_, to)) = moved.iter().find(|&&(from, _)| from == *key) {
            *key = to;
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 예전 배치의 영역. `macros` 의 n 번째가 n 번 칸의 단계(눌렀다 뗌을 키마다 반복).
    fn v1_region(macros: &[Vec<u8>]) -> Vec<u8> {
        let mut region = vec![0u8; REGION_SIZE];
        for (slot, keys) in macros.iter().enumerate() {
            let steps: Vec<MacroStep> =
                keys.iter().flat_map(|&key| [MacroStep::press(key), MacroStep::release(key)]).collect();
            let bytes = macros::encode(MacroKind::Custom, &steps, V1.size).unwrap();
            region[slot * V1.size..(slot + 1) * V1.size].copy_from_slice(&bytes);
        }
        region
    }

    fn steps_of(region: &[u8], layout: CustomLayout, start: usize) -> Vec<MacroStep> {
        let mut steps = Vec::new();
        let mut held = Vec::new();
        let mut slot = start;
        loop {
            let decoded = macros::decode_after(MacroKind::Custom, layout.slot(region, slot), &held);
            steps.extend(decoded.steps);
            held = decoded.held_at_end;
            if !decoded.continues {
                return steps;
            }
            slot += 1;
        }
    }

    #[test]
    fn layout_follows_the_firmware_version() {
        assert_eq!(CustomLayout::for_firmware((2, 0, 2)), V1);
        assert_eq!(CustomLayout::for_firmware((2, 1, 0)), V2);
        assert_eq!(slot_key(0), 189);
        assert_eq!(slot_key(11), 200);
        assert_eq!(slot_key(12), 177);
        assert_eq!(slot_key(19), 184);
        assert!(V2.count * V2.size + V2_MARKER.len() <= REGION_SIZE);
    }

    #[test]
    fn short_macros_keep_their_slots_and_keys() {
        let region = v1_region(&[vec![4, 5], vec![], vec![6; 10]]);
        let converted = convert_v1_to_v2(&region).unwrap();
        assert!(converted.moved.is_empty());
        assert!(has_v2_marker(&converted.data));
        assert!(!has_v2_marker(&region));
        for slot in 0..3 {
            assert_eq!(steps_of(&converted.data, V2, slot), steps_of(&region, V1, slot), "slot {slot}");
        }
    }

    #[test]
    fn a_long_macro_continues_in_the_next_slot_and_later_keys_move() {
        // 1번 칸: 30키(60단계, 120바이트) → 새 칸 두 개. 2번 칸은 3번 칸으로 밀린다.
        let long: Vec<u8> = (0..30).map(|i| 4 + (i % 26) as u8).collect();
        let region = v1_region(&[long, vec![7, 8]]);
        let converted = convert_v1_to_v2(&region).unwrap();
        // 비어 있던 3번 칸의 키(191)는 이제 2번 매크로의 칸을 가리키므로 비운다.
        assert_eq!(converted.moved, [(190, 191), (191, 0)]);
        assert_eq!(converted.slots_used[0], (0, 0, 2));
        assert_eq!(steps_of(&converted.data, V2, 0), steps_of(&region, V1, 0));
        assert_eq!(steps_of(&converted.data, V2, 2), steps_of(&region, V1, 1));

        let mut keymap = vec![189, 190, 4, 190];
        assert_eq!(remap_keys(&mut keymap, &converted.moved), 2);
        assert_eq!(keymap, [189, 191, 4, 191]);
    }

    #[test]
    fn a_full_v1_slot_still_fits_in_two_new_slots() {
        // 84단계(168바이트, 칸을 가득 채움, 끝 표시 없음).
        let full: Vec<u8> = (0..42).map(|i| 4 + (i % 26) as u8).collect();
        let region = v1_region(&[full]);
        let converted = convert_v1_to_v2(&region).unwrap();
        assert_eq!(converted.slots_used[0], (0, 0, 2));
        assert_eq!(steps_of(&converted.data, V2, 0).len(), 84);
    }

    #[test]
    fn too_many_long_macros_do_not_fit() {
        let long: Vec<u8> = (0..30).map(|i| 4 + (i % 26) as u8).collect();
        let region = v1_region(&vec![long; 12]);
        assert!(matches!(convert_v1_to_v2(&region), Err(ConvertError::NoRoom { .. })));
    }

    #[test]
    fn chained_v1_slots_become_one_macro() {
        // 1번 칸이 2번 칸으로 이어진다(Shift 를 1번에서 누르고 2번에서 뗌).
        let mut region = vec![0u8; REGION_SIZE];
        let first = [MacroStep::press(104), MacroStep::press(4), MacroStep::release(4)];
        let second = [MacroStep::release(104)];
        let a = macros::encode_chained(MacroKind::Custom, &first, V1.size, Chain { held_in: &[], resume: false, continues: true }).unwrap();
        let b = macros::encode_chained(MacroKind::Custom, &second, V1.size, Chain { held_in: &[104], resume: true, continues: false }).unwrap();
        region[..V1.size].copy_from_slice(&a);
        region[V1.size..2 * V1.size].copy_from_slice(&b);
        let converted = convert_v1_to_v2(&region).unwrap();
        assert_eq!(steps_of(&converted.data, V2, 0), [first.to_vec(), second.to_vec()].concat());
        // 예전에 이어지는 칸이던 2번 칸은 새 배치에서 다른 매크로의 시작 칸이 아니므로 키를 그대로 둔다.
        assert!(converted.moved.is_empty());
    }

    #[test]
    fn marker_round_trip() {
        let mut region = vec![0u8; 100];
        put_v2_marker(&mut region);
        assert_eq!(region.len(), REGION_SIZE);
        assert!(has_v2_marker(&region));
        assert!(is_empty(&region, V2));
    }
}
