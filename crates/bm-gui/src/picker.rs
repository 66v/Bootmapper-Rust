//! 키를 고르는 목록. 키맵 탭과 매크로 탭이 함께 쓴다.

use bm_core::keys::{self, KeyKind};
use eframe::egui;

/// 목록에 보여 줄 묶음과 그 이름. 숫자는 보여 주는 순서다.
fn group_title(kind: KeyKind) -> Option<(usize, &'static str)> {
    Some(match kind {
        KeyKind::Normal => (0, "일반 키"),
        KeyKind::Modifier => (1, "조합 키"),
        KeyKind::Function | KeyKind::EscTilde => (2, "FN · LED · 잠금"),
        KeyKind::DualAction(_) => (3, "듀얼 액션"),
        KeyKind::CustomMacro(_) => (4, "커스텀 매크로"),
        KeyKind::QuickMacro(_) => (5, "퀵 매크로"),
        KeyKind::Multimedia => (6, "멀티미디어"),
        KeyKind::Extended => (7, "확장 키"),
        KeyKind::None | KeyKind::Unassigned => return None,
    })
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
        ui.label("찾기");
        ui.add(egui::TextEdit::singleline(filter).desired_width(200.0));
    });
    ui.add_space(4.0);

    let wanted = filter.trim().to_lowercase();
    let mut groups: Vec<(usize, &'static str, Vec<(u8, &'static str)>)> = Vec::new();
    for (index, name) in keys::all() {
        let Some((order, title)) = group_title(keys::kind(index)) else {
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
                ui.weak("찾는 키가 없습니다.");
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
            assert!(group_title(keys::kind(index)).is_some(), "{index} {name}");
        }
    }
}
