use gridline::{
    theme,
    ui::{
        CONFIRM_DIALOG_SIZE, MODAL_BORDER_WIDTH, MODAL_BUTTON_GAP, MODAL_BUTTON_HEIGHT,
        MODAL_BUTTON_WIDTH, ModalLayout, render_modal_button, render_modal_frame,
    },
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Alignment, Rect},
};

#[test]
fn reusable_modal_centers_message_and_buttons_and_keeps_matching_button_borders() {
    let rect = Rect::new(4, 3, CONFIRM_DIALOG_SIZE.0, CONFIRM_DIALOG_SIZE.1);
    let layout = ModalLayout::new(rect, 2, "Exit Gridline?");
    let first = layout.buttons[0];
    let last = layout.buttons[1];
    assert_eq!(first.height, MODAL_BUTTON_HEIGHT);
    assert_eq!(first.width, MODAL_BUTTON_WIDTH);
    assert_eq!(first.width, last.width);
    assert_eq!(last.x - first.right(), MODAL_BUTTON_GAP);
    assert_eq!(first.y, last.y);
    assert_eq!(first.y, layout.body.bottom() + 1);
    assert!((first.x - rect.x).abs_diff(rect.right() - last.right()) <= 1);
    assert!((layout.body.y - rect.y - 1).abs_diff(layout.footer.y - last.bottom()) <= 1);

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal
        .draw(|frame| {
            render_modal_frame(
                frame,
                &layout,
                "Test dialog",
                "Exit Gridline?",
                Alignment::Center,
            );
            render_modal_button(frame, first, "Cancel", true);
            render_modal_button(frame, last, "Exit", false);
        })
        .unwrap();

    let buffer = terminal.backend().buffer();
    let title: String = (rect.x..rect.right())
        .map(|x| buffer[(x, rect.y)].symbol())
        .collect();

    assert!(title.starts_with("╔ Test dialog ═"));

    for (button, label, background) in [
        (first, "Cancel", theme::SELECTION),
        (last, "Exit", theme::BAR),
    ] {
        assert_eq!(buffer[(button.x, button.y)].symbol(), "╭");
        assert_eq!(
            buffer[(button.right() - 1, button.bottom() - 1)].symbol(),
            "╯"
        );

        let row: String = (button.x + 1..button.right() - 1)
            .map(|x| buffer[(x, button.y + 1)].symbol())
            .collect();

        let padding = row.find(label).unwrap();
        assert!(padding.abs_diff(row.len() - padding - label.len()) <= 1);

        for y in button.y..button.bottom() {
            for x in button.x..button.right() {
                let inside = button.inner(ratatui::layout::Margin::new(
                    MODAL_BORDER_WIDTH,
                    MODAL_BORDER_WIDTH,
                ));
                let edge = !inside.contains(ratatui::layout::Position::new(x, y));
                assert_eq!(
                    buffer[(x, y)].bg,
                    if edge { theme::PANEL } else { background }
                );
            }
        }
    }

    assert_eq!(buffer[(first.x, first.y)].fg, theme::BLUE_LIGHT);
    assert_eq!(buffer[(last.x, last.y)].fg, theme::BLUE_MUTED);

    terminal
        .draw(|frame| {
            render_modal_frame(
                frame,
                &layout,
                "Test dialog",
                "Exit Gridline?",
                Alignment::Center,
            );
            render_modal_button(frame, first, "Cancel", false);
            render_modal_button(frame, last, "Exit", true);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();

    for y in first.y.saturating_sub(MODAL_BORDER_WIDTH)..first.bottom() + MODAL_BORDER_WIDTH {
        for x in rect.x + MODAL_BORDER_WIDTH..rect.right() - MODAL_BORDER_WIDTH {
            let point = ratatui::layout::Position::new(x, y);
            let margin = ratatui::layout::Margin::new(MODAL_BORDER_WIDTH, MODAL_BORDER_WIDTH);
            let expected = if first.inner(margin).contains(point) {
                theme::BAR
            } else if last.inner(margin).contains(point) {
                theme::SELECTION
            } else {
                theme::PANEL
            };
            assert_eq!(buffer[(x, y)].bg, expected);
        }
    }
}

#[test]
fn reusable_modal_wraps_messages_and_fits_small_frames_with_one_or_many_actions() {
    for width in 0..72 {
        for height in [0, 1, 2, 4, 8, 13] {
            for count in 0..=3 {
                let rect = Rect::new(2, 3, width, height);
                let layout = ModalLayout::new(
                    rect,
                    count,
                    "A long message with Unicode 資料 and enough words to wrap into several rows.",
                );

                for part in [layout.body, layout.footer]
                    .into_iter()
                    .chain(layout.buttons.iter().copied())
                {
                    if part.width > 0 && part.height > 0 {
                        assert!(part.x >= rect.x && part.y >= rect.y);
                        assert!(part.right() <= rect.right() && part.bottom() <= rect.bottom());
                    }
                }

                let mut terminal = Terminal::new(TestBackend::new(76, 20)).unwrap();
                terminal.draw(|frame| {
                    render_modal_frame(frame, &layout, "Message", "A long message with Unicode 資料 and enough words to wrap into several rows.", Alignment::Center);

                    for button in &layout.buttons { render_modal_button(frame, *button, "Action", false); }
                }).unwrap();
            }
        }
    }
}
