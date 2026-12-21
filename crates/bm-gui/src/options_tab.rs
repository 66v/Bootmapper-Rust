//! 옵션 탭. 값을 바꾸면 곧바로 키보드에 쓴다.
//!
//! 고르는 칸과 체크 칸은 바꾸는 즉시, 막대는 손을 뗐을 때 쓴다. 색은 고르는 동안 값이 계속
//! 바뀌므로 옆의 "적용" 을 눌렀을 때 쓴다.

use std::ops::RangeInclusive;

use bm_core::device_info::{DeviceInfo, Rgb, RECOVERY_COUNT_MAX};
use bm_core::options::{LockKey, Setting, FN_LOCK_LED_NONE};
use eframe::egui;

use crate::i18n::{pick, tr};
use crate::worker::{Job, Loaded};

fn off() -> &'static str {
    pick("끔", "Off", "オフ")
}

/// 밑판 LED 칩 하나가 마지막 LED 데이터를 받았는지 (펌웨어 2.0.1 스플릿).
fn led_chip_text(took: bool) -> &'static str {
    if took {
        pick("받음", "received", "受信")
    } else {
        pick("받지 않음", "not received", "未受信")
    }
}

/// 자동 복구 횟수. 펌웨어는 1000 에서 멈추므로 그때는 "이상"을 붙인다.
fn recovery_count(value: u16) -> String {
    if value >= RECOVERY_COUNT_MAX {
        tr!("{RECOVERY_COUNT_MAX}번 이상", "{RECOVERY_COUNT_MAX}+ times", "{RECOVERY_COUNT_MAX} 回以上")
    } else {
        tr!("{value}번", "{value} times", "{value} 回")
    }
}

fn color_name(slot: u8) -> &'static str {
    match slot {
        1 => pick("색 1", "Color 1", "色 1"),
        2 => pick("색 2", "Color 2", "色 2"),
        _ => pick("색 3", "Color 3", "色 3"),
    }
}

fn rgb_modes() -> [&'static str; 5] {
    [off(), pick("무지개", "Rainbow", "レインボー"), color_name(1), color_name(2), color_name(3)]
}

fn fade_types() -> [&'static str; 5] {
    [
        pick("서서히", "Fade", "フェード"),
        pick("바로", "Instant", "即時"),
        pick("차례로", "Sequential", "順番"),
        pick("고정", "Fixed", "固定"),
        pick("흐름", "Flow", "フロー"),
    ]
}

fn key_modes() -> [&'static str; 3] {
    [off(), pick("색", "Color", "色"), pick("보색", "Complementary", "補色")]
}

fn full_led_modes() -> [&'static str; 5] {
    [
        off(),
        pick("숨쉬기", "Breathing", "呼吸"),
        pick("켬", "On", "オン"),
        pick("누르면 밝게", "Brighter on keypress", "押すと明るく"),
        pick("누르면 어둡게", "Dimmer on keypress", "押すと暗く"),
    ]
}

fn lock_led_modes() -> [&'static str; 7] {
    [
        pick("잠금 표시", "Lock indicator", "ロック表示"),
        pick("항상 켬", "Always on", "常にオン"),
        pick("항상 끔", "Always off", "常にオフ"),
        pick("반대로", "Inverted", "反転"),
        pick("FN2 잠금 표시", "FN2 lock indicator", "FN2 ロック表示"),
        pick("FN3 잠금 표시", "FN3 lock indicator", "FN3 ロック表示"),
        pick("FN2/FN3 잠금 표시", "FN2/FN3 lock indicator", "FN2/FN3 ロック表示"),
    ]
}

fn numlock_layers() -> [&'static str; 4] {
    [pick("쓰지 않음", "Not used", "使わない"), "FN", "FN2", "FN3"]
}

