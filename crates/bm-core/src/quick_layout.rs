//! 퀵 매크로의 칸 배치. 펌웨어 2.1.0 에서 바뀌었다.
//!
//! 퀵 매크로는 EEPROM 에 있다. 칸마다 앞 48바이트(EEPROM_MACRO)와 뒤 28바이트(EEPROM_MACRO_EXTRA)로 나뉘어 있고,
//! 키보드도 이 프로그램도 이것을 칸 순서대로 이어 붙인 912바이트(12 × 76)로 읽고 쓴다. 자리는 그대로이고,
//! 이어 붙인 912바이트를 칸으로 나누는 방법만 펌웨어 버전에 따라 다르다.
//!
//! | 펌웨어 | 칸 | 칸 크기 | 키 |
//! |---|---|---|---|
//! | 2.0.x 까지 | 12칸 | 76바이트 | Qck Macro1–12 = 201–212 |
//! | 2.1.0 부터 | 16칸 | 56바이트 | Qck Macro1–12 = 201–212, Qck Macro13–16 = 185–188 |
//!
//! 2.1.0 은 앞 896바이트를 쓰고, 마지막 16바이트(896–911)에 "16칸 배치로 썼다"는 표시(`V2_MARKER`)를 적는다.
//! 이 프로그램이 올릴 때와 키보드에서 녹화할 때 적는다. 표시가 없고 매크로가 있으면 2.0.x 에서 올려 예전 배치가
//! 남은 것이고, `convert_v1_to_v2` 로 바꿔 올린다. 커스텀 매크로의 `custom_layout` 과 같은 방식이다.

use crate::custom_layout::{ConvertError, Converted};
use crate::macros::{self, MacroKind, MacroStep};
use crate::quick::{self, Item, SlotFormat};
use crate::keys;

/// 퀵 매크로 영역(이어 붙인 912바이트)의 크기.
pub const REGION_SIZE: usize = 912;

/// 퀵 매크로의 칸 수와 칸 크기.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickLayout {
    pub count: usize,
    pub size: usize,
}

/// 펌웨어 2.0.x 까지의 배치. 12칸 × 76바이트.
pub const V1: QuickLayout = QuickLayout { count: 12, size: 76 };
/// 펌웨어 2.1.0 부터의 배치. 16칸 × 56바이트. 앞 896바이트를 쓴다.
pub const V2: QuickLayout = QuickLayout { count: 16, size: 56 };
/// 16칸 배치를 쓰는 첫 펌웨어 버전. (커스텀 매크로 20칸과 같은 버전)
pub const V2_FIRMWARE: (u8, u8, u8) = (2, 1, 0);

/// 16칸 배치 표시. 펌웨어 `quickmacro.c` 의 `_quickLayoutMarker` 와 같다.
pub const V2_MARKER: [u8; 16] = *b"BM-QCKMAC-16x56!";
const MARKER_AT: usize = REGION_SIZE - 16;

impl QuickLayout {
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
}

/// 퀵 매크로 칸 `slot`(0부터)을 재생하는 키 번호. 1–12번은 201–212, 13–16번은 185–188.
pub fn slot_key(slot: usize) -> u8 {
    if slot < 12 {
        201 + slot as u8
    } else {
        185 + (slot - 12) as u8
    }
}

/// 영역에 16칸 배치 표시가 있는가.
pub fn has_v2_marker(region: &[u8]) -> bool {
    region.get(MARKER_AT..REGION_SIZE) == Some(&V2_MARKER[..])
}

/// 영역에 16칸 배치 표시를 적는다. 영역이 짧으면 늘린다.
pub fn put_v2_marker(region: &mut Vec<u8>) {
    if region.len() < REGION_SIZE {
        region.resize(REGION_SIZE, 0);
    }
    region[MARKER_AT..REGION_SIZE].copy_from_slice(&V2_MARKER);
}

/// 퀵 매크로가 하나도 없는가. (모든 칸의 첫 바이트가 끝 표시)
pub fn is_empty(region: &[u8], layout: QuickLayout) -> bool {
    (0..layout.count).all(|slot| matches!(layout.slot(region, slot).first(), None | Some(0) | Some(0xFF)))
}

