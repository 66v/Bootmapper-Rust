//! 옵션 탭. 값을 바꾸면 곧바로 키보드에 쓴다.
//!
//! 고르는 칸과 체크 칸은 바꾸는 즉시, 막대는 손을 뗐을 때 쓴다. 색은 고르는 동안 값이 계속
//! 바뀌므로 옆의 "적용" 을 눌렀을 때 쓴다.

use std::ops::RangeInclusive;

use bm_core::device_info::{DeviceInfo, Rgb};
use bm_core::options::{LockKey, Setting, FN_LOCK_LED_NONE};
use eframe::egui;

use crate::worker::{Job, Loaded};

const RGB_MODES: [&str; 5] = ["끔", "무지개", "색 1", "색 2", "색 3"];
const FADE_TYPES: [&str; 5] = ["서서히", "바로", "차례로", "고정", "흐름"];
const KEY_MODES: [&str; 3] = ["끔", "색", "보색"];
const FULL_LED_MODES: [&str; 5] = ["끔", "숨쉬기", "켬", "누르면 밝게", "누르면 어둡게"];
const LOCK_LED_MODES: [&str; 7] = [
    "잠금 표시",
    "항상 켬",
    "항상 끔",
    "반대로",
    "FN2 잠금 표시",
    "FN3 잠금 표시",
    "FN2/FN3 잠금 표시",
];
const NUMLOCK_LAYERS: [&str; 4] = ["쓰지 않음", "FN", "FN2", "FN3"];
/// FN 잠금 표시에 쓸 색. 펌웨어 값은 차례로 15, 0, 1, 2 다.
const FN_LOCK_CHOICES: [(u8, &str); 4] =
    [(FN_LOCK_LED_NONE, "표시 안 함"), (0, "색 1"), (1, "색 2"), (2, "색 3")];

#[derive(Default)]
pub struct OptionsTab {
    /// 화면에서 고치고 있는 값. 키보드에서 새로 읽을 때마다 그 값으로 바뀐다.
    draft: Option<DeviceInfo>,
}

/// 번호로 고르는 칸. 값이 바뀌었으면 참.
fn choice(ui: &mut egui::Ui, id: &str, value: &mut u8, names: &[&str]) -> bool {
    let before = *value;
    let text = names
        .get(usize::from(*value))
        .map(|name| name.to_string())
        .unwrap_or_else(|| format!("값 {value}"));
    egui::ComboBox::from_id_salt(id).selected_text(text).width(190.0).show_ui(ui, |ui| {
        for (index, name) in names.iter().enumerate() {
            ui.selectable_value(value, index as u8, *name);
        }
    });
    *value != before
}

/// FN 잠금 표시 색을 고르는 칸. 값이 바뀌었으면 참.
fn fn_lock_choice(ui: &mut egui::Ui, id: &str, value: &mut u8) -> bool {
    let before = *value;
    let text = FN_LOCK_CHOICES
        .iter()
        .find(|(number, _)| number == value)
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| format!("값 {value}"));
    egui::ComboBox::from_id_salt(id).selected_text(text).width(190.0).show_ui(ui, |ui| {
        for (number, name) in FN_LOCK_CHOICES {
            ui.selectable_value(value, number, name);
        }
    });
    *value != before
}

/// 막대. 손을 뗐거나 방향키로 바꿨으면 참.
fn level(ui: &mut egui::Ui, value: &mut u8, range: RangeInclusive<u8>) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = 220.0;
        let response = ui.add(egui::Slider::new(value, range).show_value(false));
        ui.monospace(format!("{value:3}"));
        response.drag_stopped() || (response.changed() && !response.dragged())
    })
    .inner
}

fn color(ui: &mut egui::Ui, value: &mut Rgb) {
    let mut srgb = [value.r, value.g, value.b];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        *value = Rgb { r: srgb[0], g: srgb[1], b: srgb[2] };
    }
}

fn grid(ui: &mut egui::Ui, id: &str, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([24.0, 8.0]).min_col_width(170.0).show(ui, contents);
}

impl OptionsTab {
    pub fn set_info(&mut self, info: &DeviceInfo) {
        self.draft = Some(info.clone());
    }

    pub fn show(&mut self, ui: &mut egui::Ui, loaded: &Loaded, busy: bool, jobs: &mut Vec<Job>) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let device = &loaded.info;
        let path = &loaded.path;
        let mut apply = |setting: Setting| {
            if setting.validate().is_ok() {
                jobs.push(Job::ApplySetting { path: path.clone(), setting });
            }
        };
        let mut rainbow = None;

        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let (major, minor, patch) = device.version;
            ui.label(format!(
                "펌웨어 {} {major}.{minor}.{patch} · RGB LED {}개 · 퀵 매크로 한 칸 {}바이트",
                device.firmware,
                device.led_count,
                if device.has_quick_macro_extra() { 76 } else { 48 }
            ));
            ui.add_space(8.0);

