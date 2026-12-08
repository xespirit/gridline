use gridline::geometry::{self, Layout};
use ratatui::layout::Rect;

#[test]
fn tiled_layouts_cover_the_workspace_without_overlap_or_rounding_gaps() {
    let area = Rect::new(3, 4, 121, 43);

    for layout in [
        Layout::Commander,
        Layout::Editing,
        Layout::Dashboard,
        Layout::Grid,
    ] {
        assert!(!layout.name().is_empty());
        assert!(geometry::tiled(area, layout, 0).is_empty());

        for count in 1..=12 {
            let rectangles = geometry::tiled(area, layout, count);
            assert_eq!(rectangles.len(), count);

            let covered: u32 = rectangles
                .iter()
                .map(|rect| rect.width as u32 * rect.height as u32)
                .sum();

            let occupied_width = if layout == Layout::Commander && count == 1 {
                72
            } else {
                area.width
            };

            assert_eq!(covered, occupied_width as u32 * area.height as u32);

            for (index, rect) in rectangles.iter().enumerate() {
                assert_eq!(rect.intersection(area), *rect);

                for other in &rectangles[index + 1..] {
                    let intersection = rect.intersection(*other);
                    assert!(intersection.width == 0 || intersection.height == 0);
                }
            }
        }
    }
}

#[test]
fn commander_keeps_a_sixty_percent_primary_column_and_stacks_other_windows() {
    let area = Rect::new(3, 4, 100, 43);
    let rectangles = geometry::tiled(area, Layout::Commander, 3);

    assert_eq!(
        rectangles,
        vec![
            Rect::new(3, 4, 60, 43),
            Rect::new(63, 4, 40, 21),
            Rect::new(63, 25, 40, 22)
        ]
    );
    assert_eq!(
        geometry::tiled(area, Layout::Commander, 1),
        vec![rectangles[0]]
    );
}

#[test]
fn bounds_stay_valid_at_tiny_and_large_terminal_sizes() {
    for area in [
        Rect::new(0, 0, 0, 0),
        Rect::new(0, 1, 1, 1),
        Rect::new(4, 5, 100, 50),
    ] {
        let rect = geometry::clamp(Rect::new(999, 999, 400, 300), area);
        assert!(rect.right() <= area.right());
        assert!(rect.bottom() <= area.bottom());

        for index in 0..10 {
            let rect = geometry::cascade(area, index);
            assert!(rect.right() <= area.right());
            assert!(rect.bottom() <= area.bottom());
        }
    }

    assert_eq!(
        geometry::workspace(Rect::new(0, 0, 80, 24)),
        Rect::new(0, 3, 80, 19)
    );
    assert_eq!(
        geometry::content(Rect::new(3, 4, 20, 10)),
        Rect::new(4, 5, 18, 8)
    );
    assert_eq!(Layout::Floating.name(), "DESKTOP");
}
