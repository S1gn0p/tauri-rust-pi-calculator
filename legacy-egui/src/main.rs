//! Pi Fluent Calculator — a WinUI 3 / Fluent Design style π calculator in Rust.
//!
//! All visual controls (the NavigationView pane and its buttons, primary
//! buttons, slider, editable memory value, toggle switch, progress ring) are
//! drawn by hand; on Windows the window additionally uses Mica, rounded window
//! corners and the system dark/light title bar via DWM.

mod memory;
mod pi;
mod theme;

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Id, RichText, Sense, Stroke, StrokeKind, Vec2};

use memory::{bytes_to_mb, default_limit_bytes, format_bytes, mb_to_bytes};
use pi::{MemoryPolicy, SaveReason, WorkerCommand, WorkerEvent};
use theme::{
    draw_nav_item, draw_pane_toggle, draw_progress_ring, fluent_button, fluent_card,
    fluent_slider, fluent_text_box, fluent_toggle_switch, pos2, ButtonVariant, FluentPalette,
};

const WINDOW_TITLE: &str = "π 计算器";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Compute,
    Memory,
}

struct PiApp {
    page: Page,
    pane_expanded: bool,

    // Memory settings shared live with the computation worker.
    policy: Arc<Mutex<MemoryPolicy>>,
    limit_mb: u64,
    slider_max_mb: u64,
    limit_text: String,
    limit_text_valid: bool,
    unlimited: bool,

    // Worker state.
    computing: bool,
    paused: bool,
    clearing: bool,
    cmd_tx: Option<Sender<WorkerCommand>>,
    rx: Option<Receiver<WorkerEvent>>,
    digits_count: usize,
    estimated_bytes: u64,
    elapsed: Duration,
    prefix: String,
    tail: String,
    status: String,
    last_saved: Option<String>,
    error: Option<String>,
    pending_close: bool,
    applied_dark: Option<bool>,
    backdrop_attempts: u32,
}

