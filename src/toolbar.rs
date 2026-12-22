//! The toolbar: a row of labelled icons, the Create and Affect menus, and under
//! them a strip with the options of whatever is active.

use eframe::egui::color_picker::{Alpha, color_picker_color32};
use eframe::egui::{
    Align, Align2, Color32, FontId, Frame, Label, Layout, Mesh, Popup, PopupCloseBehavior, Pos2,
    Rect, Response, RichText, Sense, Shape, Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};
use nigredo::{Ink, Mirror, Tool};

use crate::app::App;
use crate::icons::{self, Icon};

const ROW: f32 = 58.0;
const STRIP: f32 = 26.0;
pub const HEIGHT: f32 = ROW + STRIP;

const TEXT: Color32 = Color32::from_rgb(24, 24, 24);
const FAINT: Color32 = Color32::from_rgb(125, 125, 125);
const EDGE: Color32 = Color32::from_rgb(140, 140, 140);
const TOP: Color32 = Color32::from_rgb(238, 238, 238);
const BOTTOM: Color32 = Color32::from_rgb(204, 204, 204);
const PRESSED: Color32 = Color32::from_rgb(104, 118, 136);

/// What the menus list: the tool, its icon, its name and its key.
pub const TOOLS: [(Tool, Icon, &str, &str); 5] = [
    (Tool::Shape, icons::shape, "Shapes", "F"),
    (Tool::Speed, icons::speed, "Speed Shapes", "V"),
    (Tool::Ink, icons::ink, "Ink", "I"),
    (Tool::Blot, icons::blot, "Blots", "B"),
    (Tool::Shard, icons::shard, "Shards", "S"),
];

pub fn show(app: &mut App, ui: &mut Ui, area: Rect) {
    let (row, strip) = area.split_top_bottom_at_y(area.top() + ROW);
    ui.painter().add(gradient(row));
    ui.painter().rect_filled(strip, 0.0, Color32::from_rgb(222, 222, 222));
    for y in [row.bottom(), strip.bottom()] {
        ui.painter().hline(area.x_range(), y, Stroke::new(1.0, EDGE));
    }
    let left = Layout::left_to_right(Align::Center);
    ui.scope_builder(UiBuilder::new().max_rect(row.shrink2(vec2(8.0, 0.0))).layout(left), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        buttons(app, ui);
    });
    ui.scope_builder(
        UiBuilder::new().max_rect(strip.shrink2(vec2(12.0, 0.0))).layout(left),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            options(app, ui);
        },
    );
}

fn buttons(app: &mut App, ui: &mut Ui) {
    let line = app.settings.line.is_some();
    let style = if line { icons::style_line } else { icons::style_fill };
    if button(ui, "Style", false, style).on_hover_text("Fill or line (O)").clicked() {
        app.toggle_line();
    }
    if button(ui, "Clear", false, icons::clear).on_hover_text("New sheet (Cmd/Ctrl N)").clicked() {
        app.new_sheet();
    }
    field(ui, "Line Weight", 78.0, 55.0, |ui| stepper(ui, &mut app.line_weight));
    app.sync_line();
    divider(ui);

    let active = app.active_colour();
    let wheel = button(ui, "Color", true, |p, r, _| icons::wheel(p, r, active));
    Popup::menu(&wheel).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.spacing_mut().slider_width = 200.0;
        let [r, g, b] = app.active_colour();
        let mut picked = Color32::from_rgb(r, g, b);
        if color_picker_color32(ui, &mut picked, Alpha::Opaque) {
            app.set_active_colour([picked.r(), picked.g(), picked.b()]);
        }
    });
    let on_paper = app.settings.ink == Ink::Paper;
    let (front, back) =
        if on_paper { (app.drawing.paper, app.colour) } else { (app.colour, app.drawing.paper) };
    let name = if on_paper { "Background" } else { "Foreground" };
    let swatch = button(ui, name, false, |p, r, _| icons::swatches(p, r, front, back));
    if swatch.on_hover_text("Draw with the other colour (X)").clicked() {
        app.swap_ink();
    }
    field(ui, "Opacity", 92.0, 84.0, |ui| slider(ui, 84.0, &mut app.settings.opacity, 0.05..=1.0));
    divider(ui);

    let current =
        TOOLS.iter().find(|t| t.0 == app.settings.tool).map_or(icons::shape as Icon, |t| t.1);
    let create = button(ui, "Create", true, current);
    Popup::menu(&create).frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (tool, icon, name, key) in TOOLS {
            if item(ui, icon, name, key, app.settings.tool == tool).clicked() {
                app.settings.tool = tool;
            }
        }
    });
    let affect = button(ui, "Affect", true, icons::mirror);
    let menu = Popup::menu(&affect).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    menu.frame(menu_frame()).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if item(ui, icons::mirror, "Mirror", "M", app.settings.mirror != Mirror::Off).clicked() {
            app.toggle_mirror();
        }
        if item(ui, icons::switcher, "Color Switcher", "C", app.settings.drift > 0.0).clicked() {
            app.toggle_drift();
        }
        if item(ui, icons::blind, "Blindness", "D", app.blind).clicked() {
            app.blind = !app.blind;
        }
    });
    divider(ui);

    let reroll = button(ui, "Reroll", false, icons::die);
    if reroll.on_hover_text("Same gestures, new chance (R)").clicked() {
        app.reroll();
    }
    if button(ui, "Export", false, icons::export).on_hover_text("SVG and PNG (E)").clicked() {
        app.export();
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if button(ui, "Hide", false, icons::hide).on_hover_text("Tab brings it back").clicked() {
            app.bar = false;
        }
        if button(ui, "Help", false, icons::help).on_hover_text("H").clicked() {
            app.help = !app.help;
        }
    });
}

