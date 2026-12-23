//! The colours of the interface, dark or light. The sheet keeps its own.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{Color32, Context, Stroke, Theme};

pub struct Skin {
    pub text: Color32,
    pub faint: Color32,
    /// What is under the pointer, on a panel.
    pub lit: Color32,
    /// What cannot be used now.
    pub off: Color32,
    pub link: Color32,
    pub alert: Color32,
    /// Around fields, and between panels.
    pub edge: Color32,
    /// Between the rows of a list.
    pub line: Color32,
    /// The toolbar, from its top to its bottom, and the strip under it.
    pub top: Color32,
    pub bottom: Color32,
    pub strip: Color32,
    pub panel: Color32,
    pub menu: Color32,
    pub hover: Color32,
    /// The chosen row of a list.
    pub picked: Color32,
    /// A darker or lighter veil over a button of the toolbar.
    pub veil: fn(u8) -> Color32,
    pub field: Color32,
    pub button: Color32,
    /// The way of a slider, and its handle.
    pub groove: Color32,
    pub handle: Color32,
    pub held: Color32,
    /// Around a sheet that has a format.
    pub desk: Color32,

    /// The table that the rack and the arrangement lie on.
    pub table: Color32,
    pub tabs: Color32,
    pub head: Color32,
    pub key: Color32,
    pub tab: Color32,
    pub tab_hover: Color32,
    /// Words on the table.
    pub words: Color32,
    pub dim: Color32,
    pub rail: Color32,
    pub hole: Color32,
    /// The plate of a module.
    pub plate: Color32,
    pub lifted: Color32,
    /// The tracks.
    pub lane: Color32,
    pub chosen: Color32,
    /// The hand and the present moment.
    pub gold: Color32,
}

/// Behind what is chosen or pressed, whatever the theme. White reads on it.
pub const PRESSED: Color32 = Color32::from_rgb(104, 118, 136);
/// The small screens and the jacks are always dark.
pub const SCREEN: Color32 = Color32::from_rgb(30, 34, 36);

const fn gray(v: u8) -> Color32 {
    Color32::from_gray(v)
}

static DARK: Skin = Skin {
    text: gray(230),
    faint: gray(152),
    lit: Color32::WHITE,
    off: gray(104),
    link: Color32::from_rgb(160, 184, 214),
    alert: Color32::from_rgb(244, 128, 106),
    edge: Color32::from_rgb(96, 96, 101),
    line: Color32::from_rgb(68, 68, 72),
    top: Color32::from_rgb(68, 68, 72),
    bottom: Color32::from_rgb(54, 54, 58),
    strip: Color32::from_rgb(47, 47, 50),
    panel: Color32::from_rgb(52, 52, 56),
    menu: Color32::from_rgb(60, 60, 64),
    hover: Color32::from_rgb(78, 78, 83),
    picked: Color32::from_rgb(76, 86, 100),
    veil: Color32::from_white_alpha,
    field: Color32::from_rgb(36, 36, 39),
    button: Color32::from_rgb(78, 78, 83),
    groove: Color32::from_rgb(34, 34, 37),
    handle: gray(206),
    held: Color32::WHITE,
    desk: Color32::from_rgb(33, 33, 35),
    table: Color32::from_rgb(44, 44, 47),
    tabs: Color32::from_rgb(38, 38, 41),
    head: Color32::from_rgb(58, 58, 62),
    key: Color32::from_rgb(78, 78, 83),
    tab: Color32::from_rgb(60, 60, 64),
    tab_hover: Color32::from_rgb(82, 82, 87),
    words: gray(228),
    dim: Color32::from_rgb(146, 146, 151),
    rail: Color32::from_rgb(92, 92, 97),
    hole: Color32::from_rgb(40, 40, 43),
    plate: Color32::from_rgb(68, 68, 73),
    lifted: Color32::from_rgb(86, 86, 92),
    lane: Color32::from_rgb(52, 52, 56),
    chosen: Color32::from_rgb(63, 63, 68),
    gold: Color32::from_rgb(222, 170, 48),
};

static LIGHT: Skin = Skin {
    text: gray(24),
    faint: gray(112),
    lit: Color32::BLACK,
    off: gray(180),
    link: Color32::from_rgb(76, 92, 114),
    alert: Color32::from_rgb(170, 40, 30),
    edge: gray(145),
    line: gray(205),
    top: gray(238),
    bottom: gray(208),
    strip: gray(224),
    panel: gray(232),
    menu: gray(243),
    hover: gray(210),
    picked: Color32::from_rgb(196, 207, 222),
    veil: Color32::from_black_alpha,
    field: Color32::WHITE,
    button: gray(248),
    groove: gray(176),
    handle: gray(250),
    held: gray(215),
    desk: gray(156),
    table: Color32::from_rgb(196, 196, 199),
    tabs: Color32::from_rgb(184, 184, 187),
    head: Color32::from_rgb(218, 218, 220),
    key: Color32::from_rgb(243, 243, 244),
    tab: Color32::from_rgb(206, 206, 209),
    tab_hover: Color32::from_rgb(220, 220, 222),
    words: gray(32),
    dim: Color32::from_rgb(98, 98, 104),
    rail: Color32::from_rgb(158, 158, 162),
    hole: Color32::from_rgb(112, 112, 116),
    plate: Color32::from_rgb(238, 238, 235),
    lifted: Color32::WHITE,
    lane: Color32::from_rgb(181, 181, 185),
    chosen: Color32::from_rgb(196, 198, 204),
    gold: Color32::from_rgb(196, 134, 8),
};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);

/// The colours to paint with now.
pub fn skin() -> &'static Skin {
    if is_light() { &LIGHT } else { &DARK }
}

pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

/// Takes the theme of the last time. It is dark at first.
pub fn begin(ctx: &Context) {
    let light = path().and_then(|p| std::fs::read_to_string(p).ok());
    wear(ctx, light.is_some_and(|t| t.trim() == "light"));
}

pub fn switch(ctx: &Context) {
    wear(ctx, !is_light());
    if let Some(path) = path() {
        // Without a place for it, it is only for today.
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(path, if is_light() { "light" } else { "dark" });
    }
}

fn wear(ctx: &Context, light: bool) {
    IS_LIGHT.store(light, Ordering::Relaxed);
    let skin = skin();
    ctx.set_theme(if light { Theme::Light } else { Theme::Dark });
    // What the library draws by itself: tooltips, fields, dialogs.
    ctx.global_style_mut(|style| {
        let v = &mut style.visuals;
        v.window_fill = skin.menu;
        v.panel_fill = skin.panel;
        v.extreme_bg_color = skin.field;
        v.window_stroke.color = skin.edge;
        v.selection.bg_fill = PRESSED;
        v.widgets.noninteractive.fg_stroke.color = skin.text;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.bg_fill = skin.button;
            w.weak_bg_fill = skin.button;
            w.fg_stroke.color = skin.text;
            w.bg_stroke = Stroke::new(1.0, skin.edge);
        }
        v.widgets.hovered.bg_stroke.color = skin.faint;
    });
}

fn path() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("nigredo").join("theme"))
}