impl PiApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new_from_ctx(&cc.egui_ctx)
    }

    fn new_from_ctx(egui_ctx: &egui::Context) -> Self {
        // Use Segoe UI on Windows for Latin/digits; egui's system font provider
        // automatically supplies Microsoft YaHei / DengXian for Chinese glyphs.
        #[cfg(target_os = "windows")]
        for path in [
            r"C:\Windows\Fonts\SegUIVar.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                egui_ctx.add_font(egui::FontInsert::new(
                    "Fluent Segoe UI",
                    egui::FontData::from_owned(bytes),
                    vec![egui::InsertFontFamily {
                        family: egui::FontFamily::Proportional,
                        priority: egui::FontPriority::Highest,
                    }],
                ));
                break;
            }
        }

        egui_ctx.set_theme(egui::ThemePreference::System);

        let detected = memory::system_memory();
        let default_limit = default_limit_bytes();
        let slider_max_mb = detected
            .map(|m| bytes_to_mb(m.total_bytes).max(1024))
            .unwrap_or(4096);
        let limit_mb = bytes_to_mb(default_limit).clamp(1, slider_max_mb);
        let policy = Arc::new(Mutex::new(MemoryPolicy::Limited {
            limit_bytes: mb_to_bytes(limit_mb),
        }));

        Self {
            page: Page::Compute,
            pane_expanded: true,
            policy,
            limit_mb,
            slider_max_mb,
            limit_text: limit_mb.to_string(),
            limit_text_valid: true,
            unlimited: false,
            computing: false,
            paused: false,
            clearing: false,
            cmd_tx: None,
            rx: None,
            digits_count: 0,
            estimated_bytes: 0,
            elapsed: Duration::ZERO,
            prefix: String::new(),
            tail: String::new(),
            status: "就绪，点击「开始计算」生成 π 的小数位".into(),
            last_saved: None,
            error: None,
            pending_close: false,
            applied_dark: None,
            backdrop_attempts: 0,
        }
    }

    fn sync_policy(&mut self) {
        let policy = if self.unlimited {
            MemoryPolicy::Unlimited
        } else {
            MemoryPolicy::Limited {
                limit_bytes: mb_to_bytes(self.limit_mb),
            }
        };
        if let Ok(mut guard) = self.policy.lock() {
            *guard = policy;
        }
    }

    fn validate_limit_text(&mut self) {
        match self.limit_text.trim().parse::<u64>() {
            Ok(v) if (1..=self.slider_max_mb).contains(&v) => {
                self.limit_mb = v;
                self.limit_text_valid = true;
                self.sync_policy();
            }
            _ => self.limit_text_valid = false,
        }
    }

    fn commit_limit_text(&mut self) {
        self.validate_limit_text();
        if !self.limit_text_valid {
            self.limit_text = self.limit_mb.to_string();
            self.limit_text_valid = true;
        }
    }

    fn start_computing(&mut self) {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        self.sync_policy();
        pi::start_worker(self.policy.clone(), cmd_rx, tx);
        self.cmd_tx = Some(cmd_tx);
        self.rx = Some(rx);
        self.computing = true;
        self.paused = false;
        self.clearing = false;
        self.digits_count = 0;
        self.estimated_bytes = 0;
        self.elapsed = Duration::ZERO;
        self.prefix.clear();
        self.tail.clear();
        self.error = None;
        self.status = "正在计算 π …".into();
    }

    /// Pauses without clearing any progress, or resumes a paused worker.
    fn pause_or_resume(&mut self) {
        if self.paused {
            if let Some(cmd_tx) = &self.cmd_tx {
                let _ = cmd_tx.send(WorkerCommand::Resume);
            }
            self.paused = false;
            self.status = "继续计算 π …".into();
        } else {
            if let Some(cmd_tx) = &self.cmd_tx {
                let _ = cmd_tx.send(WorkerCommand::Pause);
            }
            self.paused = true;
            self.status = "正在暂停计算 …".into();
        }
    }

    /// Saves and discards the current computation, freeing all BigInt memory
    /// and stopping the worker thread.
    fn clear_all(&mut self) {
        if let Some(cmd_tx) = &self.cmd_tx {
            if cmd_tx.send(WorkerCommand::Clear).is_ok() {
                self.clearing = true;
                self.status = "正在清0并释放内存 …".into();
                return;
            }
        }
        self.reset_computation();
    }

    fn reset_computation(&mut self) {
        self.computing = false;
        self.paused = false;
        self.clearing = false;
        self.cmd_tx = None;
        self.rx = None;
        self.digits_count = 0;
        self.estimated_bytes = 0;
        self.elapsed = Duration::ZERO;
        self.prefix.clear();
        self.tail.clear();
        self.error = None;
        self.status = "已清0，内存已释放，计算已停止".into();
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(WorkerEvent::Progress {
                    digits,
                    prefix,
                    tail,
                    estimated_bytes,
                    elapsed,
                }) => {
                    // Progress messages already in flight when Pause was clicked
                    // are ignored; the Paused event carries the exact final state.
                    if self.paused || self.clearing {
                        continue;
                    }
                    self.digits_count = digits;
                    self.tail = tail;
                    self.estimated_bytes = estimated_bytes;
                    self.elapsed = elapsed;
                    if self.prefix.len() < 100 {
                        self.prefix = prefix;
                    }
                }
                Ok(WorkerEvent::Paused {
                    digits,
                    estimated_bytes,
                    elapsed,
                }) => {
                    self.digits_count = digits;
                    self.estimated_bytes = estimated_bytes;
                    self.elapsed = elapsed;
                    self.paused = true;
                    self.status = "已暂停计算，当前结果已保留".into();
                }
                Ok(WorkerEvent::Saved { path, digits, reason }) => {
                    self.digits_count = digits.max(self.digits_count);
                    self.status = reason.message().into();
                    self.last_saved = Some(path.display().to_string());
                    if reason == SaveReason::Checkpoint {
                        // An automatic checkpoint in unlimited mode; computation continues.
                        continue;
                    }
                    if self.clearing {
                        continue;
                    }
                    self.computing = false;
                    self.paused = false;
                    self.cmd_tx = None;
                    self.rx = None;
                    if self.pending_close {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    break;
                }
                Ok(WorkerEvent::Cleared { path, error }) => {
                    self.reset_computation();
                    let saved_now = path.is_some();
                    if let Some(path) = path {
                        self.last_saved = Some(path.display().to_string());
                    }
                    if let Some(msg) = error {
                        self.error = Some(msg.clone());
                        self.status = msg;
                    } else if saved_now {
                        self.status = "已保存当前结果并清0，内存已释放".into();
                    }
                    if self.pending_close {
                        self.pending_close = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    break;
                }
                Ok(WorkerEvent::Error(msg)) => {
                    self.error = Some(msg.clone());
                    self.status = msg;
                    if self.clearing {
                        continue;
                    }
                    self.computing = false;
                    self.paused = false;
                    self.cmd_tx = None;
                    self.rx = None;
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.computing = false;
                    self.paused = false;
                    self.clearing = false;
                    self.cmd_tx = None;
                    self.rx = None;
                    if self.pending_close {
                        self.pending_close = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    break;
                }
            }
        }
        if self.computing || self.clearing {
            ctx.request_repaint();
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let dark = ctx.theme() == egui::Theme::Dark;
        if self.applied_dark != Some(dark) && self.backdrop_attempts < 120 {
            self.backdrop_attempts += 1;
            if apply_winui_backdrop(dark) {
                self.applied_dark = Some(dark);
            }
        }
        let palette = FluentPalette::from_dark(dark);

        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, palette.mica);

        let pane_w = if self.pane_expanded { 240.0 } else { 68.0 };
        let full = ui.max_rect();
        let pane_rect = egui::Rect::from_min_max(full.left_top(), pos2(pane_w, full.bottom()));
        let content_rect = egui::Rect::from_min_max(pos2(pane_w, 0.0), full.right_bottom());

        self.draw_pane(ui, pane_rect, &palette);
        ui.painter().line_segment(
            [pos2(pane_w, 0.0), pos2(pane_w, full.bottom())],
            Stroke::new(1.0, palette.separator),
        );

        let mut content = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("content_area")
                .max_rect(content_rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        content.set_clip_rect(content_rect);
        content.add_space(26.0);
        match self.page {
            Page::Compute => self.draw_compute_page(&mut content, &palette, ctx),
            Page::Memory => self.draw_memory_page(&mut content, &palette),
        }
    }

    fn draw_pane(&mut self, ui: &mut egui::Ui, rect: egui::Rect, p: &FluentPalette) {
        ui.painter().rect_filled(rect, 0.0, p.pane);
        let mut pane = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("nav_pane")
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::LEFT)),
        );
        pane.set_clip_rect(rect);
        pane.add_space(16.0);
        pane.horizontal(|ui| {
            ui.add_space(10.0);
            let toggle_rect =
                egui::Rect::from_min_size(ui.cursor().min, Vec2::new(40.0, 40.0));
            if draw_pane_toggle(ui, toggle_rect, self.pane_expanded, p) {
                self.pane_expanded = !self.pane_expanded;
            }
            if self.pane_expanded {
                ui.add_space(12.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("π 计算器")
                            .font(p.font(16.0))
                            .color(p.text_primary),
                    )
                    .selectable(false),
                );
            }
        });

        pane.add_space(28.0);
        let item_w = rect.width() - 16.0;
        for (page, icon, label) in [
            (Page::Compute, "π", "计算界面"),
            (Page::Memory, "chip", "内存设置"),
        ] {
            pane.add_space(4.0);
            let item_rect = egui::Rect::from_min_size(
                pane.cursor().min + Vec2::new(8.0, 0.0),
                Vec2::new(item_w, 44.0),
            );
            if draw_nav_item(
                &mut pane,
                item_rect,
                icon,
                label,
                self.page == page,
                self.pane_expanded,
                p,
            ) {
                self.page = page;
            }
        }

        // Footer caption pinned near the bottom of the pane.
        if self.pane_expanded {
            let footer_y = rect.bottom() - 56.0;
            pane.painter().text(
                pos2(rect.left() + 18.0, footer_y),
                egui::Align2::LEFT_TOP,
                "Fluent Design · WinUI 3",
                p.font(11.5),
                p.text_disabled,
            );
            let summary = if self.unlimited {
                "内存上限：无上限".to_string()
            } else {
                format!("内存上限：{}", format_bytes(mb_to_bytes(self.limit_mb)))
            };
            pane.painter().text(
                pos2(rect.left() + 18.0, footer_y + 20.0),
                egui::Align2::LEFT_TOP,
                summary,
                p.font(11.5),
                p.text_secondary,
            );
        }
    }

    fn draw_compute_page(&mut self, ui: &mut egui::Ui, p: &FluentPalette, ctx: &egui::Context) {
        ui.add_space(2.0);
        page_header(
            ui,
            "圆周率计算",
            "逐位计算 π；「暂停计算」保留当前进度，「清0」保存并释放内存；达到内存上限时自动保存到程序所在文件夹",
            p,
        );
        ui.add_space(20.0);

        let status_text = self.status.clone();
        let computing = self.computing;
        let paused = self.paused;
        let clearing = self.clearing;
        let digits = self.digits_count;
        let bytes = self.estimated_bytes;
        let elapsed = self.elapsed;
        let policy_summary = if self.unlimited {
            "内存模式：无上限（系统可用内存不足时自动保存）".to_string()
        } else {
            format!(
                "内存模式：自定义上限 {}（{} MB）",
                format_bytes(mb_to_bytes(self.limit_mb)),
                self.limit_mb
            )
        };

        fluent_card(ui, "计算控制", 228.0, p, |ui| {
            ui.horizontal(|ui| {
                let (label, variant) = if paused {
                    ("继续计算", ButtonVariant::Accent)
                } else if computing {
                    ("暂停计算", ButtonVariant::Warning)
                } else {
                    ("开始计算", ButtonVariant::Accent)
                };
                if fluent_button(ui, label, 136.0, 38.0, !clearing, variant, p) {
                    if computing {
                        self.pause_or_resume();
                    } else {
                        self.start_computing();
                    }
                }
                ui.add_space(12.0);
                if fluent_button(
                    ui,
                    "清0",
                    88.0,
                    38.0,
                    !clearing && (computing || digits > 0),
                    ButtonVariant::Danger,
                    p,
                ) {
                    self.clear_all();
                }
                ui.add_space(16.0);
                if computing && !paused {
                    let center = pos2(ui.cursor().min.x + 11.0, ui.cursor().min.y + 11.0);
                    draw_progress_ring(ui, center, 10.0, ui.input(|i| i.time), p.accent);
                    ui.add_space(26.0);
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(&status_text)
                            .font(p.font(13.5))
                            .color(p.text_primary),
                    )
                    .selectable(false),
                );
            });
            ui.add_space(16.0);

            let gap = 12.0;
            let tile_w = (ui.available_width() - gap * 2.0) / 3.0;
            ui.horizontal(|ui| {
                metric_tile(ui, "已计算小数位", &digits.to_string(), tile_w, p);
                ui.add_space(gap);
                metric_tile(ui, "估算内存占用", &format_bytes(bytes), tile_w, p);
                ui.add_space(gap);
                metric_tile(ui, "已用时间", &format_duration(elapsed), tile_w, p);
            });
            ui.add_space(14.0);
            ui.add(
                egui::Label::new(
                    RichText::new(&policy_summary)
                        .font(p.font(12.5))
                        .color(p.text_secondary),
                )
                .selectable(false),
            );
        });

        ui.add_space(16.0);
        let preview_height = (ui.available_height() - 96.0).max(160.0);
        let preview_text = self.format_preview();
        let saved = self.last_saved.clone();
        let error = self.error.clone();
        fluent_card(ui, "π 数值预览", preview_height, p, |ui| {
            ui.horizontal(|ui| {
                let info = format!(
                    "共 {} 位小数 · {}",
                    digits,
                    if digits > 500 {
                        "显示前 100 位与最近 400 位"
                    } else {
                        "实时显示"
                    }
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(info).font(p.font(11.5)).color(p.text_disabled),
                    )
                    .selectable(false),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if fluent_button(
                        ui,
                        "复制预览",
                        84.0,
                        26.0,
                        true,
                        ButtonVariant::Subtle,
                        p,
                    ) {
                        ctx.copy_text(preview_text.replace('\n', ""));
                    }
                });
            });
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&preview_text)
                                .font(egui::FontId::monospace(13.5))
                                .color(p.text_primary),
                        )
                        .selectable(true),
                    );
                });
        });

        if let Some(path) = saved {
            ui.add_space(10.0);
            info_bar(ui, &format!("已保存文件：{path}"), p);
        }
        if let Some(err) = error {
            ui.add_space(8.0);
            info_bar(ui, &err, p);
        }
    }

    fn format_preview(&self) -> String {
        if self.digits_count == 0 {
            return "3.1415926535 …（点击「开始计算」）".to_string();
        }
        let raw = if self.digits_count <= 400 {
            format!("3.{}", self.tail)
        } else if self.prefix.len() >= 100 {
            format!("3.{} … {}", self.prefix, self.tail)
        } else {
            format!("3.{}", self.tail)
        };
        // Wrap every 100 characters for readability.
        let mut out = String::with_capacity(raw.len() + raw.len() / 100);
        for (i, ch) in raw.chars().enumerate() {
            if i > 0 && i % 100 == 0 {
                out.push('\n');
            }
            out.push(ch);
        }
        out
    }

    fn draw_memory_page(&mut self, ui: &mut egui::Ui, p: &FluentPalette) {
        ui.add_space(2.0);
        page_header(
            ui,
            "内存设置",
            "限制 π 计算过程允许占用的内存，超限时自动保存并停止，避免系统异常",
            p,
        );
        ui.add_space(20.0);

        let disabled = self.unlimited;
        let summary = format!(
            "当前自定义上限：{}（{} MB） · 默认值为本机物理内存的 80%",
            format_bytes(mb_to_bytes(self.limit_mb)),
            self.limit_mb
        );
        let range_text = format!(
            "拖动右侧滑块，或直接选中左侧数字用键盘修改 · 范围 1 ~ {} MB",
            self.slider_max_mb
        );
        let mut slider_changed = false;
        let mut edit_changed = false;
        let mut commit = false;

        fluent_card(ui, "自定义内存上限", 182.0, p, |ui| {
            ui.horizontal(|ui| {
                let font = p.font(14.0);
                let edit = fluent_text_box(
                    ui,
                    Id::unique("memory_limit_textbox"),
                    &mut self.limit_text,
                    112.0,
                    !disabled,
                    !self.limit_text_valid,
                    font,
                    p,
                );
                edit_changed = edit.changed();
                commit = edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if !edit.has_focus() && !self.limit_text_valid {
                    self.limit_text = self.limit_mb.to_string();
                    self.limit_text_valid = true;
                }
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("MB")
                            .font(p.font(14.0))
                            .color(if disabled { p.text_disabled } else { p.text_secondary }),
                    )
                    .selectable(false),
                );
                ui.add_space(18.0);
                slider_changed = fluent_slider(
                    ui,
                    &mut self.limit_mb,
                    1,
                    self.slider_max_mb,
                    !disabled,
                    p,
                );
            });
            ui.add_space(14.0);
            let text_color = if disabled { p.text_disabled } else { p.text_secondary };
            ui.add(
                egui::Label::new(
                    RichText::new(&range_text).font(p.font(12.0)).color(text_color),
                )
                .selectable(false),
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(&summary).font(p.font(12.5)).color(text_color),
                )
                .selectable(false),
            );
        });

        if edit_changed {
            self.validate_limit_text();
        }
        if commit {
            self.commit_limit_text();
        }
        if slider_changed {
            self.limit_text = self.limit_mb.to_string();
            self.limit_text_valid = true;
            self.sync_policy();
        }

        ui.add_space(16.0);

        let mut toggled = false;
        fluent_card(ui, "无上限模式", 140.0, p, |ui| {
            toggled = fluent_toggle_switch(
                ui,
                &mut self.unlimited,
                "无上限",
                "勾选后上方自定义内存设置将变灰；当物理内存即将耗尽时自动保存当前结果并停止计算",
                p,
            );
        });
        if toggled {
            self.sync_policy();
        }

        ui.add_space(16.0);
        let detection = match memory::system_memory() {
            Some(m) => format!(
                "已检测到本机物理内存：总 {} · 可用 {}；自定义上限默认为其 80%。",
                format_bytes(m.total_bytes),
                format_bytes(m.available_bytes)
            ),
            None => "未能检测本机物理内存，自定义上限已默认为 4 GB。".to_string(),
        };
        info_bar(ui, &detection, p);

        if let Some(path) = &self.last_saved {
            ui.add_space(10.0);
            info_bar(ui, &format!("最近保存：{path}"), p);
        }
    }
}

