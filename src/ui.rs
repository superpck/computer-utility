use crate::cleaner::{self, CleanMode};
use crate::models::{CleanResult, DuplicateGroup, JunkItem, SystemMetrics};
use crate::monitor::Monitor;
use crate::scanner::{self, ScanContext};
use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, RichText};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Monitor,
    Junk,
    Large,
    Duplicates,
}

enum Message {
    Metrics(SystemMetrics),
    Items(Tab, Result<(Vec<JunkItem>, Vec<String>), String>),
    Duplicates(Result<(Vec<DuplicateGroup>, Vec<String>), String>),
    Cleaned(CleanResult),
}

pub struct UtilityApp {
    tab: Tab,
    dark: bool,
    metrics: SystemMetrics,
    junk: Vec<JunkItem>,
    large: Vec<JunkItem>,
    duplicates: Vec<DuplicateGroup>,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
    cancel: Arc<AtomicBool>,
    visited: Arc<AtomicUsize>,
    busy: bool,
    scanning: bool,
    confirm: Option<(CleanMode, Vec<JunkItem>)>,
    notice: String,
}

impl UtilityApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let (tx, rx) = mpsc::channel();
        let metrics_tx = tx.clone();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let mut monitor = Monitor::new();
            loop {
                if metrics_tx
                    .send(Message::Metrics(monitor.refresh()))
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        Self {
            tab: Tab::Monitor,
            dark: true,
            metrics: SystemMetrics::default(),
            junk: Vec::new(),
            large: Vec::new(),
            duplicates: Vec::new(),
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            visited: Arc::new(AtomicUsize::new(0)),
            busy: false,
            scanning: false,
            confirm: None,
            notice: "Scans inspect your home folder. Review every selection before cleaning."
                .into(),
        }
    }

    fn scan(&mut self, ctx: &egui::Context) {
        self.busy = true;
        self.scanning = true;
        self.cancel = Arc::new(AtomicBool::new(false));
        self.visited.store(0, Ordering::Relaxed);
        self.notice = "Scanning… Results are not available until the scan completes.".into();
        let (tx, cancelled, visited, ctx, tab) = (
            self.tx.clone(),
            self.cancel.clone(),
            self.visited.clone(),
            ctx.clone(),
            self.tab,
        );
        std::thread::spawn(move || {
            let scan_ctx = ScanContext {
                cancelled: &cancelled,
                visited: &visited,
            };
            let message = match tab {
                Tab::Junk => Message::Items(tab, scanner::junk::scan(&scan_ctx)),
                Tab::Large => Message::Items(tab, scanner::large_files::scan(&scan_ctx)),
                Tab::Duplicates => Message::Duplicates(scanner::duplicates::scan(&scan_ctx)),
                Tab::Monitor => return,
            };
            let _ = tx.send(message);
            ctx.request_repaint();
        });
    }

    fn selected(&self) -> Vec<JunkItem> {
        match self.tab {
            Tab::Junk => self.junk.iter().filter(|i| i.selected).cloned().collect(),
            Tab::Large => self.large.iter().filter(|i| i.selected).cloned().collect(),
            Tab::Duplicates => self
                .duplicates
                .iter()
                .flat_map(|g| &g.files)
                .filter(|i| i.selected)
                .cloned()
                .collect(),
            Tab::Monitor => Vec::new(),
        }
    }

    fn start_clean(&mut self, mode: CleanMode, items: Vec<JunkItem>, ctx: &egui::Context) {
        self.busy = true;
        self.scanning = false;
        self.notice = "Cleaning selected items…".into();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = cleaner::clean(items, mode);
            let _ = tx.send(Message::Cleaned(result));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Metrics(metrics) => self.metrics = metrics,
                Message::Items(tab, result) => {
                    self.busy = false;
                    self.scanning = false;
                    if self.cancel.load(Ordering::Relaxed) {
                        self.notice = "Scan cancelled; previous results were retained.".into();
                        continue;
                    }
                    match result {
                        Ok((items, errors)) => {
                            self.notice = scan_notice(items.len(), &errors);
                            match tab {
                                Tab::Junk => self.junk = items,
                                Tab::Large => self.large = items,
                                _ => {}
                            }
                        }
                        Err(error) => self.notice = format!("Scan failed: {error}"),
                    }
                }
                Message::Duplicates(result) => {
                    self.busy = false;
                    self.scanning = false;
                    if self.cancel.load(Ordering::Relaxed) {
                        self.notice = "Scan cancelled; previous results were retained.".into();
                        continue;
                    }
                    match result {
                        Ok((groups, errors)) => {
                            self.notice = scan_notice(groups.len(), &errors);
                            self.duplicates = groups;
                        }
                        Err(error) => self.notice = format!("Scan failed: {error}"),
                    }
                }
                Message::Cleaned(result) => {
                    self.busy = false;
                    if !result.removed.is_empty() {
                        self.junk.clear();
                        self.large.clear();
                        self.duplicates.clear();
                    }
                    self.notice = format!(
                        "Removed {} item(s). Scan again to refresh results. {}",
                        result.removed.len(),
                        errors_text(&result.errors)
                    );
                }
            }
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("◈  pk-computer-utility").size(23.0).strong());
            ui.label(
                RichText::new(&self.metrics.os)
                    .small()
                    .color(Color32::LIGHT_BLUE),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(if self.dark { "☀ Light" } else { "☾ Dark" })
                    .clicked()
                {
                    self.dark = !self.dark;
                    ui.ctx().set_visuals(if self.dark {
                        egui::Visuals::dark()
                    } else {
                        egui::Visuals::light()
                    });
                }
            });
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (Tab::Monitor, "System Monitor"),
                (Tab::Junk, "Junk & Dev Cleaner"),
                (Tab::Large, "Large Files"),
                (Tab::Duplicates, "Duplicate Finder"),
            ] {
                ui.selectable_value(&mut self.tab, tab, label);
            }
        });
        ui.separator();
    }

    fn monitor(&self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("System overview");
            ui.label("Live metrics · updated every 2 seconds");
            ui.label(format!("Host: {}", self.metrics.host));
            ui.add_space(10.0);
            ui.columns(2, |cols| {
                metric_card(
                    &mut cols[0],
                    "CPU",
                    &format!("{:.1}%", self.metrics.cpu),
                    self.metrics.cpu / 100.0,
                    &format!("{} logical cores", self.metrics.cores.len()),
                );
                metric_card(
                    &mut cols[1],
                    "Memory",
                    &format!(
                        "{} / {}",
                        bytes(self.metrics.memory_used),
                        bytes(self.metrics.memory_total)
                    ),
                    ratio(self.metrics.memory_used, self.metrics.memory_total),
                    "Physical memory",
                );
            });
            ui.columns(2, |cols| {
                metric_card(
                    &mut cols[0],
                    "Swap",
                    &format!(
                        "{} / {}",
                        bytes(self.metrics.swap_used),
                        bytes(self.metrics.swap_total)
                    ),
                    ratio(self.metrics.swap_used, self.metrics.swap_total),
                    "Virtual memory",
                );
                egui::Frame::group(cols[1].style())
                    .corner_radius(10)
                    .inner_margin(14.0)
                    .show(&mut cols[1], |ui| {
                        ui.strong("Thermal sensors");
                        if self.metrics.temperatures.is_empty() {
                            ui.label("Unavailable on this device or without permission");
                        }
                        for (name, temperature) in &self.metrics.temperatures {
                            ui.label(format!("{name}: {temperature:.1} °C"));
                        }
                    });
            });
            ui.add_space(12.0);
            ui.heading("Disk space");
            for disk in &self.metrics.disks {
                metric_card(
                    ui,
                    &format!("{}  ·  {}", disk.name, disk.mount.display()),
                    &format!("{} free of {}", bytes(disk.available), bytes(disk.total)),
                    ratio(disk.total.saturating_sub(disk.available), disk.total),
                    "Used space",
                );
            }
            ui.collapsing("Per-core CPU usage", |ui| {
                for (i, cpu) in self.metrics.cores.iter().enumerate() {
                    ui.add(egui::ProgressBar::new(*cpu / 100.0).text(format!(
                        "Core {}: {:.1}%",
                        i + 1,
                        cpu
                    )));
                }
            });
        });
    }

    fn scanner_ui(&mut self, ui: &mut egui::Ui) {
        let title = match self.tab {
            Tab::Junk => "Junk & Dev Cleaner",
            Tab::Large => "Large Files (>250 MB)",
            Tab::Duplicates => "Duplicate Finder",
            Tab::Monitor => return,
        };
        ui.heading(title);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.busy, egui::Button::new("Scan"))
                .clicked()
            {
                self.scan(ui.ctx());
            }
            if ui
                .add_enabled(
                    self.scanning && !self.cancel.load(Ordering::Relaxed),
                    egui::Button::new("Cancel"),
                )
                .clicked()
            {
                self.cancel.store(true, Ordering::Relaxed);
                self.notice = "Cancelling…".into();
            }
            if self.scanning {
                ui.spinner();
                ui.label(format!(
                    "{} entries inspected",
                    self.visited.load(Ordering::Relaxed)
                ));
            }
        });
        if self.scanning {
            ui.add(
                egui::ProgressBar::new(0.3)
                    .animate(true)
                    .text("Scanning · total work unknown"),
            );
        }
        ui.label(&self.notice);
        let selected = self.selected();
        ui.add_space(4.0);
        ui.strong(format!(
            "Selected: {} items · {}",
            selected.len(),
            bytes(selected.iter().map(|i| i.size).sum())
        ));
        ui.horizontal(|ui| {
            if self.tab == Tab::Duplicates && ui.add_enabled(!self.busy, egui::Button::new("Smart Select Duplicates")).clicked() {
                for group in &mut self.duplicates {
                    if group.files.iter().all(|f| f.modified.is_some()) {
                        group.files.sort_by_key(|f| f.modified);
                        for (index, file) in group.files.iter_mut().enumerate() { file.selected = index != 0; }
                    }
                }
                self.notice = "Kept the oldest in each group with known dates; review selections before cleaning.".into();
            }
            if ui.add_enabled(!self.busy && !selected.is_empty(), egui::Button::new("Move to Trash")).clicked() {
                self.confirm = Some((CleanMode::Trash, selected.clone()));
            }
            if ui.add_enabled(!self.busy && !selected.is_empty(), egui::Button::new("Delete Permanently")).clicked() {
                self.confirm = Some((CleanMode::Permanent, selected.clone()));
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::Junk => {
                    ui.label(format!(
                        "Total listed: {}",
                        bytes(self.junk.iter().map(|i| i.size).sum())
                    ));
                    for item in &mut self.junk {
                        item_row(ui, item);
                    }
                }
                Tab::Large => {
                    for item in &mut self.large {
                        item_row(ui, item);
                    }
                }
                Tab::Duplicates => {
                    for (index, group) in self.duplicates.iter_mut().enumerate() {
                        ui.group(|ui| {
                            ui.strong(format!(
                                "Group {} · {} each",
                                index + 1,
                                bytes(group.files[0].size)
                            ));
                            for item in &mut group.files {
                                item_row(ui, item);
                            }
                        });
                        ui.add_space(5.0);
                    }
                }
                Tab::Monitor => {}
            });
    }
}