            ui.add_enabled_ui(!busy, |ui| {
                ui.heading("RGB LED");
                grid(ui, "rgb", |ui| {
                    ui.label("모드");
                    if choice(ui, "rgb-mode", &mut draft.rgb_mode, &RGB_MODES) {
                        apply(Setting::RgbMode(draft.rgb_mode));
                    }
                    ui.end_row();

                    ui.label("밝기");
                    if level(ui, &mut draft.rgb_brightness, 1..=255) {
                        apply(Setting::RgbBrightness(draft.rgb_brightness));
                    }
                    ui.end_row();

                    for slot in 0..3 {
                        ui.label(format!("색 {}", slot + 1));
                        ui.horizontal(|ui| {
                            color(ui, &mut draft.colors[slot]);
                            ui.monospace(draft.colors[slot].to_string());
                            if draft.colors[slot] != device.colors[slot] && ui.button("적용").clicked() {
                                apply(Setting::RgbColor { slot: slot as u8 + 1, color: draft.colors[slot] });
                            }
                        });
                        ui.end_row();
                    }

                    ui.label("무지개 색");
                    ui.horizontal(|ui| {
                        for slot in 0..draft.rainbow.len() {
                            color(ui, &mut draft.rainbow[slot]);
                        }
                        if draft.rainbow != device.rainbow && ui.button("적용").clicked() {
                            rainbow = Some(draft.rainbow);
                        }
                    });
                    ui.end_row();

                    ui.label("무지개 전환 방식");
                    if choice(ui, "fade", &mut draft.fade_type, &FADE_TYPES) {
                        apply(Setting::FadeType(draft.fade_type));
                    }
                    ui.end_row();

                    ui.label("전환 속도");
                    if level(ui, &mut draft.transition_delay, 1..=250) {
                        apply(Setting::TransitionDelay(draft.transition_delay));
                    }
                    ui.end_row();

                    ui.label("키를 누를 때의 효과");
                    if choice(ui, "key-mode", &mut draft.key_event_mode, &KEY_MODES) {
                        apply(Setting::KeyEventMode(draft.key_event_mode));
                    }
                    ui.end_row();

                    ui.label("키를 누를 때의 색");
                    ui.horizontal(|ui| {
                        color(ui, &mut draft.key_color);
                        ui.monospace(draft.key_color.to_string());
                        if draft.key_color != device.key_color && ui.button("적용").clicked() {
                            apply(Setting::KeyColor(draft.key_color));
                        }
                    });
                    ui.end_row();

                    ui.label("FN2 잠금 표시");
                    let mut fn_lock_changed = fn_lock_choice(ui, "fn2-lock", &mut draft.fn2_lock_led);
                    ui.end_row();
                    ui.label("FN3 잠금 표시");
                    fn_lock_changed |= fn_lock_choice(ui, "fn3-lock", &mut draft.fn3_lock_led);
                    if fn_lock_changed {
                        apply(Setting::FnLockLed { fn2: draft.fn2_lock_led, fn3: draft.fn3_lock_led });
                    }
                    ui.end_row();
                });

                ui.add_space(12.0);
                ui.heading("풀 LED");
                grid(ui, "full-led", |ui| {
                    ui.label("모드");
                    if choice(ui, "led-mode", &mut draft.full_led_mode, &FULL_LED_MODES) {
                        apply(Setting::FullLedMode(draft.full_led_mode));
                    }
                    ui.end_row();

                    ui.label("밝기");
                    if level(ui, &mut draft.full_led_brightness, 1..=255) {
                        apply(Setting::FullLedBrightness(draft.full_led_brightness));
                    }
                    ui.end_row();

                    ui.label("전원을 켤 때");
                    if ui.checkbox(&mut draft.led_off_at_power_on, "LED 를 끈 상태로 시작").changed() {
                        apply(Setting::LedOffAtPowerOn(draft.led_off_at_power_on));
                    }
                    ui.end_row();
                });

                ui.add_space(12.0);
                ui.heading("잠금 LED");
                grid(ui, "lock-led", |ui| {
                    let keys = [("NumLock", LockKey::Num), ("CapsLock", LockKey::Caps), ("ScrollLock", LockKey::Scroll)];
                    for (slot, (name, key)) in keys.into_iter().enumerate() {
                        ui.label(name);
                        if choice(ui, name, &mut draft.lock_led_modes[slot], &LOCK_LED_MODES) {
                            apply(Setting::LockLed { key, mode: draft.lock_led_modes[slot] });
                        }
                        ui.end_row();
                    }
                });

                ui.add_space(12.0);
                ui.heading("키보드 동작");
                grid(ui, "behaviour", |ui| {
                    ui.label("Shift + Esc");
                    if ui.checkbox(&mut draft.esc_to_tilde, "~ 로 입력").changed() {
                        apply(Setting::EscToTilde(draft.esc_to_tilde));
                    }
                    ui.end_row();

                    ui.label("NumLock 이 켜졌을 때의 레이어");
                    if choice(ui, "numlock-layer", &mut draft.numlock_layer, &NUMLOCK_LAYERS) {
                        apply(Setting::NumlockLayer(draft.numlock_layer));
                    }
                    ui.end_row();

                    ui.label("디바운스");
                    if level(ui, &mut draft.debounce, 0..=100) {
                        apply(Setting::Debounce(draft.debounce));
                    }
                    ui.end_row();
                });
            });
        });

        if let Some(colors) = rainbow {
            jobs.push(Job::WriteRainbow { path: path.clone(), colors });
        }
    }
}