fn page_header(ui: &mut egui::Ui, title: &str, subtitle: &str, p: &FluentPalette) {
    ui.add(
        egui::Label::new(
            RichText::new(title)
                .font(p.font(26.0))
                .color(p.text_primary),
        )
        .selectable(false),
    );
    ui.add_space(4.0);
    ui.add(
        egui::Label::new(
            RichText::new(subtitle)
                .font(p.font(12.5))
                .color(p.text_secondary),
        )
        .selectable(false)
        .wrap(),
    );
}

fn metric_tile(ui: &mut egui::Ui, label: &str, value: &str, width: f32, p: &FluentPalette) {
    let rect = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(width, 66.0));
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, 6.0, p.control_fill_secondary);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("metric_tile", label))
            .max_rect(rect.shrink2(Vec2::new(14.0, 10.0)))
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    child.set_clip_rect(rect);
    child.add(
        egui::Label::new(
            RichText::new(label).font(p.font(11.5)).color(p.text_secondary),
        )
        .selectable(false),
    );
    child.add_space(4.0);
    child.add(
        egui::Label::new(
            RichText::new(value).font(p.font(19.0)).color(p.text_primary),
        )
        .selectable(false),
    );
}

fn info_bar(ui: &mut egui::Ui, text: &str, p: &FluentPalette) {
    let width = ui.available_width() - 52.0;
    let rect = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(width, 36.0));
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, 6.0, p.control_fill_secondary);
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, p.card_stroke),
        StrokeKind::Inside,
    );
    ui.painter().circle_filled(
        pos2(rect.left() + 16.0, rect.center().y),
        3.5,
        p.accent,
    );
    ui.painter().text(
        pos2(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        p.font(12.0),
        p.text_secondary,
    );
}

