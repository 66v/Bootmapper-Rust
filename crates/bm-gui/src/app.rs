//! 창 전체. 위에 키보드 고르는 줄, 가운데에 탭, 아래에 진행 상황이 있다.

use bm_core::custom_layout::{self, CustomLayout};
use bm_core::quick_layout::QuickLayout;
use bm_core::macros::MacroKind;
use bm_core::savefile::Region;
use eframe::egui;

use crate::common::{self, Notes};
use crate::dual_tab::DualTab;
use crate::i18n::{self, tr, Lang};
use crate::keymap_tab::KeymapTab;
use crate::macro_tab::MacroTab;
use crate::options_tab::OptionsTab;
use crate::rename::{Outcome, RenameDialog};
use crate::screenshot::{Demo, ScreenshotPlan};
use bm_ops::settings::Settings;
use crate::worker::{DeviceRow, Event, Job, Loaded, Worker};

/// 아래쪽에 남겨 두는 소식의 수.
const STATUS_LINES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Options,
    Keymap,
    DualAction,
    CustomMacro,
    QuickMacro,
}

/// 아래쪽에 보이는 소식 한 줄.
struct StatusLine {
    text: String,
    is_error: bool,
}

pub struct App {
    worker: Worker,
    devices: Vec<DeviceRow>,
    /// 부트로더 상태로 남아 있는 키보드의 수.
    bootloaders: usize,
    /// 고른 키보드의 장치 경로.
    selected: Option<String>,
    /// 고른 키보드에서 읽은 설정.
    loaded: Option<Box<Loaded>>,
    /// 올리지 않은 내용이 있는데 다른 키보드를 골랐을 때, 확인을 기다리는 키보드의 장치 경로.
    pending_switch: Option<String>,
    tab: Tab,
    /// 지금 하는 일의 진행 상황.
    progress: Option<String>,
    status: Vec<StatusLine>,
    options: OptionsTab,
    keymap: KeymapTab,
    dual: DualTab,
    custom_macros: MacroTab,
    quick_macros: MacroTab,
    screenshot: Option<ScreenshotPlan>,
    /// 이 PC 의 설정(키보드 이름).
    settings: Settings,
    /// 설정 파일을 읽지 못했을 때의 이유. 이때는 덮어쓰지 않도록 이름을 저장하지 않는다.
    settings_error: Option<String>,
    /// 열려 있는 이름 붙이기 창.
    rename: Option<RenameDialog>,
    /// "모두 키보드에 올리기" 확인 창을 띄우고 있는가.
    confirming_upload_all: bool,
}