fn options(app: &mut App, ui: &mut Ui) {
    let s = &mut app.settings;
    let (_, _, name, _) = TOOLS.iter().find(|t| t.0 == s.tool).unwrap_or(&TOOLS[0]);
    title(ui, name);
    if matches!(s.tool, Tool::Shape | Tool::Speed) {
        if choice(ui, s.curved, icons::curved).on_hover_text("Curves").clicked() {
            s.curved = true;
        }
        if choice(ui, !s.curved, icons::angular).on_hover_text("Straight segments").clicked() {
            s.curved = false;
        }
        label(ui, "Line Type");
    }
    let size = match s.tool {
        Tool::Shape => "Spikes",
        Tool::Speed => "Speed",
        Tool::Ink => "Width",
        Tool::Blot | Tool::Shard => "Size",
    };
    // Square root: fine control where small sizes live.
    let mut root = s.size.sqrt();
    slider(ui, 70.0, &mut root, 1.0..=200f32.sqrt());
    s.size = root * root;
    label(ui, size);
    slider(ui, 70.0, &mut s.chaos, 0.0..=1.0);
    label(ui, "Chaos");

    if s.mirror != Mirror::Off {
        divider(ui);
        title(ui, "Mirror");
        for (axis, name) in
            [(Mirror::LeftRight, "X"), (Mirror::TopBottom, "Y"), (Mirror::Both, "XY")]
        {
            let paint = |p: &eframe::egui::Painter, r: Rect, c: Color32| {
                p.text(r.center(), Align2::CENTER_CENTER, name, FontId::proportional(11.0), c);
            };
            if choice(ui, s.mirror == axis, paint).clicked() {
                s.mirror = axis;
            }
        }
    }
    if s.drift > 0.0 {
        divider(ui);
        title(ui, "Color Switcher");
        // Not down to zero, which would switch it off under the pointer.
        slider(ui, 60.0, &mut s.drift, 0.02..=1.0);
    }
    if app.blind {
        divider(ui);
        title(ui, "Blindness");
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        label(ui, &format!("Seed {}", app.drawing.seed));
        ui.add(Label::new(RichText::new(&app.note).size(11.0).color(FAINT)).truncate());
    });
}

fn title(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).size(11.5).color(TEXT).strong()).extend());
}

fn label(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).size(11.5).color(TEXT)).extend());
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, ui.available_height()), Sense::hover());
    let dots = Shape::dotted_line(
        &[r.center_top() + vec2(0.0, 5.0), r.center_bottom() - vec2(0.0, 5.0)],
        Color32::from_gray(130),
        3.0,
        0.6,
    );
    ui.painter().extend(dots);
}

/// An icon over its name, with an arrow when it opens a menu.
fn button(
    ui: &mut Ui,
    name: &str,
    menu: bool,
    icon: impl Fn(&eframe::egui::Painter, Rect, Color32),
) -> Response {
    let text = ui.painter().layout_no_wrap(name.into(), FontId::proportional(12.0), TEXT);
    let size = vec2(text.size().x.max(34.0) + 12.0, ROW - 6.0);
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    if response.is_pointer_button_down_on()
        || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response))
    {
        ui.painter().rect_filled(r, 4.0, Color32::from_black_alpha(40));
    } else if response.hovered() {
        ui.painter().rect_filled(r, 4.0, Color32::from_black_alpha(14));
    }
    let middle = pos2(r.center().x, r.top() + 18.0);
    icon(ui.painter(), Rect::from_center_size(middle, Vec2::splat(24.0)), TEXT);
    if menu {
        let tip = middle + vec2(19.0, 9.0);
        ui.painter().add(Shape::convex_polygon(
            vec![tip + vec2(-3.0, -4.0), tip + vec2(3.0, -4.0), tip],
            TEXT,
            Stroke::NONE,
        ));
    }
    let at = pos2(r.center().x - text.size().x / 2.0, r.bottom() - text.size().y - 3.0);
    ui.painter().galley(at, text, TEXT);
    response
}

/// A control in place of an icon, over its name.
fn field(ui: &mut Ui, name: &str, width: f32, inner: f32, control: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(width, ROW - 6.0), Sense::hover());
    let place = Rect::from_center_size(pos2(r.center().x, r.top() + 18.0), vec2(inner, 24.0));
    let layout = Layout::left_to_right(Align::Center);
    // A child, not a scope: a scope would move the row's cursor back inside.
    control(&mut ui.new_child(UiBuilder::new().max_rect(place).layout(layout).id_salt(name)));
    let at = pos2(r.center().x, r.bottom() - 3.0);
    ui.painter().text(at, Align2::CENTER_BOTTOM, name, FontId::proportional(12.0), TEXT);
}

