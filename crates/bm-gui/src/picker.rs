//! 키를 고르는 목록. 키맵 탭과 매크로 탭이 함께 쓴다.

use bm_core::keys::{self, KeyKind};
use eframe::egui;

use crate::i18n::{pick, tr};

/// 목록에 보여 줄 묶음과 그 이름. 숫자는 보여 주는 순서다.
///
/// 퀵 매크로 녹화 키와 쉼 키는 펌웨어에서는 FN 키 묶음이지만, 퀵 매크로를 쓸 때 함께 찾는
/// 키라서 퀵 매크로 묶음에 둔다.
fn group_title(index: u8) -> Option<(usize, &'static str)> {
    if is_quick_macro_tool(index) {
        return Some((5, pick("퀵 매크로", "Quick macro", "クイックマクロ")));
    }
    Some(match keys::kind(index) {
        KeyKind::Normal => (0, pick("일반 키", "Normal keys", "通常キー")),
        KeyKind::Modifier => (1, pick("조합 키", "Modifiers", "修飾キー")),
        KeyKind::Function | KeyKind::EscTilde => (2, pick("FN · LED · 잠금", "FN · LED · Lock", "FN · LED · ロック")),
        KeyKind::DualAction(_) => (3, pick("듀얼 액션", "Dual action", "デュアルアクション")),
        KeyKind::CustomMacro(_) => (4, pick("커스텀 매크로", "Custom macro", "カスタムマクロ")),
        KeyKind::QuickMacro(_) => (5, pick("퀵 매크로", "Quick macro", "クイックマクロ")),
        KeyKind::Multimedia => (6, pick("멀티미디어", "Multimedia", "マルチメディア")),
        KeyKind::Extended => (7, pick("확장 키", "Extended keys", "拡張キー")),
        KeyKind::None | KeyKind::Unassigned => return None,
    })
}

/// 퀵 매크로를 녹화할 때 쓰는 키. 퀵 매크로 묶음의 맨 앞에 둔다.
fn is_quick_macro_tool(index: u8) -> bool {
    index == keys::QUICK_MACRO_RECORD || index == keys::QUICK_MACRO_DELAY
}

/// 묶음 안에서의 순서. 녹화 키, 쉼 키, 나머지(번호 순) 차례다.
fn order_in_group(index: u8) -> (u8, u8) {
    let rank = match index {
        keys::QUICK_MACRO_RECORD => 0,
        keys::QUICK_MACRO_DELAY => 1,
        _ => 2,
    };
    (rank, index)
}

/// 찾기 칸과 키 목록을 그린다. 키를 눌렀으면 그 키 번호를 돌려준다.
///
/// `allow` 가 거짓을 돌려주는 키는 목록에 넣지 않는다. `none_label` 을 주면 맨 위에
/// "없음"(키 번호 0)을 고르는 단추를 둔다.
pub fn show(
    ui: &mut egui::Ui,
    filter: &mut String,
    enabled: bool,
    allow: impl Fn(u8) -> bool,
    none_label: Option<&str>,
) -> Option<u8> {
    ui.horizontal(|ui| {
        ui.label(tr!("찾기", "Search", "検索"));
        ui.add(egui::TextEdit::singleline(filter).desired_width(200.0));
    });
    ui.add_space(4.0);

    let wanted = filter.trim().to_lowercase();
    let mut groups: Vec<(usize, &'static str, Vec<(u8, &'static str)>)> = Vec::new();
    for (index, name) in keys::all() {
        let Some((order, title)) = group_title(index) else {
            continue;
        };
        if !allow(index) || (!wanted.is_empty() && !name.to_lowercase().contains(&wanted)) {
            continue;
        }
        match groups.iter_mut().find(|(group, _, _)| *group == order) {
            Some((_, _, members)) => members.push((index, name)),
            None => groups.push((order, title, vec![(index, name)])),
        }
    }
    groups.sort_by_key(|(order, _, _)| *order);
    for (_, _, members) in &mut groups {
        members.sort_by_key(|(index, _)| order_in_group(*index));
    }

    let mut picked = None;
    // 스크롤은 키를 고를 수 없을 때도 되게 한다. 목록 아래쪽을 미리 볼 수 있어야 한다.
    egui::ScrollArea::vertical().id_salt("key-picker").auto_shrink(false).show(ui, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            if let Some(label) = none_label {
                if wanted.is_empty() && ui.button(label).clicked() {
                    picked = Some(0);
                }
            }
            for (_, title, members) in &groups {
                ui.add_space(6.0);
                ui.strong(*title);
                ui.horizontal_wrapped(|ui| {
                    for (index, name) in members {
                        if ui.button(*name).clicked() {
                            picked = Some(*index);
                        }
                    }
                });
            }
            if groups.is_empty() {
                ui.weak(tr!("찾는 키가 없습니다.", "No matching keys.", "該当するキーがありません。"));
            }
        });
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_key_lands_in_a_group() {
        for (index, name) in keys::all() {
            assert!(group_title(index).is_some(), "{index} {name}");
        }
    }

    #[test]
    fn quick_macro_record_and_delay_keys_sit_with_the_quick_macros() {
        let quick = group_title(201).unwrap();

        assert_eq!(group_title(keys::QUICK_MACRO_RECORD), Some(quick));
        assert_eq!(group_title(keys::QUICK_MACRO_DELAY), Some(quick));
        assert_eq!(keys::name(keys::QUICK_MACRO_RECORD), Some("Qck Macro Start"));
        assert_eq!(keys::name(keys::QUICK_MACRO_DELAY), Some("Qck Macro Delay"));

        // 묶음 안에서는 녹화 키, 쉼 키, Macro1 순서다.
        let mut members = vec![201, keys::QUICK_MACRO_DELAY, keys::QUICK_MACRO_RECORD];
        members.sort_by_key(|&index| order_in_group(index));
        assert_eq!(members, [keys::QUICK_MACRO_RECORD, keys::QUICK_MACRO_DELAY, 201]);
    }
}