impl App {
    pub fn new(creation: &eframe::CreationContext<'_>) -> Self {
        crate::fonts::install(&creation.egui_ctx);
        // 스크롤 막대를 늘 보이게 한다. 기본값은 마우스를 올려야 가는 막대가 나타나서,
        // 창이 작을 때 목록 아래에 더 있다는 것을 알기 어렵다.
        creation.egui_ctx.all_styles_mut(|style| {
            style.spacing.scroll = egui::style::ScrollStyle::solid();
        });
        let (settings, load_error) = match Settings::load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error.to_string())),
        };
        // 언어는 설정 파일에 고른 값이 있으면 그것을, 없으면 OS 의 표시 언어를 쓴다.
        // 일하는 스레드가 첫 일의 이름을 만들기 전에 정해야 한다.
        i18n::set_lang(settings.language().and_then(Lang::from_code).unwrap_or_else(i18n::system_lang));

        let mut worker = Worker::start(creation.egui_ctx.clone());
        worker.submit(Job::Refresh);

        let screenshot = ScreenshotPlan::from_environment();
        let tab = match screenshot.as_ref().map(|plan| plan.tab.as_str()) {
            Some("keymap") => Tab::Keymap,
            Some("dual") => Tab::DualAction,
            Some("macro") => Tab::CustomMacro,
            Some("qmacro") => Tab::QuickMacro,
            _ => Tab::Options,
        };
        let settings_error = load_error.map(|error| {
            tr!(
                "설정 파일을 읽지 못해 이름과 언어를 저장할 수 없습니다. ({error})",
                "Could not read the settings file, so names and the language cannot be saved. ({error})",
                "設定ファイルを読み込めないため、名前と言語を保存できません。({error})"
            )
        });
        let mut app = App {
            worker,
            devices: Vec::new(),
            bootloaders: 0,
            selected: None,
            loaded: None,
            pending_switch: None,
            tab,
            progress: None,
            status: Vec::new(),
            options: OptionsTab::default(),
            keymap: KeymapTab::default(),
            dual: DualTab::default(),
            custom_macros: MacroTab::new(MacroKind::Custom),
            quick_macros: MacroTab::new(MacroKind::Quick),
            screenshot,
            settings,
            settings_error: settings_error.clone(),
            rename: None,
            confirming_upload_all: false,
        };
        if let Some(error) = settings_error {
            app.say(error, true);
        }
        app
    }

    /// 화면 언어를 바꾸고 설정 파일에 저장한다. 설정 파일을 읽지 못했으면 저장하지 않는다.
    fn change_language(&mut self, lang: Lang) {
        i18n::set_lang(lang);
        if self.settings_error.is_some() {
            return;
        }
        self.settings.set_language(lang.code());
        if let Err(error) = self.settings.save() {
            self.say(
                tr!(
                    "언어를 저장하지 못했습니다: {error}",
                    "Could not save the language: {error}",
                    "言語を保存できませんでした: {error}"
                ),
                true,
            );
        }
    }

    /// 목록과 위쪽 줄에 보이는 키보드 이름. 이름을 붙였으면 이름만, 아니면 펌웨어 종류와 버전.
    /// 펌웨어는 옵션 탭 맨 위에 나오므로 이름 옆에 다시 적지 않는다. 마우스를 올리면 보인다.
    fn row_label(&self, row: &DeviceRow) -> String {
        match row.key.as_ref().and_then(|key| self.settings.name(key)) {
            Some(name) => name.to_string(),
            None => row.firmware.clone(),
        }
    }

    /// 고른 키보드의 이름 붙이기 창을 연다. 정보를 읽지 못한 키보드면 열지 않는다.
    fn open_rename(&mut self) {
        let Some(row) = self.selected.as_ref().and_then(|path| self.devices.iter().find(|row| &row.path == path))
        else {
            return;
        };
        if let Some(key) = row.key.clone() {
            let current = self.settings.name(&key).map(str::to_string);
            self.rename = Some(RenameDialog::new(key, row.firmware.clone(), current.as_deref()));
        }
    }

    fn say(&mut self, text: impl Into<String>, is_error: bool) {
        self.status.push(StatusLine { text: text.into(), is_error });
        if self.status.len() > STATUS_LINES {
            self.status.remove(0);
        }
    }

    /// "모두 키보드에 올리기"에 들어갈 탭마다의 바뀐 내용. 확인 창에 한 줄씩 보인다. 고친 탭이 없으면 비어 있다.
    fn upload_all_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let slots = |changed: Vec<usize>| changed.iter().map(|slot| (slot + 1).to_string()).collect::<Vec<_>>().join(", ");
        let cells = self.keymap.changed_cells();
        if cells > 0 {
            lines.push(tr!("키맵: {cells}칸", "Keymap: {cells} key(s)", "キーマップ: {cells} キー"));
        }
        let pairs = self.dual.changed_pairs();
        if pairs > 0 {
            lines.push(tr!("듀얼 액션: {pairs}쌍", "Dual actions: {pairs} pair(s)", "デュアルアクション: {pairs} ペア"));
        }
        let custom = self.custom_macros.changed_slots();
        if !custom.is_empty() {
            let list = slots(custom);
            lines.push(tr!("커스텀 매크로: {list}번 칸", "Custom macros: slot {list}", "カスタムマクロ: スロット {list}"));
        }
        let quick = self.quick_macros.changed_slots();
        if !quick.is_empty() {
            let list = slots(quick);
            lines.push(tr!("퀵 매크로: {list}번 칸", "Quick macros: slot {list}", "クイックマクロ: スロット {list}"));
        }
        lines
    }

    /// 고친 탭을 모두 올리는 일. 플래시 영역은 주소 순서와 상관없이 한 번에 쓴다(`bm_ops::run_flash_many`).
    fn upload_all_job(&self, path: &str) -> Job {
        let mut flash = Vec::new();
        if self.keymap.changed_cells() > 0 {
            flash.push((Region::Keymap, self.keymap.edited().to_vec()));
        }
        if self.dual.changed_pairs() > 0 {
            flash.push((Region::DualAction, self.dual.upload_data()));
        }
        if !self.custom_macros.changed_slots().is_empty() {
            flash.push((Region::CustomMacro, self.custom_macros.upload_data()));
        }
        let quick_macros =
            (!self.quick_macros.changed_slots().is_empty()).then(|| self.quick_macros.upload_data());
        Job::UploadAll { path: path.to_string(), flash, quick_macros }
    }

    /// 키보드에 올리지 않은 고친 내용이 어느 탭에든 있는가.
    fn has_edits(&self) -> bool {
        self.keymap.has_edits()
            || self.dual.has_edits()
            || self.custom_macros.has_edits()
            || self.quick_macros.has_edits()
    }

    fn reset_tabs(&mut self) {
        self.options = OptionsTab::default();
        self.keymap = KeymapTab::default();
        self.dual = DualTab::default();
        self.custom_macros = MacroTab::new(MacroKind::Custom);
        self.quick_macros = MacroTab::new(MacroKind::Quick);
    }

    fn select(&mut self, path: String) {
        if self.selected.as_ref() != Some(&path) {
            self.loaded = None;
            self.reset_tabs();
        }
        self.selected = Some(path.clone());
        self.worker.submit(Job::Load { path });
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Devices { rows, bootloaders } => {
                self.devices = rows;
                self.bootloaders = bootloaders;
                let still_there = self
                    .selected
                    .as_ref()
                    .is_some_and(|path| self.devices.iter().any(|row| &row.path == path));
                if still_there {
                    let path = self.selected.clone().expect("위에서 있는 것을 확인했다");
                    self.worker.submit(Job::Load { path });
                } else if self.selected.is_some() && self.has_edits() {
                    // 올리다가 멈춰 키보드가 부트로더 상태로 남았을 때도 여기로 온다.
                    // 고치던 내용을 지켜야 되돌린 뒤에 다시 올릴 수 있다.
                    self.say(
                        tr!(
                            "고른 키보드가 보이지 않습니다. 고치던 내용은 그대로 두었습니다.",
                            "The selected keyboard is gone. Your unsent edits are kept.",
                            "選んだキーボードが見つかりません。編集中の内容はそのまま残しました。"
                        ),
                        true,
                    );
                } else if let Some(first) = self.devices.first() {
                    self.select(first.path.clone());
                } else {
                    self.selected = None;
                    self.loaded = None;
                }
            }
            Event::Loaded(loaded) => {
                if self.selected.as_ref() == Some(&loaded.path) {
                    self.options.set_info(&loaded.info);
                    let macro_layout = CustomLayout::for_firmware(loaded.info.version);
                    self.keymap.set_more_macros(macro_layout == custom_layout::V2);
                    self.keymap.set_device(loaded.layout, loaded.keymap.clone());
                    self.dual.set_device(loaded.layout, loaded.dual_action.clone());
                    self.custom_macros.set_custom_layout(macro_layout);
                    self.custom_macros.set_device(loaded.layout, loaded.custom_macros.clone());
                    self.custom_macros.set_new_format(loaded.info.has_custom_macro_chain());
                    self.quick_macros.set_new_format(loaded.info.has_quick_macro_v2());
                    self.quick_macros.set_quick_layout(QuickLayout::for_firmware(loaded.info.version));
                    self.quick_macros.set_device(loaded.layout, Some(loaded.quick_macros.clone()));
                    self.loaded = Some(loaded);
                }
            }
            Event::InfoChanged { path, info } => {
                if let Some(loaded) = self.loaded.as_mut().filter(|loaded| loaded.path == path) {
                    self.options.set_info(&info);
                    loaded.info = info;
                }
            }
            Event::Progress(text) => self.progress = Some(text),
            Event::Finished { job, is_refresh, result } => {
                self.progress = None;
                match result {
                    Ok(text) => self.say(format!("{job}: {text}"), false),
                    Err(text) => {
                        self.say(tr!("{job} 실패: {text}", "{job} failed: {text}", "{job} 失敗: {text}"), true);
                        // 실패한 뒤에는 화면의 값이 키보드와 다를 수 있다. 읽은 값으로 되돌린다.
                        if let Some(loaded) = &self.loaded {
                            self.options.set_info(&loaded.info);
                        }
                        // 키보드가 사라졌거나 부트로더 상태로 남았는지 다시 본다.
                        if !is_refresh {
                            self.worker.submit(Job::Refresh);
                        }
                    }
                }
            }
        }
    }

    /// 개발용. 화면을 찍기 전에 내용을 고친 것처럼 만든다. (`screenshot` 모듈 참고)
    fn run_demo(&mut self) {
        if self.worker.is_busy() {
            return;
        }
        let (Some(plan), Some(loaded)) = (&mut self.screenshot, &self.loaded) else {
            return;
        };
        let Some(demo) = plan.take_demo() else {
            return;
        };
        let path = loaded.path.clone();
        let job = match demo.what {
            Demo::Keymap { layer, cell, key } => {
                self.keymap.demo_edit(layer, cell, key, demo.confirm);
                Job::UploadFlash { path, region: Region::Keymap, data: self.keymap.edited().to_vec() }
            }
            Demo::Dual { pair, compound, alone } => {
                self.dual.demo_edit(pair, compound, alone);
                self.dual.upload_job(&path)
            }
            Demo::QuickFile { slot, path: file } => {
                self.quick_macros.demo_load(slot, &file);
                self.quick_macros.demo_select_rows();
                return;
            }
            Demo::Rename { text } => {
                self.open_rename();
                if let Some(dialog) = &mut self.rename {
                    dialog.set_text(&text);
                }
                return;
            }
            Demo::Macro { slot, text } => {
                let tab = if self.tab == Tab::QuickMacro { &mut self.quick_macros } else { &mut self.custom_macros };
                tab.demo_text(slot, &text);
                tab.demo_chain();
                tab.demo_select_rows();
                tab.upload_job(&path)
            }
        };
        // `BM_GUI_DEMO_UPLOAD_ALL` 이면 올리지 않고 "모두 올리기" 확인 창을 띄운다. (`screenshot` 모듈 참고)
        if let Some(also_dual) = crate::screenshot::demo_upload_all() {
            if let Some((pair, compound, alone)) = also_dual {
                self.dual.demo_edit(pair, compound, alone);
            }
            self.confirming_upload_all = true;
            return;
        }
        if demo.upload {
            self.worker.submit(job);
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let busy = self.worker.is_busy();
        ui.horizontal(|ui| {
            ui.label(tr!("키보드", "Keyboard", "キーボード"));
            let selected_row =
                self.selected.as_ref().and_then(|path| self.devices.iter().find(|row| &row.path == path));
            let current = selected_row
                .map(|row| self.row_label(row))
                .unwrap_or_else(|| tr!("연결된 키보드가 없습니다", "No keyboard connected", "キーボードが接続されていません"));
            let can_rename = selected_row.is_some_and(|row| row.key.is_some());
            let current_firmware = selected_row.map(|row| row.firmware.clone());
            let labels: Vec<String> = self.devices.iter().map(|row| self.row_label(row)).collect();
            let mut picked = None;
            let mut rename_clicked = false;
            // 창이 좁으면 키보드 목록을 줄여 오른쪽 끝의 언어 고르기까지 한 줄에 들어가게 한다.
            // 나머지 위젯이 차지하는 폭은 약 830 이다(900 폭 창에서 한국어·영어로 재어 맞춤).
            let combo_width = (ui.available_width() - 830.0).clamp(70.0, 250.0);
            ui.add_enabled_ui(!busy, |ui| {
                // ComboBox 의 width 는 최소 폭이라, 그 폭의 칸 안에 두어야 긴 이름이 잘린다.
                let height = ui.spacing().interact_size.y;
                let combo = ui
                    .allocate_ui_with_layout(
                        egui::vec2(combo_width, height),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            egui::ComboBox::from_id_salt("device").selected_text(current).width(combo_width).truncate().show_ui(
                                ui,
                                |ui| {
                                    for (number, (row, label)) in self.devices.iter().zip(&labels).enumerate() {
                                        let is_selected = self.selected.as_ref() == Some(&row.path);
                                        let text = format!("{number}: {label}");
                                        let item = ui.selectable_label(is_selected, text).on_hover_text(&row.firmware);
                                        if item.clicked() && !is_selected {
                                            picked = Some(row.path.clone());
                                        }
                                    }
                                },
                            )
                        },
                    )
                    .inner;
                if let Some(firmware) = current_firmware {
                    combo.response.on_hover_text(firmware);
                }
                if ui.button(tr!("새로 고침", "Refresh", "再検索")).clicked() {
                    self.worker.submit(Job::Refresh);
                }
                rename_clicked = ui
                    .add_enabled(can_rename, egui::Button::new(tr!("이름 붙이기", "Rename", "名前を付ける")))
                    .on_hover_text(tr!(
                        "고른 키보드에 이 PC 에서 쓸 이름을 붙입니다.",
                        "Give the selected keyboard a name used on this PC.",
                        "選んだキーボードに、この PC で使う名前を付けます。"
                    ))
                    .clicked();
            });
            if rename_clicked {
                self.open_rename();
            }
            if let Some(path) = picked {
                if self.has_edits() {
                    self.pending_switch = Some(path);
                } else {
                    self.select(path);
                }
            }

            ui.separator();
            // 탭 이름은 일본어에서도 영어로 쓴다. 가타카나로 쓰면 길어져 위쪽 줄이 넘친다(사용자 요청).
            ui.selectable_value(&mut self.tab, Tab::Options, tr!("옵션", "Options", "Options"));
            ui.selectable_value(&mut self.tab, Tab::Keymap, tr!("키맵", "Keymap", "Keymap"));
            ui.selectable_value(&mut self.tab, Tab::DualAction, tr!("듀얼 액션", "Dual action", "Dual action"));
            ui.selectable_value(&mut self.tab, Tab::CustomMacro, tr!("커스텀 매크로", "Custom macro", "Custom macro"));
            ui.selectable_value(&mut self.tab, Tab::QuickMacro, tr!("퀵 매크로", "Quick macro", "Quick macro"));

            // 고친 탭을 한 번에 올린다. 키맵·듀얼 액션·커스텀 매크로는 키보드가 한 번만 재시작한다.
            ui.separator();
            let tabs = self.upload_all_lines().len();
            let has_error = self.custom_macros.has_error() || self.quick_macros.has_error();
            let upload_all = egui::Button::new(tr!(
                "모두 올리기 ({tabs})",
                "Upload all ({tabs})",
                "すべて書き込む ({tabs})"
            ));
            let response = ui.add_enabled(tabs > 0 && !has_error && !busy && self.loaded.is_some(), upload_all);
            let response = if has_error {
                response.on_disabled_hover_text(tr!(
                    "매크로 탭에 형식에 맞지 않는 내용이 있습니다. 고친 뒤 올리세요.",
                    "A macro tab has content that does not fit the format. Fix it first.",
                    "マクロのタブに形式に合わない内容があります。直してから書き込んでください。"
                ))
            } else {
                response.on_hover_text(tr!(
                    "고친 탭을 모두 한 번에 올립니다(괄호 안은 고친 탭의 수). 키맵·듀얼 액션·커스텀 매크로를 함께 쓰므로 키보드는 한 번만 다시 켜집니다.",
                    "Uploads every edited tab at once (the number is how many tabs are edited). Keymap, dual actions and custom macros are written together, so the keyboard restarts only once.",
                    "編集したタブをまとめて書き込みます(括弧内は編集したタブの数)。キーマップ・デュアルアクション・カスタムマクロを一緒に書くので、キーボードの再起動は 1 回だけです。"
                ))
            };
            if response.clicked() {
                self.confirming_upload_all = true;
            }

            if busy {
                ui.separator();
                ui.spinner();
                ui.label(self.progress.clone().unwrap_or_else(|| {
                    tr!("키보드와 통신하고 있습니다.", "Talking to the keyboard.", "キーボードと通信しています。")
                }));
            }

            // 오른쪽 끝에 언어 고르기. 목록에는 각 언어를 그 언어로 적는다.
            let mut chosen = None;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let current = i18n::lang();
                egui::ComboBox::from_id_salt("language").selected_text(current.native_name()).width(84.0).show_ui(ui, |ui| {
                    for lang in Lang::ALL {
                        if ui.selectable_label(lang == current, lang.native_name()).clicked() && lang != current {
                            chosen = Some(lang);
                        }
                    }
                });
            });
            if let Some(lang) = chosen {
                self.change_language(lang);
            }
        });

    }

    /// 아래쪽 소식 줄. 높이는 늘 같다: 부트로더 안내 한 줄과 소식 `STATUS_LINES` 줄의 자리를 처음부터 잡아 둔다.
    /// 소식이 늘거나 안내가 생겨도 위쪽 화면의 크기가 바뀌지 않는다.
    fn status_bar(&mut self, ui: &mut egui::Ui, busy: bool) {
        // 부트로더 안내. 키보드를 올리는 동안 잠깐 생겼다 사라지므로 자리를 늘 잡아 둔다.
        let mut leave = false;
        common::reserved(ui, self.bootloaders > 0, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr!(
                        "부트로더 상태로 남아 있는 키보드가 있습니다. 그 키보드로는 입력할 수 없습니다.",
                        "A keyboard is still in the bootloader. You cannot type with it.",
                        "ブートローダーのままのキーボードがあります。そのキーボードでは入力できません。"
                    ),
                );
                leave = ui
                    .add_enabled(!busy, egui::Button::new(tr!("펌웨어로 되돌리기", "Back to firmware", "ファームウェアに戻す")))
                    .clicked();
            });
        });
        if leave {
            self.worker.submit(Job::LeaveBootloader);
            self.worker.submit(Job::Refresh);
        }
        let row = ui.text_style_height(&egui::TextStyle::Body);
        let lines_height = row * STATUS_LINES as f32 + ui.spacing().item_spacing.y * (STATUS_LINES - 1) as f32;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_min_height(lines_height);
                if self.status.is_empty() {
                    ui.weak(tr!(
                        "키보드에 쓴 결과가 여기에 나옵니다.",
                        "Results of writing to the keyboard appear here.",
                        "キーボードへの書き込み結果がここに表示されます。"
                    ));
                }
                for line in &self.status {
                    if line.is_error {
                        ui.colored_label(ui.visuals().error_fg_color, &line.text);
                    } else {
                        ui.label(&line.text);
                    }
                }
            });
            // 오른쪽 아래 구석에 프로그램 버전을 작게 둔다.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.label(egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).small().weak());
            });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        for event in self.worker.poll() {
            self.handle(event);
        }
        self.run_demo();
        let busy = self.worker.is_busy();

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(4.0);
            self.status_bar(ui, busy);
            ui.add_space(4.0);
        });

        let mut jobs = Vec::new();
        let mut notes: Notes = Vec::new();
        egui::CentralPanel::default().show(ui, |ui| match &self.loaded {
            None if self.selected.is_none() => {
                ui.label(tr!(
                    "ps2avrGB 키보드를 연결하고 새로 고침을 누르세요.",
                    "Connect a ps2avrGB keyboard and press Refresh.",
                    "ps2avrGB キーボードを接続して「再検索」を押してください。"
                ));
            }
            None => {
                ui.label(tr!("키보드의 설정을 읽고 있습니다.", "Reading the keyboard settings.", "キーボードの設定を読み込んでいます。"));
            }
            Some(loaded) => match self.tab {
                Tab::Options => self.options.show(ui, loaded, busy, &mut jobs),
                Tab::Keymap => self.keymap.show(ui, loaded, busy, &mut jobs, &mut notes),
                Tab::DualAction => self.dual.show(ui, loaded, busy, &mut jobs, &mut notes),
                Tab::CustomMacro => self.custom_macros.show(ui, loaded, busy, &mut jobs, &mut notes),
                Tab::QuickMacro => self.quick_macros.show(ui, loaded, busy, &mut jobs, &mut notes),
            },
        });
        for job in jobs {
            self.worker.submit(job);
        }
        // 커스텀 매크로를 새 배치(2.1.0)로 바꾸며 자리가 바뀐 매크로 키를 키맵에도 적용한다.
        let moved: Vec<(u8, u8)> = [self.custom_macros.take_key_moves(), self.quick_macros.take_key_moves()]
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        if !moved.is_empty() {
            let cells = self.keymap.remap_macro_keys(&moved);
            notes.push((
                tr!(
                    "키맵에서 매크로 키 {cells}칸을 새 자리에 맞게 바꿨습니다. 키보드에는 아직 쓰지 않았습니다.",
                    "Changed {cells} macro key(s) in the keymap to match the new slots. Nothing has been written yet.",
                    "キーマップのマクロキー {cells} 個を新しいスロットに合わせて変えました。まだ書き込んでいません。"
                ),
                false,
            ));
        }
        for (text, is_error) in notes {
            self.say(text, is_error);
        }

        if let Some(path) = self.pending_switch.clone() {
            let lines = [tr!(
                "아직 키보드에 올리지 않은 내용이 있습니다. 바꾸면 그 내용은 사라집니다.",
                "Some edits have not been sent to the keyboard. Switching will discard them.",
                "まだキーボードに書き込んでいない内容があります。切り替えるとその内容は失われます。"
            )];
            let title = tr!("다른 키보드로 바꿀까요?", "Switch to another keyboard?", "別のキーボードに切り替えますか?");
            let accept = tr!("버리고 바꾸기", "Discard and switch", "破棄して切り替える");
            match common::confirm(ui, "confirm-switch", &title, &lines, &accept) {
                Some(true) => {
                    self.pending_switch = None;
                    self.select(path);
                }
                Some(false) => self.pending_switch = None,
                None => {}
            }
        }

        if self.confirming_upload_all {
            let mut lines = self.upload_all_lines();
            let restarts = self.keymap.changed_cells() > 0
                || self.dual.changed_pairs() > 0
                || !self.custom_macros.changed_slots().is_empty();
            if restarts {
                lines.push(common::flash_warning());
                lines.push(tr!(
                    "키맵·듀얼 액션·커스텀 매크로는 한 번에 쓰므로 키보드는 한 번만 다시 켜집니다. 퀵 매크로는 그 뒤에 씁니다.",
                    "Keymap, dual actions and custom macros are written together, so the keyboard restarts only once. Quick macros are written after that.",
                    "キーマップ・デュアルアクション・カスタムマクロは一緒に書くので、キーボードの再起動は 1 回だけです。クイックマクロはその後に書きます。"
                ));
            } else {
                lines.push(tr!(
                    "퀵 매크로만 씁니다. 키보드가 꺼지지는 않습니다.",
                    "Only quick macros are written. The keyboard does not restart.",
                    "クイックマクロだけを書き込みます。キーボードは再起動しません。"
                ));
            }
            let title = tr!(
                "고친 탭을 모두 키보드에 올릴까요?",
                "Upload all edited tabs to the keyboard?",
                "編集したタブをすべてキーボードに書き込みますか?"
            );
            let accept = tr!("모두 올리기", "Upload all", "すべて書き込む");
            match common::confirm(ui, "confirm-upload-all", &title, &lines, &accept) {
                Some(true) => {
                    self.confirming_upload_all = false;
                    if let Some(path) = self.loaded.as_ref().map(|loaded| loaded.path.clone()) {
                        let job = self.upload_all_job(&path);
                        self.worker.submit(job);
                    }
                }
                Some(false) => self.confirming_upload_all = false,
                None => {}
            }
        }

        if let Some(dialog) = &mut self.rename {
            match dialog.show(ui, &mut self.settings, self.settings_error.as_deref()) {
                Outcome::Open => {}
                Outcome::Cancelled => self.rename = None,
                Outcome::Saved(name) => {
                    self.rename = None;
                    match name {
                        Some(name) => self.say(
                            tr!(
                                "키보드 이름을 \"{name}\" 로 붙였습니다.",
                                "Named the keyboard \"{name}\".",
                                "キーボードの名前を「{name}」にしました。"
                            ),
                            false,
                        ),
                        None => self.say(
                            tr!("키보드 이름을 지웠습니다.", "Removed the keyboard name.", "キーボードの名前を消しました。"),
                            false,
                        ),
                    }
                }
            }
        }

        let ready = self.loaded.is_some() && !busy;
        if let Some(plan) = &mut self.screenshot {
            plan.step(ui.ctx(), ready);
        }
    }
}