fn stepper(ui: &mut Ui, value: &mut f32) {
    ui.spacing_mut().item_spacing.x = 3.0;
    let (r, drag) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::drag());
    *value += drag.drag_delta().x * 0.1;
    ui.painter().rect(
        r,
        0.0,
        Color32::WHITE,
        Stroke::new(1.0, EDGE),
        eframe::egui::StrokeKind::Inside,
    );
    let right = r.right_center() - vec2(5.0, 0.0);
    let number = format!("{:.0}", value.round());
    ui.painter().text(right, Align2::RIGHT_CENTER, number, FontId::proportional(13.0), TEXT);

    let (r, click) = ui.allocate_exact_size(vec2(14.0, 22.0), Sense::click());
    ui.painter().rect(
        r,
        6.0,
        Color32::from_gray(248),
        Stroke::new(1.0, EDGE),
        eframe::egui::StrokeKind::Inside,
    );
    for up in [-1.0, 1.0] {
        let c = r.center() + vec2(0.0, up * 5.0);
        let arrow =
            vec![c + vec2(-3.0, -up * 1.5), c + vec2(3.0, -up * 1.5), c + vec2(0.0, up * 2.5)];
        ui.painter().add(Shape::convex_polygon(arrow, TEXT, Stroke::NONE));
    }
    if click.clicked()
        && let Some(p) = click.interact_pointer_pos()
    {
        *value = value.round() + if p.y < r.center().y { 1.0 } else { -1.0 };
    }
    *value = value.clamp(1.0, 60.0);
}

/// Unlike the stock slider, it never takes the keyboard from the shortcuts.
fn slider(ui: &mut Ui, width: f32, value: &mut f32, range: std::ops::RangeInclusive<f32>) {
    let (r, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let track = r.x_range().shrink(6.0);
    let (low, high) = (*range.start(), *range.end());
    if let Some(p) = response.interact_pointer_pos() {
        let t = ((p.x - track.min) / track.span()).clamp(0.0, 1.0);
        *value = low + (high - low) * t;
    }
    let rail = Rect::from_x_y_ranges(track, r.center().y - 1.5..=r.center().y + 1.5);
    ui.painter().rect(
        rail,
        1.5,
        Color32::from_gray(170),
        Stroke::new(0.5, EDGE),
        eframe::egui::StrokeKind::Outside,
    );
    let x = track.min + track.span() * ((*value - low) / (high - low)).clamp(0.0, 1.0);
    let knob = if response.dragged() { Color32::from_gray(215) } else { Color32::from_gray(250) };
    ui.painter().circle(
        pos2(x, r.center().y),
        6.0,
        knob,
        Stroke::new(1.0, Color32::from_gray(100)),
    );
}

/// One of a few small exclusive buttons in the strip.
fn choice(ui: &mut Ui, on: bool, icon: impl Fn(&eframe::egui::Painter, Rect, Color32)) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::click());
    let (fill, ink) = if on { (PRESSED, Color32::WHITE) } else { (Color32::from_gray(240), TEXT) };
    ui.painter().rect(r, 2.0, fill, Stroke::new(1.0, EDGE), eframe::egui::StrokeKind::Inside);
    icon(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(16.0)), ink);
    response
}

fn menu_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_rgba_unmultiplied(242, 242, 242, 248))
        .stroke(Stroke::new(1.0, EDGE))
        .shadow(eframe::egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(70),
        })
}

fn item(ui: &mut Ui, icon: Icon, name: &str, key: &str, on: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(178.0, 34.0), Sense::click());
    let lit = response.hovered();
    let (ink, faint) = if lit { (Color32::WHITE, Color32::WHITE) } else { (TEXT, FAINT) };
    if lit {
        ui.painter().rect_filled(r, 0.0, PRESSED);
    }
    let middle = r.center().y;
    let dot = pos2(r.left() + 13.0, middle);
    ui.painter().circle_stroke(dot, 3.0, Stroke::new(1.0, faint));
    if on {
        ui.painter().circle_filled(dot, 3.0, ink);
    }
    let place = Rect::from_center_size(pos2(r.left() + 36.0, middle), Vec2::splat(24.0));
    icon(ui.painter(), place, ink);
    let font = FontId::proportional(12.5);
    ui.painter().text(pos2(r.left() + 56.0, middle), Align2::LEFT_CENTER, name, font.clone(), ink);
    ui.painter().text(pos2(r.right() - 12.0, middle), Align2::RIGHT_CENTER, key, font, faint);
    response
}

fn gradient(r: Rect) -> Mesh {
    let mut mesh = Mesh::default();
    let corners: [(Pos2, Color32); 4] = [
        (r.left_top(), TOP),
        (r.right_top(), TOP),
        (r.right_bottom(), BOTTOM),
        (r.left_bottom(), BOTTOM),
    ];
    for (at, colour) in corners {
        mesh.colored_vertex(at, colour);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh
}
