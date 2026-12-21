// The same egui code is exercised by the layout regression test on Linux.
use egui::{self as eg, Color32, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Filter,
    Trim,
    Locate,
    Share,
    Remove,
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
pub fn footer(ui: &mut Ui, game: &str, timestamp: &str, photo: bool) -> Option<Action> {
    let mut action = None;
    let (bar, _) = ui.allocate_exact_size(eg::vec2(ui.available_width(), 50.), eg::Sense::hover());
    let actions = if photo { 88. } else { 135. };
    let title = eg::Rect::from_min_max(bar.min, eg::pos2(bar.right() - actions - 6., bar.bottom()));
    let name = ui
        .interact(title, ui.auto_id_with("filter"), eg::Sense::click())
        .on_hover_cursor(eg::CursorIcon::PointingHand)
        .on_hover_text(game);
    let ink = if name.hovered() {
        Color32::from_rgb(255, 103, 125)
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
    ui.painter().text(
        title.left_bottom(),
        eg::Align2::LEFT_BOTTOM,
        timestamp,
        eg::FontId::proportional(12.),
        ui.visuals().weak_text_color(),
    );
    if name.clicked() {
        action = Some(Action::Filter)
    }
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
                    .color(Color32::from_rgb(255, 139, 157)),
            )
            .fill(Color32::from_rgb(58, 28, 38))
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
                                .color(Color32::from_gray(220)),
                        )
                        .frame(false),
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
                                footer(ui, game, "22 Dec 2026 01:42", photo);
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