/// 예전 배치(12칸 × 76바이트)를 새 배치(16칸 × 56바이트)로 바꾼다.
///
/// - 매크로가 56바이트 칸에 그대로 들어가면 바이트를 그대로 옮긴다(예전 형식 칸도 그대로).
/// - 넘치면 새 형식으로 풀어 칸 이어 쓰기로 다음 칸에 잇는다. 예전 형식 칸이 넘치는데 일반 키를 누름·뗌으로
///   나눈 단계가 있으면 새 형식으로 적을 수 없어 바꾸지 못한다.
/// - 칸은 예전 순서대로 채우고, 빈 칸이 밀림을 받아 준다. 자리가 바뀐 키는 `moved` 에 적는다(`custom_layout` 과 같음).
pub fn convert_v1_to_v2(region: &[u8]) -> Result<Converted, ConvertError> {
    if region.len() != REGION_SIZE {
        return Err(ConvertError::WrongSize { found: region.len() });
    }
    let mut data = vec![0u8; REGION_SIZE];
    let mut moved = Vec::new();
    let mut slots_used = Vec::new();
    let mut silent: Vec<usize> = Vec::new();
    let mut cursor = 0usize;

    let mut old = 0usize;
    while old < V1.count {
        let bytes = V1.slot(region, old);
        let (chunks, last) = match quick::format_of(bytes) {
            // 앞 매크로 없이 남은 이어지는 칸은 재생하지 않는 칸이다.
            SlotFormat::Continuation => {
                silent.push(old);
                old += 1;
                continue;
            }
            SlotFormat::Start => {
                let chain = quick::decode_chain_in(region, old, V1.size);
                let last = chain.last().map_or(old, |(index, _)| *index);
                silent.extend(old + 1..=last);
                let items: Vec<Item> = chain.iter().flat_map(|(_, slot)| slot.items.iter().copied()).collect();
                let used = chain.first().map_or(0, |(_, slot)| slot.used_bytes);
                let chunks = if chain.len() == 1 && used <= V2.size {
                    vec![bytes[..V2.size].to_vec()]
                } else {
                    split_items(&items).map_err(|error| quick_error(old, error))?
                };
                (chunks, last)
            }
            SlotFormat::Legacy => {
                let decoded = macros::decode(MacroKind::Quick, bytes);
                if decoded.steps.is_empty() {
                    silent.push(old);
                    old += 1;
                    continue;
                }
                let chunks = if decoded.used_bytes <= V2.size {
                    vec![bytes[..V2.size].to_vec()]
                } else {
                    let items = items_from_steps(&decoded.steps).ok_or(ConvertError::QuickSplitKey { slot: old })?;
                    split_items(&items).map_err(|error| quick_error(old, error))?
                };
                (chunks, old)
            }
        };

        let start = cursor.max(old);
        if start + chunks.len() > V2.count {
            return Err(ConvertError::NoRoomIn { needed: start + chunks.len(), count: V2.count });
        }
        for (offset, chunk) in chunks.iter().enumerate() {
            let at = (start + offset) * V2.size;
            data[at..at + V2.size].copy_from_slice(&chunk[..V2.size]);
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

fn quick_error(slot: usize, error: quick::EncodeError) -> ConvertError {
    ConvertError::QuickEncode { slot, error: error.to_string() }
}

/// 예전 형식의 단계를 새 형식 항목으로 바꾼다. 일반 키를 누름과 뗌으로 나눈 단계가 있으면 `None`.
fn items_from_steps(steps: &[MacroStep]) -> Option<Vec<Item>> {
    let mut items = Vec::new();
    let mut index = 0;
    while index < steps.len() {
        let step = steps[index];
        if keys::is_modifier(step.key) {
            items.push(if step.press { Item::Press(step.key) } else { Item::Release(step.key) });
            index += 1;
        } else if step.press && steps.get(index + 1).is_some_and(|next| next.key == step.key && !next.press) {
            items.push(Item::Tap(step.key));
            index += 2;
        } else {
            return None;
        }
    }
    Some(items)
}

/// 새 형식 항목들을 56바이트 칸 여러 개로 나눠 적는다. 빈 매크로는 빈 칸 하나다.
fn split_items(items: &[Item]) -> Result<Vec<Vec<u8>>, quick::EncodeError> {
    let mut chunks = Vec::new();
    let mut at = 0usize;
    loop {
        let resume = !chunks.is_empty();
        // 남은 것이 모두 들어가면 마지막 칸이다.
        if quick::encoded_len(&items[at..], false)? <= V2.size {
            chunks.push(quick::encode_slot_sized(&items[at..], resume, false, V2.size)?);
            return Ok(chunks);
        }
        // 다음 칸으로 이어지는 칸: "다음 칸에서 이어짐" 1바이트를 남기고 들어가는 만큼 넣는다.
        let mut take = 0;
        while at + take < items.len() && quick::encoded_len(&items[at..at + take + 1], true)? <= V2.size {
            take += 1;
        }
        if take == 0 {
            return Err(quick::EncodeError::TooLong { needed: V2.size + 1, max: V2.size });
        }
        chunks.push(quick::encode_slot_sized(&items[at..at + take], resume, true, V2.size)?);
        at += take;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quick::{HEAD_START, NEXT};

    const A: u8 = 4;
    const LSHIFT: u8 = 104;

    fn v1_slot(region: &mut [u8], slot: usize, bytes: &[u8]) {
        region[slot * V1.size..slot * V1.size + bytes.len()].copy_from_slice(bytes);
    }

    fn items_from(region: &[u8], layout: QuickLayout, start: usize) -> Vec<Item> {
        quick::decode_chain_in(region, start, layout.size).into_iter().flat_map(|(_, slot)| slot.items).collect()
    }

    #[test]
    fn layout_and_keys() {
        assert_eq!(QuickLayout::for_firmware((2, 0, 2)), V1);
        assert_eq!(QuickLayout::for_firmware((2, 1, 0)), V2);
        assert_eq!(slot_key(0), 201);
        assert_eq!(slot_key(11), 212);
        assert_eq!(slot_key(12), 185);
        assert_eq!(slot_key(15), 188);
        assert_eq!(V1.count * V1.size, REGION_SIZE);
        assert_eq!(V2.count * V2.size + V2_MARKER.len(), REGION_SIZE);
    }

    #[test]
    fn short_slots_are_copied_as_they_are() {
        let mut region = vec![0u8; REGION_SIZE];
        v1_slot(&mut region, 0, &[HEAD_START, A, A + 1]);
        v1_slot(&mut region, 2, &[A, A]); // 예전 형식: 눌렀다 뗌
        let converted = convert_v1_to_v2(&region).unwrap();
        assert!(converted.moved.is_empty());
        assert!(has_v2_marker(&converted.data));
        assert_eq!(&converted.data[..3], &[HEAD_START, A, A + 1]);
        assert_eq!(&converted.data[2 * V2.size..2 * V2.size + 2], &[A, A]);
    }

    #[test]
    fn a_long_slot_continues_in_the_next_slot() {
        // 70키 녹화(머리표 + 70바이트) → 56바이트 칸 두 개. 다음 매크로는 한 칸 밀리고, 그 자리를 가리키던 빈 키는 비운다.
        let mut region = vec![0u8; REGION_SIZE];
        let mut bytes = vec![HEAD_START];
        bytes.extend((0..70).map(|i| A + (i % 26) as u8));
        v1_slot(&mut region, 0, &bytes);
        v1_slot(&mut region, 1, &[HEAD_START, A]);
        let converted = convert_v1_to_v2(&region).unwrap();
        assert_eq!(converted.slots_used[0], (0, 0, 2));
        assert_eq!(converted.data[V2.size - 1], NEXT);
        assert_eq!(items_from(&converted.data, V2, 0), items_from(&region, V1, 0));
        assert_eq!(items_from(&converted.data, V2, 2), vec![Item::Tap(A)]);
        assert_eq!(converted.moved, [(202, 203), (203, 0)]);
    }

    #[test]
    fn a_long_old_format_slot_becomes_the_new_format() {
        // 예전 형식 40키(80바이트)는 56바이트에 안 들어가 새 형식으로 바꿔 한 칸(41바이트)에 넣는다.
        let mut region = vec![0u8; REGION_SIZE];
        let bytes: Vec<u8> = (0..38).flat_map(|i| { let k = A + (i % 26) as u8; [k, k] }).collect();
        v1_slot(&mut region, 0, &bytes);
        let converted = convert_v1_to_v2(&region).unwrap();
        assert_eq!(converted.slots_used[0], (0, 0, 1));
        assert_eq!(converted.data[0], HEAD_START);
        assert_eq!(items_from(&converted.data, V2, 0).len(), 38);
    }

    #[test]
    fn modifiers_held_across_the_split_stay_paired() {
        let mut region = vec![0u8; REGION_SIZE];
        let mut bytes = vec![HEAD_START, LSHIFT];
        bytes.extend((0..65).map(|i| A + (i % 26) as u8));
        bytes.push(LSHIFT);
        v1_slot(&mut region, 0, &bytes);
        let converted = convert_v1_to_v2(&region).unwrap();
        assert_eq!(items_from(&converted.data, V2, 0), items_from(&region, V1, 0));
    }

    #[test]
    fn marker_round_trip() {
        let mut region = vec![0xFF; 10];
        put_v2_marker(&mut region);
        assert_eq!(region.len(), REGION_SIZE);
        assert!(has_v2_marker(&region));
    }
}
