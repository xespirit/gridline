use gridline::geometry::{self, Layout, ResizeEdges, Split, SplitAxis};
use ratatui::layout::{Position, Rect};

#[test]
fn floating_edges_resize_without_moving_the_opposite_edge() {
    let area = Rect::new(0, 1, 120, 59);
    let original = Rect::new(10, 10, 50, 20);

    for (point, dx, dy, expected) in [
        (Position::new(10, 15), -5, 0, Rect::new(5, 10, 55, 20)),
        (Position::new(59, 15), 5, 0, Rect::new(10, 10, 55, 20)),
        (Position::new(20, 10), 0, -3, Rect::new(10, 7, 50, 23)),
        (Position::new(20, 29), 0, 4, Rect::new(10, 10, 50, 24)),
        (Position::new(10, 10), -5, -3, Rect::new(5, 7, 55, 23)),
        (Position::new(59, 10), 8, -3, Rect::new(10, 7, 58, 23)),
        (Position::new(58, 10), 8, -3, Rect::new(10, 7, 58, 23)),
        (Position::new(10, 29), -5, 6, Rect::new(5, 10, 55, 26)),
        (Position::new(59, 29), 8, 6, Rect::new(10, 10, 58, 26)),
        (Position::new(58, 29), 8, 6, Rect::new(10, 10, 58, 26)),
    ] {
        let edges = ResizeEdges::at(original, point).unwrap();
        assert_eq!(
            geometry::resize_bounds(original, area, edges, dx, dy),
            expected
        );
    }

    assert!(ResizeEdges::at(original, Position::new(20, 15)).is_none());
    assert!(ResizeEdges::at(original, Position::new(0, 0)).is_none());
    assert!(ResizeEdges::at(Rect::default(), Position::new(0, 0)).is_none());
    assert!(
        ResizeEdges::at(original, Position::new(10, 10))
            .unwrap()
            .is_corner()
    );
    assert!(
        !ResizeEdges::at(original, Position::new(10, 15))
            .unwrap()
            .is_corner()
    );
}

#[test]
fn floating_resize_clamps_to_minimum_sizes_and_workspace_bounds() {
    let area = Rect::new(0, 1, 120, 59);
    let original = Rect::new(10, 10, 50, 20);
    let leading = ResizeEdges {
        left: true,
        top: true,
        ..ResizeEdges::default()
    };

    let trailing = ResizeEdges {
        right: true,
        bottom: true,
        ..ResizeEdges::default()
    };

    assert_eq!(
        geometry::resize_bounds(original, area, leading, i32::MAX, i32::MAX),
        Rect::new(36, 22, 24, 8)
    );
    assert_eq!(
        geometry::resize_bounds(original, area, leading, i32::MIN, i32::MIN),
        Rect::new(0, 1, 60, 29)
    );
    assert_eq!(
        geometry::resize_bounds(original, area, trailing, i32::MAX, i32::MAX),
        Rect::new(10, 10, 110, 50)
    );
    assert_eq!(
        geometry::resize_bounds(original, area, trailing, i32::MIN, i32::MIN),
        Rect::new(10, 10, 24, 8)
    );

    let tiny = Rect::new(0, 1, 3, 2);
    assert_eq!(
        geometry::resize_bounds(original, tiny, trailing, -100, -100),
        tiny
    );
}

#[test]
fn tiled_split_hit_testing_accepts_both_borders_and_preserves_title_text_for_moving() {
    let rectangles = geometry::tiled(Rect::new(0, 1, 120, 36), Layout::Commander, 3);
    let columns = Some(Split {
        axis: SplitAxis::Columns,
        position: 72,
    });

    let rows = Some(Split {
        axis: SplitAxis::Rows,
        position: 19,
    });

    assert_eq!(
        geometry::split_at(&rectangles, Position::new(71, 10)),
        columns
    );
    assert_eq!(
        geometry::split_at(&rectangles, Position::new(72, 10)),
        columns
    );
    assert_eq!(geometry::split_at(&rectangles, Position::new(90, 18)), rows);
    assert_eq!(geometry::split_at(&rectangles, Position::new(90, 19)), rows);
    assert_eq!(geometry::split_at(&rectangles, Position::new(90, 20)), None);
    assert_eq!(geometry::split_at(&rectangles, Position::new(3, 3)), None);
    assert_eq!(geometry::split_at(&[], Position::new(0, 0)), None);
    assert_eq!(
        geometry::split_at(&[Rect::default()], Position::new(0, 0)),
        None
    );
}

#[test]
fn tiled_dividers_resize_all_neighbors_and_preserve_minimum_sizes() {
    let original = geometry::tiled(Rect::new(0, 1, 120, 36), Layout::Commander, 3);
    let columns = Split {
        axis: SplitAxis::Columns,
        position: 72,
    };

    let changed = geometry::resize_split(&original, columns, 10);

    assert_eq!(
        changed,
        vec![
            Rect::new(0, 1, 82, 36),
            Rect::new(82, 1, 38, 18),
            Rect::new(82, 19, 38, 18)
        ]
    );

    let maximum = geometry::resize_split(&original, columns, i32::MAX);
    assert_eq!(maximum[0].width, 96);
    assert_eq!(maximum[1].width, 24);
    assert_eq!(maximum[2].width, 24);

    let minimum = geometry::resize_split(&original, columns, i32::MIN);
    assert_eq!(minimum[0].width, 24);

    let rows = Split {
        axis: SplitAxis::Rows,
        position: 19,
    };

    let changed = geometry::resize_split(&original, rows, 1000);
    assert_eq!(changed[0], original[0]);
    assert_eq!(changed[1], Rect::new(72, 1, 48, 28));
    assert_eq!(changed[2], Rect::new(72, 29, 48, 8));

    let unrelated = Split {
        axis: SplitAxis::Columns,
        position: 17,
    };

    assert_eq!(geometry::resize_split(&original, unrelated, 10), original);

    let too_small = vec![Rect::new(0, 0, 10, 10), Rect::new(10, 0, 10, 10)];
    assert_eq!(
        geometry::resize_split(
            &too_small,
            Split {
                axis: SplitAxis::Columns,
                position: 10
            },
            1
        ),
        too_small
    );
}

#[test]
fn scaling_a_resized_layout_keeps_shared_edges_and_has_no_rounding_gaps() {
    let area = Rect::new(3, 4, 121, 43);
    let current = Rect::new(7, 9, 173, 59);
    let original = geometry::tiled(area, Layout::Commander, 3);
    let resized = geometry::resize_split(
        &original,
        Split {
            axis: SplitAxis::Columns,
            position: 75,
        },
        10,
    );

    let scaled: Vec<_> = resized
        .iter()
        .map(|rect| geometry::scale_rect(*rect, area, current))
        .collect();

    assert_eq!(scaled[0].right(), scaled[1].x);
    assert_eq!(scaled[0].right(), scaled[2].x);
    assert_eq!(scaled[1].bottom(), scaled[2].y);

    let coverage: u32 = scaled
        .iter()
        .map(|rect| u32::from(rect.width) * u32::from(rect.height))
        .sum();

    assert_eq!(
        coverage,
        u32::from(current.width) * u32::from(current.height)
    );

    let rect = Rect::new(5, 5, 50, 20);
    assert_eq!(
        geometry::scale_rect(rect, Rect::default(), Rect::new(0, 0, 100, 40)),
        rect
    );
    assert_eq!(
        geometry::scale_rect(area, area, Rect::default()),
        Rect::default()
    );
}
