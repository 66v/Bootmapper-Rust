//! 창 전체. 위에 키보드 고르는 줄, 가운데에 탭, 아래에 진행 상황이 있다.

use eframe::egui;

use crate::keymap_tab::KeymapTab;
use crate::options_tab::OptionsTab;
use crate::screenshot::ScreenshotPlan;
use crate::worker::{DeviceRow, Event, Job, Loaded, Worker, REFRESH_NAME};

/// 아래쪽에 남겨 두는 소식의 수.
const STATUS_LINES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Options,
    Keymap,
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
    loaded: Option<Loaded>,
    /// 고친 키맵이 있는데 다른 키보드를 골랐을 때, 확인을 기다리는 키보드의 장치 경로.
    pending_switch: Option<String>,
    tab: Tab,
    /// 지금 하는 일의 진행 상황.
    progress: Option<String>,
    status: Vec<StatusLine>,
    options: OptionsTab,
    keymap: KeymapTab,
    screenshot: Option<ScreenshotPlan>,
}

impl App {
    pub fn new(creation: &eframe::CreationContext<'_>) -> Self {
        crate::fonts::install(&creation.egui_ctx);
        let mut worker = Worker::start(creation.egui_ctx.clone());
        worker.submit(Job::Refresh);

        let screenshot = ScreenshotPlan::from_environment();
        let tab = match screenshot.as_ref().map(|plan| plan.tab.as_str()) {
            Some("keymap") => Tab::Keymap,
            _ => Tab::Options,
        };
        App {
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
            screenshot,
        }
    }

    fn say(&mut self, text: impl Into<String>, is_error: bool) {
        self.status.push(StatusLine { text: text.into(), is_error });
        if self.status.len() > STATUS_LINES {
            self.status.remove(0);
        }
    }

    fn select(&mut self, path: String) {
        if self.selected.as_ref() != Some(&path) {
            self.loaded = None;
            self.options = OptionsTab::default();
            self.keymap = KeymapTab::default();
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
                } else if self.selected.is_some() && self.keymap.has_edits() {
                    // 올리다가 멈춰 키보드가 부트로더 상태로 남았을 때도 여기로 온다.
                    // 고치던 키맵을 지켜야 되돌린 뒤에 다시 올릴 수 있다.
                    self.say(
                        "고른 키보드가 보이지 않습니다. 고치던 키맵은 그대로 두었습니다.",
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
                    self.keymap.set_device(loaded.layout, loaded.keymap.clone());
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
            Event::Finished { job, result } => {
                self.progress = None;
                match result {
                    Ok(text) => self.say(format!("{job}: {text}"), false),
                    Err(text) => {
                        self.say(format!("{job} 실패: {text}"), true);
                        // 실패한 뒤에는 화면의 값이 키보드와 다를 수 있다. 읽은 값으로 되돌린다.
                        if let Some(loaded) = &self.loaded {
                            self.options.set_info(&loaded.info);
                        }
                        // 키보드가 사라졌거나 부트로더 상태로 남았는지 다시 본다.
                        if job != REFRESH_NAME {
                            self.worker.submit(Job::Refresh);
                        }
                    }
                }
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let busy = self.worker.is_busy();
        ui.horizontal(|ui| {
            ui.label("키보드");
            let current = self
                .selected
                .as_ref()
                .and_then(|path| self.devices.iter().find(|row| &row.path == path))
                .map(|row| row.label.clone())
                .unwrap_or_else(|| "연결된 키보드가 없습니다".to_string());
            let mut picked = None;
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("device").selected_text(current).width(240.0).show_ui(
                    ui,
                    |ui| {
                        for (number, row) in self.devices.iter().enumerate() {
                            let is_selected = self.selected.as_ref() == Some(&row.path);
                            let text = format!("{number}: {}", row.label);
                            if ui.selectable_label(is_selected, text).clicked() && !is_selected {
                                picked = Some(row.path.clone());
                            }
                        }
                    },
                );
                if ui.button("새로 고침").clicked() {
                    self.worker.submit(Job::Refresh);
                }
            });
            if let Some(path) = picked {
                if self.keymap.has_edits() {
                    self.pending_switch = Some(path);
                } else {
                    self.select(path);
                }
            }

            ui.separator();
            ui.selectable_value(&mut self.tab, Tab::Options, "옵션");
            ui.selectable_value(&mut self.tab, Tab::Keymap, "키맵");

            if busy {
                ui.separator();
                ui.spinner();
                ui.label(self.progress.clone().unwrap_or_else(|| "키보드와 통신하고 있습니다.".into()));
            }
        });

        if self.bootloaders > 0 {
            ui.horizontal(|ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "부트로더 상태로 남아 있는 키보드가 있습니다. 그 키보드로는 입력할 수 없습니다.",
                );
                if ui.add_enabled(!busy, egui::Button::new("펌웨어로 되돌리기")).clicked() {
                    self.worker.submit(Job::LeaveBootloader);
                    self.worker.submit(Job::Refresh);
                }
            });
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
        if self.status.is_empty() {
            ui.weak("키보드에 쓴 결과가 여기에 나옵니다.");
        }
        for line in &self.status {
            if line.is_error {
                ui.colored_label(ui.visuals().error_fg_color, &line.text);
            } else {
                ui.label(&line.text);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        for event in self.worker.poll() {
            self.handle(event);
        }
        // 개발용. 화면을 찍기 전에 키맵을 고친 것처럼 만든다.
        if !self.worker.is_busy() {
            if let (Some(plan), Some(loaded)) = (&mut self.screenshot, &self.loaded) {
                if let Some(demo) = plan.take_demo() {
                    self.keymap.demo_edit(demo.layer, demo.cell, demo.key, demo.confirm);
                    if demo.upload {
                        self.worker.submit(Job::UploadKeymap {
                            path: loaded.path.clone(),
                            keymap: self.keymap.edited().to_vec(),
                        });
                    }
                }
            }
        }
        let busy = self.worker.is_busy();

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(4.0);
            self.status_bar(ui);
            ui.add_space(4.0);
        });

        let mut jobs = Vec::new();
        let mut notes = Vec::new();
        egui::CentralPanel::default().show(ui, |ui| match &self.loaded {
            None if self.selected.is_none() => {
                ui.label("ps2avrGB 키보드를 연결하고 새로 고침을 누르세요.");
            }
            None => {
                ui.label("키보드의 설정을 읽고 있습니다.");
            }
            Some(loaded) => match self.tab {
                Tab::Options => self.options.show(ui, loaded, busy, &mut jobs),
                Tab::Keymap => self.keymap.show(ui, loaded, busy, &mut jobs, &mut notes),
            },
        });
        for job in jobs {
            self.worker.submit(job);
        }
        for (text, is_error) in notes {
            self.say(text, is_error);
        }

        if let Some(path) = self.pending_switch.clone() {
            let mut switch = false;
            let mut cancel = false;
            let modal = egui::Modal::new(egui::Id::unique("confirm-switch")).show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.heading("다른 키보드로 바꿀까요?");
                ui.add_space(6.0);
                ui.label("키맵 탭에 아직 키보드에 올리지 않은 내용이 있습니다. 바꾸면 그 내용은 사라집니다.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    switch = ui.button("버리고 바꾸기").clicked();
                    cancel = ui.button("취소").clicked();
                });
            });
            if switch {
                self.pending_switch = None;
                self.select(path);
            } else if cancel || modal.should_close() {
                self.pending_switch = None;
            }
        }

        let ready = self.loaded.is_some() && !busy;
        if let Some(plan) = &mut self.screenshot {
            plan.step(ui.ctx(), ready);
        }
    }
}