fn format_duration(d: Duration) -> String {
    let secs = d.as_secs();
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

/// Applies Windows 11 Mica backdrop, rounded corners and dark/light title bar.
#[cfg(target_os = "windows")]
fn apply_winui_backdrop(dark: bool) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWCP_ROUND: u32 = 2;
    const DWMSBT_MAINWINDOW: u32 = 2;

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut c_void,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }

    let title: Vec<u16> = std::ffi::OsStr::new(WINDOW_TITLE)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `title` is a NUL-terminated UTF-16 string; null class name means
    // match by title alone.
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if hwnd.is_null() {
        return false;
    }
    let dark_u32 = u32::from(dark);
    let corner = DWMWCP_ROUND;
    let backdrop = DWMSBT_MAINWINDOW;
    // SAFETY: each DWM attribute used here takes a pointer to a single u32.
    unsafe {
        let set = |attr, val: &u32| {
            DwmSetWindowAttribute(hwnd, attr, (val as *const u32).cast(), 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_u32);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, &corner);
        set(DWMWA_SYSTEMBACKDROP_TYPE, &backdrop);
    }
    true
}

#[cfg(not(target_os = "windows"))]
fn apply_winui_backdrop(_dark: bool) -> bool {
    true
}

impl PiApp {
    fn ui_impl(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.computing || self.clearing {
                if !self.clearing {
                    self.clear_all();
                }
                self.pending_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        self.poll_worker(&ctx);
        self.draw(ui, &ctx);
    }
}

impl eframe::App for PiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.ui_impl(ui);
    }
}

