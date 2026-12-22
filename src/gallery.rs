// The same egui code is exercised by the layout regression test on Linux.
use egui::{self as eg, Color32, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Filter,
    Trim,
    Locate,
    Share,
    Remove,
    ChangeGame,
    Properties,
}

pub fn grid<T>(ui: &mut Ui, items: &[T], mut draw: impl FnMut(&mut Ui, &T)) {
    eg::ScrollArea::vertical()
        .id_salt("library-grid")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Reserve space for the floating scrollbar and measure inside the viewport.
            let width = (ui.available_width() - 12.).max(1.);
            ui.set_width(width);
            ui.spacing_mut().item_spacing = eg::vec2(12., 12.);
            let cols = (((width + 12.) / 312.).floor() as usize).max(1);
            for row in items.chunks(cols) {
                // Keep the last row aligned even when it has fewer items.
                ui.columns(cols, |columns| {
                    for (col, item) in columns.iter_mut().zip(row) {
                        eg::Frame::new()
                            .inner_margin(10)
                            .corner_radius(12)
                            .fill(col.visuals().window_fill)
                            .show(col, |ui| {
                                ui.spacing_mut().item_spacing.y = 8.;
                                draw(ui, item);
                            });
                    }
                });
            }
        });
}
pub fn preview(ui: &mut Ui) -> (eg::Rect, eg::Response) {
    let w = ui.available_width();
    ui.allocate_exact_size(eg::vec2(w, w * 9. / 16.), eg::Sense::click())
}
// Steam library hero, 3840 by 1240. Limit the height on ultrawide monitors.
pub const HERO_RATIO: f32 = 96.0 / 31.0;

pub fn hero_rect(content:eg::Rect, edge:eg::Pos2) -> eg::Rect {
    let width=(content.width()*0.62).min(content.height()*HERO_RATIO);
    eg::Rect::from_min_max(edge,eg::pos2(content.left()+width,content.bottom()))
}

fn crop(rect:eg::Rect, aspect:f32) -> eg::Rect {
    let ratio=rect.width()/rect.height()/aspect;
    eg::Rect::from_center_size(eg::pos2(0.5,0.5),eg::vec2(ratio.min(1.),(1./ratio).min(1.)))
}

// Leave a clear area for the action buttons, even on narrow cards.
fn footer_art(bar: eg::Rect, actions: f32) -> eg::Rect {
    let mut strip = bar.expand2(eg::vec2(6., 4.));
    strip.max.x = (bar.right() - actions - 6.)
        .min(strip.left() + strip.width() * 0.62)
        .max(strip.left());
    strip
}

// Fade the texture itself. A separate overlay can leave a bright pixel
// along the far edge when its coordinates round differently at fractional DPI.
pub fn banner_mesh(ui:&Ui, rect:eg::Rect, tex:&eg::TextureHandle, hero:bool) {
    if rect.width()<=0. || rect.height()<=0. { return; }
    let uv=crop(rect,tex.size()[0] as f32/tex.size()[1] as f32);
    let stops = if hero {
        [(0.,96),(0.28,96),(0.52,76),(0.80,20),(1.,0)]
    } else {
        [(0.,52),(0.28,52),(0.53,39),(0.82,9),(1.,0)]
    };
    let mut mesh=eg::Mesh::with_texture(tex.id());
    for (index,(t,alpha)) in stops.into_iter().enumerate() {
        for v in [0.0_f32,1.0] {

            mesh.vertices.push(eg::epaint::Vertex {
                pos:rect.min+eg::vec2(rect.width()*t,rect.height()*v),
                uv:uv.min+eg::vec2(uv.width()*t,uv.height()*v),
                color:Color32::from_white_alpha(alpha),
            });
        }
        if index>0 {
            let n=(index*2) as u32;
            mesh.add_triangle(n-2,n,n+1);
            mesh.add_triangle(n-2,n+1,n-1);
        }
    }
    ui.painter().add(eg::Shape::mesh(mesh));
}

pub fn bottom_scrim(ui: &Ui, rect: eg::Rect) {
    if rect.width() <= 0. || rect.height() <= 0. { return; }
    let mut mesh = eg::Mesh::default();
    for (y, alpha) in [(0.,0_u8),(0.38,85),(0.75,165),(1.,195)] {
        for (x, opacity) in [(0.,alpha),(0.65,alpha),(1.,0)] {
            mesh.colored_vertex(rect.min+eg::vec2(rect.width()*x,rect.height()*y),Color32::from_black_alpha(opacity));
        }
    }
    for row in 0..3_u32 {
        for col in 0..2_u32 {
            let i=row*3+col;
            mesh.add_triangle(i,i+1,i+3);
            mesh.add_triangle(i+1,i+4,i+3);
        }
    }
    ui.painter().add(eg::Shape::mesh(mesh));
}