impl eframe::App for UtilityApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 9.0);
            ui.add_enabled_ui(self.confirm.is_none(), |ui| {
                self.header(ui);
                if self.tab == Tab::Monitor {
                    self.monitor(ui);
                } else {
                    self.scanner_ui(ui);
                }
            });
        });
        if let Some((mode, selected)) = self.confirm.clone() {
            egui::Window::new("Confirm cleaning").collapsible(false).resizable(true).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
                ui.strong(if mode == CleanMode::Trash { "Move selected items to the system Trash?" } else { "Permanently delete selected items? This cannot be undone." });
                ui.label(format!("{} items · {}", selected.len(), bytes(selected.iter().map(|i| i.size).sum())));
                ui.label("Folders are removed recursively. Cache and workspace contents may still be in use; close apps and inspect paths first.");
                egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                    for item in &selected { ui.label(item.path.display().to_string()); }
                });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() { self.confirm = None; }
                    if ui.button(if mode == CleanMode::Trash { "Confirm Trash" } else { "Confirm permanent deletion" }).clicked() {
                        self.confirm = None;
                        self.start_clean(mode, selected.clone(), ctx);
                    }
                });
            });
        }
    }
}

fn scan_notice(count: usize, errors: &[String]) -> String {
    format!("Scan complete: {count} result(s). {}", errors_text(errors))
}

