// The same egui code is exercised by the layout regression test on Linux.
use egui::{self as eg, Color32, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Filter,
    Trim,
    Locate,
    Share,
    Remove,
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
                            .fill(Color32::from_rgb(24, 24, 29))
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
pub fn footer(ui: &mut Ui, game: &str, bytes: u64, photo: bool) -> Option<Action> {
    let mut action = None;
    ui.horizontal(|ui| {
        let size = if bytes >= 1_000_000_000 {
            format!("{:.2} GB", bytes as f64 / 1e9)
        } else {
            format!("{:.1} MB", bytes as f64 / 1e6)
        };
        let color = Color32::from_rgb(192, 192, 202);
        let size = ui
            .painter()
            .layout_no_wrap(size, eg::FontId::proportional(13.), color);
        let available = (ui.available_width() - size.size().x - 12.).max(1.);
        let label = eg::Label::new(
            RichText::new(game)
                .strong()
                .size(15.)
                .color(Color32::from_rgb(255, 112, 126)),
        )
        .truncate()
        .sense(eg::Sense::click());
        let name = ui
            .add_sized([available, 22.], label)
            .on_hover_text(game)
            .on_hover_cursor(eg::CursorIcon::PointingHand);
        if name.clicked() {
            action = Some(Action::Filter)
        }
        ui.painter().galley(
            eg::pos2(
                ui.max_rect().right() - size.size().x,
                name.rect.center().y - size.size().y / 2.,
            ),
            size,
            color,
        );
    });
    let buttons = [
        (Action::Trim, "Trim"),
        (Action::Locate, "Locate"),
        (Action::Share, "Share"),
        (Action::Remove, "Remove"),
    ];
    let buttons = &buttons[usize::from(photo)..];
    ui.spacing_mut().item_spacing.x = 5.;
    ui.spacing_mut().button_padding = eg::vec2(3., 4.);
    let per_row = if ui.available_width() < buttons.len() as f32 * 67. - 5. {
        2
    } else {
        buttons.len()
    };
    for row in buttons.chunks(per_row) {
        ui.columns(row.len(), |cols| {
            for (col, &(id, label)) in cols.iter_mut().zip(row) {
                let color = if id == Action::Remove {
                    Color32::from_rgb(255, 150, 158)
                } else {
                    Color32::from_gray(236)
                };
                let btn = eg::Button::new(RichText::new(label).size(13.).color(color))
                    .corner_radius(6)
                    .truncate();
                if col.add_sized([col.available_width(), 29.], btn).clicked() {
                    action = Some(id)
                }
            }
        });
    }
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
                                footer(ui, game, 15_600_000_000, photo);
                                cards.push((rect, below, ui.min_rect()));
                            });
                        });
                    });
                    let mut seen = std::collections::BTreeSet::new();
                    for shape in &output.shapes {
                        if let eg::Shape::Text(text) = &shape.shape {
                            let name = text.galley.job.text.as_str();
                            if matches!(name, "Trim" | "Locate" | "Share" | "Remove") {
                                assert_eq!(text.galley.rows.len(), 1);
                                assert!(!text.galley.elided, "truncated {name} at {screen}");
                                seen.insert(name);
                            }
                        }
                    }
                    assert_eq!(seen.len(), if photo { 3 } else { 4 });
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
                        (57.0..=77.0).contains(&(card.bottom() - preview.bottom())),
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
