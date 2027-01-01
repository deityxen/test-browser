#![windows_subsystem = "windows"]
use eframe::egui;
use std::{fs, io::Read, path::PathBuf};

#[derive(Default)]
struct Reader {
    archive: Option<zip::ZipArchive<fs::File>>,
    folder: Option<PathBuf>,
    pages: Vec<String>,
    page: usize,
    zoom: f32,
    texture: Option<egui::TextureHandle>,
    hide_bar: bool,
    error: String,
}

fn is_image(name: &str) -> bool {
    let n = name.to_lowercase();
    [".jpg", ".jpeg", ".png", ".webp"].iter().any(|e| n.ends_with(e))
}

// Pads numbers so that page 2 sorts before page 10.
fn sort_key(name: &str) -> String {
    let (mut out, mut num) = (String::new(), String::new());
    for c in name.to_lowercase().chars().chain(['\0']) {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            if !num.is_empty() {
                out += &format!("{num:0>12}");
                num.clear();
            }
            out.push(c);
        }
    }
    out
}

impl Reader {
    fn open_cbz(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new().add_filter("Comics", &["cbz", "zip"]).pick_file() else { return };
        match fs::File::open(path).map_err(|e| e.to_string())
            .and_then(|f| zip::ZipArchive::new(f).map_err(|e| e.to_string()))
        {
            Ok(a) => {
                let pages = a.file_names().filter(|n| is_image(n)).map(String::from).collect();
                self.archive = Some(a);
                self.folder = None;
                self.start(ctx, pages);
            }
            Err(e) => self.error = e,
        }
    }

    fn open_folder(&mut self, ctx: &egui::Context) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else { return };
        let pages = fs::read_dir(&dir).into_iter().flatten().flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| is_image(n))
            .collect();
        self.folder = Some(dir);
        self.archive = None;
        self.start(ctx, pages);
    }

    fn start(&mut self, ctx: &egui::Context, mut pages: Vec<String>) {
        pages.sort_by_key(|p| sort_key(p));
        self.pages = pages;
        self.zoom = 1.0;
        self.load(ctx, 0);
    }

    // Only the current page is kept in memory.
    fn load(&mut self, ctx: &egui::Context, page: usize) {
        self.texture = None;
        self.error.clear();
        self.page = page;
        let Some(name) = self.pages.get(page) else {
            self.error = "No images found".into();
            return;
        };
        let bytes = if let Some(a) = &mut self.archive {
            let mut buf = Vec::new();
            a.by_name(name).map_err(|e| e.to_string())
                .and_then(|mut f| f.read_to_end(&mut buf).map_err(|e| e.to_string()))
                .map(|_| buf)
        } else {
            fs::read(self.folder.clone().unwrap_or_default().join(name)).map_err(|e| e.to_string())
        };
        match bytes.and_then(|b| image::load_from_memory(&b).map_err(|e| e.to_string())) {
            Ok(mut img) => {
                let max = ctx.input(|i| i.max_texture_side) as u32;
                if img.width() > max || img.height() > max {
                    img = img.resize(max, max, image::imageops::FilterType::Triangle);
                }
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                self.texture = Some(ctx.load_texture("page", color, egui::TextureOptions::LINEAR));
            }
            Err(e) => self.error = e,
        }
    }
}

impl eframe::App for Reader {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.hide_bar {
            egui::TopBottomPanel::top("bar").show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 48.0;
                ui.spacing_mut().button_padding = egui::vec2(20.0, 12.0);
                ui.horizontal(|ui| {
                    if ui.button("Open CBZ").clicked() { self.open_cbz(ctx); }
                    if ui.button("Open folder").clicked() { self.open_folder(ctx); }
                    if ui.button("Fullscreen").clicked() {
                        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                    }
                    if !self.pages.is_empty() {
                        ui.label(format!("{} / {}", self.page + 1, self.pages.len()));
                    }
                });
            });
        }
        let mut turn: Option<usize> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            if !self.error.is_empty() { ui.label(&self.error); }
            let Some(tex) = &self.texture else { return };
            self.zoom = (self.zoom * ui.input(|i| i.zoom_delta())).clamp(1.0, 4.0);
            let width = ui.available_width();
            let size = tex.size_vec2() * (width * self.zoom / tex.size_vec2().x);
            // A new id per page makes each page start at the top.
            egui::ScrollArea::both().id_salt(self.page).show(ui, |ui| {
                let img = egui::Image::new(tex).fit_to_exact_size(size).sense(egui::Sense::click());
                let r = ui.add(img);
                if let (true, Some(p)) = (r.clicked(), r.interact_pointer_pos()) {
                    let x = (p.x - ui.clip_rect().left()) / ui.clip_rect().width();
                    // Manga reads right to left: tap the left side to go forward.
                    if x < 0.33 {
                        if self.page + 1 < self.pages.len() { turn = Some(self.page + 1); }
                    } else if x > 0.67 {
                        if self.page > 0 { turn = Some(self.page - 1); }
                    } else {
                        self.hide_bar = !self.hide_bar;
                    }
                }
            });
        });
        if let Some(p) = turn {
            self.load(ctx, p);
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    eframe::run_native("Manga Reader", Default::default(), Box::new(|_| Ok(Box::<Reader>::default())))
}