fn errors_text(errors: &[String]) -> String {
    if errors.is_empty() {
        String::new()
    } else {
        format!("{} error(s): {}", errors.len(), errors.join(" | "))
    }
}

fn bytes(n: u64) -> String {
    let mut value = n as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB"] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    format!("{value:.1} {unit}")
}

fn ratio(used: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}

fn metric_card(ui: &mut egui::Ui, title: &str, value: &str, fraction: f32, subtitle: &str) {
    egui::Frame::group(ui.style())
        .corner_radius(10)
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 2.0).max(0.0));
            ui.label(RichText::new(title).strong());
            ui.label(RichText::new(value).size(22.0).strong());
            let color = if fraction >= 0.9 {
                Color32::from_rgb(225, 85, 85)
            } else if fraction >= 0.7 {
                Color32::from_rgb(225, 170, 65)
            } else {
                Color32::from_rgb(65, 175, 145)
            };
            ui.add(egui::ProgressBar::new(fraction.clamp(0.0, 1.0)).fill(color));
            ui.label(RichText::new(subtitle).small().weak());
        });
}

fn item_row(ui: &mut egui::Ui, item: &mut JunkItem) {
    let date = item
        .modified
        .map(|time: SystemTime| {
            DateTime::<Local>::from(time)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "Unknown".into());
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut item.selected, "");
        ui.label(RichText::new(&item.category).color(Color32::LIGHT_BLUE));
        ui.label(item.path.display().to_string())
            .on_hover_text(item.path.display().to_string());
        ui.label(format!("{} · {date}", bytes(item.size)));
    });
    ui.separator();
}