/// FN 잠금 표시에 쓸 색. 펌웨어 값은 차례로 15, 0, 1, 2 다.
fn fn_lock_choices() -> [(u8, &'static str); 4] {
    [
        (FN_LOCK_LED_NONE, pick("표시 안 함", "None", "表示しない")),
        (0, color_name(1)),
        (1, color_name(2)),
        (2, color_name(3)),
    ]
}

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
        .unwrap_or_else(|| tr!("값 {value}", "Value {value}", "値 {value}"));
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
    let choices = fn_lock_choices();
    let text = choices
        .iter()
        .find(|(number, _)| number == value)
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| tr!("값 {value}", "Value {value}", "値 {value}"));
    egui::ComboBox::from_id_salt(id).selected_text(text).width(190.0).show_ui(ui, |ui| {
        for (number, name) in choices {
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
            let firmware = device.firmware;
            let leds = device.led_count;
            let slot_size = if device.has_quick_macro_extra() { 76 } else { 48 };
            ui.label(tr!(
                "펌웨어 {firmware} {major}.{minor}.{patch} · RGB LED {leds}개 · 퀵 매크로 한 칸 {slot_size}바이트",
                "Firmware {firmware} {major}.{minor}.{patch} · {leds} RGB LEDs · Quick macro slot {slot_size} bytes",
                "ファームウェア {firmware} {major}.{minor}.{patch} · RGB LED {leds} 個 · クイックマクロ 1 スロット {slot_size} バイト"
            ));
            // 스플릿 키보드에서 USB 가 없는 반쪽과의 통신 상태(펌웨어 2.0.1). 읽은 때의 값이라 "새로 고침"으로 다시 읽는다.
            if let Some(link) = device.split_link {
                let (disconnects, recoveries) = (link.disconnects, link.recoveries);
                let text = if link.responding {
                    tr!(
                        "반대쪽 절반: 응답 중 · 켜진 뒤 끊김 {disconnects}번 · 통신이 멈춰 되살림 {recoveries}번",
                        "Other half: responding · dropped {disconnects} times · link recovered {recoveries} times since power-on",
                        "反対側: 応答あり · 起動後の切断 {disconnects} 回 · 通信停止からの復旧 {recoveries} 回"
                    )
                } else {
                    tr!(
                        "반대쪽 절반: 응답 없음 · 켜진 뒤 끊김 {disconnects}번 · 통신이 멈춰 되살림 {recoveries}번",
                        "Other half: not responding · dropped {disconnects} times · link recovered {recoveries} times since power-on",
                        "反対側: 応答なし · 起動後の切断 {disconnects} 回 · 通信停止からの復旧 {recoveries} 回"
                    )
                };
                let color = if link.responding { ui.visuals().text_color() } else { ui.visuals().warn_fg_color };
                ui.colored_label(color, text);
                // 밑판 LED 칩(왼쪽·오른쪽)이 마지막 LED 데이터를 받았는지. 보낸 적이 없으면 적지 않는다.
                if let Some(chips) = link.led_chips {
                    let (left, right) = (led_chip_text(chips.left), led_chip_text(chips.right));
                    let text = tr!(
                        "밑판 LED 칩: 왼쪽 {left} · 오른쪽 {right}",
                        "Underglow LED chips: left {left} · right {right}",
                        "底面 LED チップ: 左 {left} · 右 {right}"
                    );
                    let color = if chips.left && chips.right { ui.visuals().text_color() } else { ui.visuals().warn_fg_color };
                    ui.colored_label(color, text);
                }
            }
            // 키보드가 멈췄다가 스스로 풀린 기록(펌웨어 2.0.2, 누적). 한 번도 없으면 적지 않는다.
            if let Some(recovery) = crate::screenshot::demo_recovery().or(device.recovery) {
                if recovery.stalls > 0 || recovery.hangs > 0 {
                    let (stalls, hangs) = (recovery_count(recovery.stalls), recovery_count(recovery.hangs));
                    let text = tr!(
                        "자동 복구(누적): PC 가 키 입력을 가져가지 않아 다시 연결 {stalls} · 키보드가 멈춰 다시 시작 {hangs}",
                        "Self-recovery (total): reconnected because the PC stopped reading keys {stalls} · restarted after a freeze {hangs}",
                        "自動復旧(累計): PC がキー入力を受け取らず再接続 {stalls} · キーボード停止で再起動 {hangs}"
                    );
                    ui.colored_label(ui.visuals().warn_fg_color, text);
                }
            }
            ui.add_space(8.0);

            ui.add_enabled_ui(!busy, |ui| {
                ui.heading("RGB LED");
                grid(ui, "rgb", |ui| {
                    ui.label(tr!("모드", "Mode", "モード"));
                    if choice(ui, "rgb-mode", &mut draft.rgb_mode, &rgb_modes()) {
                        apply(Setting::RgbMode(draft.rgb_mode));
                    }
                    ui.end_row();

                    // 펌웨어는 LED 개수에 따라 밝기를 낮추므로 막대도 그 값까지만 움직인다.
                    ui.label(tr!("밝기", "Brightness", "明るさ"));
                    ui.horizontal(|ui| {
                        let max = device.rgb_brightness_max();
                        if level(ui, &mut draft.rgb_brightness, 1..=max) {
                            apply(Setting::RgbBrightness(draft.rgb_brightness));
                        }
                        if device.rgb_brightness_limited_by_led_count() {
                            let leds = device.led_count;
                            ui.weak(tr!(
                                "LED {leds}개라 최대 {max} (USB 전류 한도)",
                                "Max {max} with {leds} LEDs (USB current limit)",
                                "LED {leds} 個のため最大 {max} (USB 電流の上限)"
                            ))
                            .on_hover_text(tr!(
                                "밑판 LED 전체가 USB 에서 쓸 수 있는 전류(약 400mA)를 LED 개수로 나눠 LED 하나의 밝기 한도를 정합니다. LED 가 많을수록 한도가 낮아집니다. 빨강·초록·파랑 한 가지 색은 끝까지 밝아지고, 흰색처럼 여러 색을 섞을수록 이 한도에 걸립니다.",
                                "The firmware splits the current the underglow may draw from USB (about 400 mA) across all LEDs, so more LEDs mean a lower limit per LED. A single red, green or blue reaches full brightness; mixed colors such as white hit this limit.",
                                "底面 LED 全体が USB から使える電流(約 400mA)を LED の数で分け、LED 1 個の明るさの上限を決めます。LED が多いほど上限が下がります。赤・緑・青の単色は最後まで明るくなり、白のように色を混ぜるほどこの上限にかかります。"
                            ));
                        }
                    });
                    ui.end_row();

                    for slot in 0..3 {
                        ui.label(color_name(slot as u8 + 1));
                        ui.horizontal(|ui| {
                            color(ui, &mut draft.colors[slot]);
                            ui.monospace(draft.colors[slot].to_string());
                            if apply_button(ui, draft.colors[slot] != device.colors[slot]) {
                                apply(Setting::RgbColor { slot: slot as u8 + 1, color: draft.colors[slot] });
                            }
                        });
                        ui.end_row();
                    }

                    ui.label(tr!("무지개 색", "Rainbow colors", "レインボー色"));
                    ui.horizontal(|ui| {
                        for slot in 0..draft.rainbow.len() {
                            color(ui, &mut draft.rainbow[slot]);
                        }
                        if apply_button(ui, draft.rainbow != device.rainbow) {
                            rainbow = Some(draft.rainbow);
                        }
                    });
                    ui.end_row();

                    ui.label(tr!("무지개 전환 방식", "Rainbow transition", "レインボーの切り替え方"));
                    if choice(ui, "fade", &mut draft.fade_type, &fade_types()) {
                        apply(Setting::FadeType(draft.fade_type));
                    }
                    ui.end_row();

                    ui.label(tr!("전환 속도", "Transition speed", "切り替え速度"));
                    if level(ui, &mut draft.transition_delay, 1..=250) {
                        apply(Setting::TransitionDelay(draft.transition_delay));
                    }
                    ui.end_row();

                    ui.label(tr!("키를 누를 때의 효과", "Keypress effect", "キーを押したときの効果"));
                    if choice(ui, "key-mode", &mut draft.key_event_mode, &key_modes()) {
                        apply(Setting::KeyEventMode(draft.key_event_mode));
                    }
                    ui.end_row();

                    ui.label(tr!("키를 누를 때의 색", "Keypress color", "キーを押したときの色"));
                    ui.horizontal(|ui| {
                        color(ui, &mut draft.key_color);
                        ui.monospace(draft.key_color.to_string());
                        if apply_button(ui, draft.key_color != device.key_color) {
                            apply(Setting::KeyColor(draft.key_color));
                        }
                    });
                    ui.end_row();

                    ui.label(tr!("FN2 잠금 표시", "FN2 lock indicator", "FN2 ロック表示"));
                    let mut fn_lock_changed = fn_lock_choice(ui, "fn2-lock", &mut draft.fn2_lock_led);
                    ui.end_row();
                    ui.label(tr!("FN3 잠금 표시", "FN3 lock indicator", "FN3 ロック表示"));
                    fn_lock_changed |= fn_lock_choice(ui, "fn3-lock", &mut draft.fn3_lock_led);
                    if fn_lock_changed {
                        apply(Setting::FnLockLed { fn2: draft.fn2_lock_led, fn3: draft.fn3_lock_led });
                    }
                    ui.end_row();
                });

                ui.add_space(12.0);
                ui.heading(tr!("풀 LED", "Switch LEDs", "スイッチ LED"));
                grid(ui, "full-led", |ui| {
                    ui.label(tr!("모드", "Mode", "モード"));
                    if choice(ui, "led-mode", &mut draft.full_led_mode, &full_led_modes()) {
                        apply(Setting::FullLedMode(draft.full_led_mode));
                    }
                    ui.end_row();

                    ui.label(tr!("밝기", "Brightness", "明るさ"));
                    if level(ui, &mut draft.full_led_brightness, 1..=255) {
                        apply(Setting::FullLedBrightness(draft.full_led_brightness));
                    }
                    ui.end_row();

                    ui.label(tr!("전원을 켤 때", "At power on", "電源を入れたとき"));
                    let start_off = tr!("LED 를 끈 상태로 시작", "Start with LEDs off", "LED を消した状態で始める");
                    if ui.checkbox(&mut draft.led_off_at_power_on, start_off).changed() {
                        apply(Setting::LedOffAtPowerOn(draft.led_off_at_power_on));
                    }
                    ui.end_row();
                });

                ui.add_space(12.0);
                ui.heading(tr!("잠금 LED", "Lock LEDs", "ロック LED"));
                grid(ui, "lock-led", |ui| {
                    let keys = [("NumLock", LockKey::Num), ("CapsLock", LockKey::Caps), ("ScrollLock", LockKey::Scroll)];
                    for (slot, (name, key)) in keys.into_iter().enumerate() {
                        ui.label(name);
                        if choice(ui, name, &mut draft.lock_led_modes[slot], &lock_led_modes()) {
                            apply(Setting::LockLed { key, mode: draft.lock_led_modes[slot] });
                        }
                        ui.end_row();
                    }
                });

                ui.add_space(12.0);
                ui.heading(tr!("키보드 동작", "Keyboard behavior", "キーボードの動作"));
                grid(ui, "behaviour", |ui| {
                    ui.label("Shift + Esc");
                    if ui.checkbox(&mut draft.esc_to_tilde, tr!("~ 로 입력", "Types ~", "~ を入力")).changed() {
                        apply(Setting::EscToTilde(draft.esc_to_tilde));
                    }
                    ui.end_row();

                    ui.label(tr!("NumLock 이 켜졌을 때의 레이어", "Layer while NumLock is on", "NumLock がオンのときのレイヤー"));
                    if choice(ui, "numlock-layer", &mut draft.numlock_layer, &numlock_layers()) {
                        apply(Setting::NumlockLayer(draft.numlock_layer));
                    }
                    ui.end_row();

                    ui.label(tr!("디바운스", "Debounce", "デバウンス"));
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

/// 색을 바꿨을 때만 보이는 "적용" 단추. 바꾸지 않았을 때도 보이지 않게 자리를 잡아 둔다.
/// 그래서 단추가 생기고 사라질 때 그 줄의 높이와 너비가 바뀌지 않는다. 눌렀으면 참이다.
fn apply_button(ui: &mut egui::Ui, visible: bool) -> bool {
    ui.add_visible(visible, egui::Button::new(tr!("적용", "Apply", "適用"))).clicked()
}