pub fn outlined(ui:&Ui, pos:eg::Pos2, text:&str, size:f32, width:f32) {
    let font=eg::FontId::proportional(size);
    let mut job=eg::text::LayoutJob::simple_singleline(text.to_owned(),font,Color32::WHITE);
    job.wrap=eg::text::TextWrapping::truncate_at_width(width.max(1.));
    let galley=ui.fonts(|f|f.layout_job(job));
    let ink = if size >= 20. { Color32::WHITE } else { Color32::from_gray(230) };
    let p = ui.painter();
    p.galley_with_override_text_color(pos+eg::vec2(0.,2.),galley.clone(),Color32::from_black_alpha(150));
    p.galley_with_override_text_color(pos+eg::vec2(0.,1.),galley.clone(),Color32::from_black_alpha(95));
    p.galley_with_override_text_color(pos,galley,ink);
}

pub fn footer(ui: &mut Ui, game: &str, timestamp: &str, photo: bool, banner: Option<&eg::TextureHandle>, icon: Option<&eg::TextureHandle>) -> Option<Action> {
    let mut action = None;
    let (bar, _) = ui.allocate_exact_size(eg::vec2(ui.available_width(), 50.), eg::Sense::hover());
    let actions = if photo { 88. } else { 135. };
    let strip = footer_art(bar, actions);
    if let Some(tex) = banner.filter(|_| strip.width() > 0.) {
        banner_mesh(ui,strip,tex,false);
        bottom_scrim(ui,strip);
    }
    let mut title = eg::Rect::from_min_max(bar.min, eg::pos2(bar.right() - actions - 6., bar.bottom()));
    let side = (title.width() - 110.).clamp(22., 36.);
    let badge = eg::Rect::from_center_size(
        bar.left_center() + eg::vec2(side / 2., 0.), eg::Vec2::splat(side),
    );
    ui.painter().rect_filled(badge, 6, ui.visuals().window_fill);
    if let Some(tex) = icon {
        eg::Image::new(tex).corner_radius(6).paint_at(ui, badge);
    } else {
        let initials = game.chars().take(2).collect::<String>().to_uppercase();
        ui.painter().with_clip_rect(badge).text(badge.center(), eg::Align2::CENTER_CENTER,
            initials, eg::FontId::proportional(side * 0.4), ui.visuals().strong_text_color());
    }
    title.min.x = badge.right() + 6.;
    ui.interact(title, ui.auto_id_with("game-label"), eg::Sense::hover()).on_hover_text(game);
    let ink = if banner.is_some() {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let mut job = eg::text::LayoutJob::simple_singleline(
        game.replace(['\n', '\r'], " "),
        eg::FontId::proportional(15.),
        ink,
    );
    job.wrap = eg::text::TextWrapping::truncate_at_width(title.width().max(1.));
    let text = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(title.min, text, ink);
    ui.painter().with_clip_rect(title).text(
        title.left_bottom(),
        eg::Align2::LEFT_BOTTOM,
        timestamp,
        eg::FontId::proportional(12.),
        if banner.is_some() { Color32::from_gray(230) } else { ui.visuals().weak_text_color() },
    );
    let right = eg::Rect::from_min_max(eg::pos2(bar.right() - actions, bar.top()), bar.max);
    ui.scope_builder(
        eg::UiBuilder::new()
            .max_rect(right)
            .layout(eg::Layout::right_to_left(eg::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            ui.spacing_mut().button_padding = eg::vec2(5., 5.);
            ui.menu_button(RichText::new("•••").size(13.), |ui| {
                ui.set_min_width(150.);
                if ui.button("Show in folder").clicked() {
                    action = Some(Action::Locate);
                    ui.close_menu()
                }
                if ui.button("Change game").clicked() {
                    action=Some(Action::ChangeGame);
                    ui.close_menu();
                }
                if ui.button("Properties").clicked() {
                    action = Some(Action::Properties);
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .button(RichText::new("Remove…").color(Color32::from_rgb(255, 120, 140)))
                    .clicked()
                {
                    action = Some(Action::Remove);
                    ui.close_menu()
                }
            });
            let share = eg::Button::new(
                RichText::new("Share")
                    .size(13.)
                    .color(Color32::WHITE),
            )
            .fill(ui.visuals().selection.bg_fill)
            .corner_radius(8);
            if ui.add_sized([52., 28.], share).clicked() {
                action = Some(Action::Share)
            }
            if !photo
                && ui
                    .add_sized(
                        [40., 28.],
                        eg::Button::new(
                            RichText::new("Edit")
                                .size(13.)
                                .color(ui.visuals().strong_text_color()),
                        )
                        .fill(ui.visuals().window_fill).corner_radius(7),
                    )
                    .on_hover_text("Trim and edit")
                    .clicked()
            {
                action = Some(Action::Trim)
            }
        },
    );
    action
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hero_reaches_panel_edges_without_moving_the_divider() {
        for width in [650.,1280.,1920.,3440.] {
            let edge=eg::pos2(210.,0.);
            let content=eg::Rect::from_min_size(edge+eg::Vec2::splat(20.),eg::vec2(width,160.));
            let hero=hero_rect(content,edge);
            assert_eq!(hero.min,edge);
            assert_eq!(hero.bottom(),content.bottom());
            assert!(hero.right()<=content.left()+width*0.62);
            assert!(hero.right()<=content.left()+160.*HERO_RATIO);
        }
    }
    #[test]
    fn hero_crops_without_stretching() {
        for w in [320.,650.,1280.,1920.,3440.] {
            let area=eg::Rect::from_min_size(eg::Pos2::ZERO,eg::vec2(w,160.));
            let uv=crop(area,HERO_RATIO);
            assert!((uv.width()/uv.height()*HERO_RATIO-area.width()/area.height()).abs()<0.001);
            assert!(uv.width()<=1. && uv.height()<=1.);
        }
    }
    #[test]
    fn footer_fades_before_the_action_buttons() {
        for w in [220., 292., 360., 600.] {
            for actions in [88., 135.] {
                let bar = eg::Rect::from_min_size(eg::pos2(20.,20.),eg::vec2(w,50.));
                let strip = footer_art(bar,actions);
                assert_eq!(strip.left(),bar.left()-6.);
                assert!(strip.right() <= bar.right()-actions-6.);
                assert!(strip.width() <= (w+12.)*0.62+0.001);
            }
        }
    }
    #[test]
    fn cards_fit_viewport_and_controls_stay_below_video() {
        for (screen, scale) in [
            (980., 1.),
            (1280., 1.25),
            (1380., 1.),
            (1920., 1.5),
            (2048., 1.17),
            (2048., 1.),
            (2560., 1.25),
            (3840., 2.),
        ] {
            let ctx = eg::Context::default();
            ctx.set_pixels_per_point(scale);
            let banner = ctx.load_texture("test-hero", eg::ColorImage::from_rgba_unmultiplied([96,31],&[255;96*31*4]), Default::default());
            for (count, photo) in [(7, false), (35, true)] {
                let mut cards = vec![];
                let mut limit = 0.;
                for _ in 0..3 {
                    cards.clear();
                    let input = eg::RawInput {
                        screen_rect: Some(eg::Rect::from_min_size(
                            eg::Pos2::ZERO,
                            eg::vec2(screen / scale, 850.),
                        )),
                        ..Default::default()
                    };
                    let output = ctx.run(input, |ctx| {
                        eg::SidePanel::left("nav").exact_width(210.).show(ctx, |_| {});
                        let frame = eg::Frame::new().inner_margin(20);
                        eg::CentralPanel::default().frame(frame).show(ctx, |ui| {
                            limit = ui.max_rect().right();
                            ui.spacing_mut().button_padding = eg::vec2(13., 6.);
                            grid(ui, &vec![(); count], |ui, _| {
                                let (rect, _) = preview(ui);
                                let below = ui.next_widget_position().y;
                                let game = "A deliberately long game title for the highlight library that cannot fit";
                                footer(ui, game, "22 Dec 2026 01:42\n2139.22 MB", photo, Some(&banner), if photo { None } else { Some(&banner) });
                                cards.push((rect, below, ui.min_rect()));
                            });
                        });
                    });
                    let mut seen = std::collections::BTreeSet::new();
                    for shape in &output.shapes {
                        if let eg::Shape::Text(text) = &shape.shape {
                            let name = text.galley.job.text.as_str();
                            if matches!(name, "Edit" | "Share" | "•••") {
                                assert_eq!(text.galley.rows.len(), 1);
                                assert!(!text.galley.elided, "truncated {name} at {screen}");
                                seen.insert(name);
                            }
                        }
                    }
                    assert_eq!(seen.len(), if photo { 2 } else { 3 });
                }
                assert_eq!(cards.len(), count);
                for (idx, (preview, below, card)) in cards.iter().enumerate() {
                    assert!(preview.width() > 275., "screen={screen} {preview:?}");
                    assert!(*below >= preview.bottom());
                    assert!(
                        card.right() <= limit + 0.5,
                        "screen={screen} {card:?} past {limit}"
                    );
                    assert!(
                        (54.0..=62.0).contains(&(card.bottom() - preview.bottom())),
                        "screen={screen} {card:?} {preview:?}"
                    );
                    assert!((preview.width() - cards[0].0.width()).abs() < 1.5);
                    for (_, _, previous) in &cards[..idx] {
                        assert!(!card.intersects(*previous))
                    }
                }
            }
        }
    }
}