fn main() -> eframe::Result {
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([900.0, 620.0]),
        centered: true,
        ..Default::default()
    };
    #[cfg(target_os = "windows")]
    {
        options.viewport = options.viewport.with_transparent(true);
    }

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(PiApp::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, RawInput, Rect, ViewportId};

    fn frame(ctx: &egui::Context, app: &mut PiApp, events: Vec<Event>) {
        let mut raw = RawInput::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 740.0));
        raw.screen_rect = Some(rect);
        if let Some(vp) = raw.viewports.get_mut(&ViewportId::ROOT) {
            vp.inner_rect = Some(rect);
        }
        raw.events = events;
        ctx.run_ui(raw, |ui| app.ui_impl(ui))
            .drop_without_applying_deltas();
    }

    fn click(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ]
    }

    #[test]
    fn ui_pause_resume_and_clear_flow() {
        let ctx = egui::Context::default();
        let mut app = PiApp::new_from_ctx(&ctx);
        let primary = pos2(328.0, 161.0);
        let clear = pos2(452.0, 161.0);

        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, click(primary));
        assert!(app.computing, "start button did not begin computation: {}", app.status);

        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&ctx, &mut app, vec![]);
            if app.digits_count >= 32 {
                break;
            }
        }
        assert!(app.digits_count >= 32, "no progress reported: {}", app.status);
        assert!(
            app.format_preview().starts_with("3.14159"),
            "preview was: {:?}",
            &app.format_preview()[..app.format_preview().len().min(40)]
        );

        // Pausing must keep the computed result and not write a file.
        frame(&ctx, &mut app, click(primary));
        assert!(app.computing && app.paused, "pause failed: {}", app.status);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&ctx, &mut app, vec![]);
            if app.status.contains("已暂停") {
                break;
            }
        }
        assert!(app.status.contains("已暂停"), "pause not acknowledged: {}", app.status);
        let paused_digits = app.digits_count;
        let paused_bytes = app.estimated_bytes;
        let paused_preview = app.format_preview();
        assert!(paused_digits >= 32);
        assert!(app.last_saved.is_none(), "pause should not save/clear the result");
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&ctx, &mut app, vec![]);
            assert_eq!(app.digits_count, paused_digits, "computation continued while paused");
            assert_eq!(app.format_preview(), paused_preview, "preview changed while paused");
        }

        // Resuming continues from the preserved digits.
        frame(&ctx, &mut app, click(primary));
        assert!(!app.paused && app.computing, "resume failed: {}", app.status);
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&ctx, &mut app, vec![]);
            if app.digits_count > paused_digits + 32 {
                break;
            }
        }
        assert!(
            app.digits_count > paused_digits,
            "computation did not resume: {} -> {}",
            paused_digits,
            app.digits_count
        );
        assert!(app.estimated_bytes >= paused_bytes);

        // 清0 saves the result, frees the BigInt state and stops the worker.
        let before_clear_digits = app.digits_count;
        frame(&ctx, &mut app, click(clear));
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(10));
            frame(&ctx, &mut app, vec![]);
            if !app.computing && !app.clearing {
                break;
            }
        }
        assert!(!app.computing && !app.clearing, "clear did not stop computation");
        assert_eq!(app.digits_count, 0, "clear did not zero the digit counter");
        assert_eq!(app.estimated_bytes, 0, "clear did not release memory estimate");
        assert!(app.prefix.is_empty() && app.tail.is_empty());
        let path = app.last_saved.expect("no file was saved on clear");
        assert!(std::path::Path::new(&path).exists());
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.starts_with("3.14159265358979323846"));
        // The worker saves its exact latest state, which can be a few digits
        // ahead of the last UI progress report (reports arrive every 32 digits).
        assert!(content.len() >= before_clear_digits + 2);
        assert!(path.contains(&format!("{}digits", content.len() - 2)));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn memory_limit_auto_saves_when_reached() {
        let policy = Arc::new(Mutex::new(MemoryPolicy::Limited {
            limit_bytes: 256 * 1024,
        }));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        pi::start_worker(policy, cmd_rx, tx);
        let _cmd_tx = cmd_tx;
        let (saved, digits) = loop {
            match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
                WorkerEvent::Saved { path, digits, reason } => {
                    assert_eq!(reason, SaveReason::MemoryLimit);
                    assert!(digits > 100, "stopped too early: {digits} digits");
                    break (path, digits);
                }
                WorkerEvent::Progress { .. } => {}
                other => panic!("unexpected event: {other:?}"),
            }
        };
        let content = std::fs::read_to_string(&saved).unwrap();
        assert!(content.starts_with("3.14159265358979323846"));
        assert_eq!(content.len(), digits + 2);
        let _ = std::fs::remove_file(&saved);
    }

    #[test]
    fn ui_navigation_and_unlimited_toggle() {
        let ctx = egui::Context::default();
        let mut app = PiApp::new_from_ctx(&ctx);
        frame(&ctx, &mut app, vec![]);

        frame(&ctx, &mut app, click(pos2(120.0, 158.0)));
        assert_eq!(app.page, Page::Memory, "second nav item not selectable");

        // Keyboard-edit the memory value shown to the left of the slider.
        frame(&ctx, &mut app, click(pos2(316.0, 159.0)));
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            }],
        );
        frame(&ctx, &mut app, vec![Event::Text("2".into())]);
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
        );
        assert_eq!(
            app.limit_mb, 2,
            "keyboard edit did not change limit: {:?}",
            app.limit_text
        );

        frame(&ctx, &mut app, click(pos2(300.0, 354.0)));
        assert!(app.unlimited, "unlimited toggle did not activate");
        assert_eq!(*app.policy.lock().unwrap(), MemoryPolicy::Unlimited);
        // Rendering the disabled custom memory controls must not panic.
        frame(&ctx, &mut app, vec![]);
    }
}
