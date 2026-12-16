use performous_core::playlist::{Action, Schedule, Viewer, covers};

#[test]
fn navigation_cancels_the_countdown_and_button_takes_precedence() {
    use performous_core::input::ffi::{NavButton, NavMenu};
    for (button, dir, overlay, expected) in [
        (NavButton::CANCEL, NavMenu::B_NEXT, true, Action::Close),
        (NavButton::CANCEL, NavMenu::A_PREV, false, Action::Options),
        (NavButton::PAUSE, NavMenu::B_NEXT, false, Action::Pause),
        (NavButton::START, NavMenu::A_PREV, true, Action::Activate),
        (NavButton::NONE, NavMenu::A_PREV, true, Action::Previous),
        (NavButton::NONE, NavMenu::B_NEXT, false, Action::Next),
        (NavButton::NONE, NavMenu::NONE, false, Action::Idle),
    ] {
        let mut screen = Viewer::default();
        assert!(!screen.timed_out(0.001));
        assert!(screen.timed_out(0.0));
        assert_eq!(screen.handle(button, dir, overlay), expected);
        assert!(!screen.timed_out(0.0));
    }
}

#[test]
fn timestamps_truncate_at_display_time_and_wrap_at_midnight() {
    let mut time = Schedule::default();
    assert_eq!(time.caption(1, "", "", 45.5, 15), "#1:  -  +00:00:00");
    assert_eq!(time.caption(2, "A", "B", 59.5, 15), "#2: A - B +00:01:00");
    assert_eq!(
        time.caption(3, "A", "BC", 86400.0, 0),
        "#3: A - BC +00:02:15"
    );
    assert_eq!(
        time.caption(4, "A", "Bé", 0.0, 0),
        "#4: A - Bé +00:02:15                           >"
    );
    assert_eq!(time.caption(5, "A", "B", 0.0, 0), "#5: A - B +00:02:15");
}

#[test]
fn invalid_duration_does_not_spoil_later_entries() {
    let mut time = Schedule::default();
    for invalid in [f64::NAN, -5.0, f64::INFINITY] {
        time.caption(1, "", "", invalid, 15);
    }
    assert_eq!(time.caption(4, "", "", 0.0, 0), "#4:  -  +00:00:45");
}

#[test]
fn cover_positions_stay_fixed_as_queue_grows() {
    for len in [0, 1, 7, 9, 10, usize::MAX] {
        let result = covers(len);
        assert_eq!(result.count, len.min(9));
        for (i, &x) in result.x[..result.count].iter().enumerate() {
            assert_eq!(x, -0.4_f32 + 0.9 * (i as f32 / 9.0));
        }
    }
}

#[test]
fn playlist_popup_choices_and_move_targets_follow_the_displayed_row() {
    use performous_core::{
        input::ffi::{NavButton as B, NavMenu as M},
        playlist::{Choice as C, Effect as E, list},
    };
    for (row, choices) in [
        (0, vec![C::Start, C::Remove, C::MoveDown, C::Back]),
        (
            1,
            vec![C::PlayFirst, C::Remove, C::MoveUp, C::MoveDown, C::Back],
        ),
        (2, vec![C::PlayFirst, C::Remove, C::MoveUp, C::Back]),
        (3, vec![C::Continue, C::Add, C::Shuffle, C::Clear, C::Back]),
    ] {
        for (i, &item) in choices.iter().enumerate() {
            let mut view = list();
            view.rebuild(vec![
                "One".into(),
                "Two".into(),
                "Three".into(),
                "More".into(),
            ]);
            for _ in 0..row {
                view.navigate(B::NONE, M::B_NEXT, 3);
            }
            assert_eq!(view.selected(), row);
            assert_eq!(view.navigate(B::START, M::NONE, 3).effect, E::Show);
            assert_eq!(view.choices(), choices);
            for _ in 0..i {
                view.navigate(B::NONE, M::A_NEXT, 3);
            }
            let action = view.navigate(B::START, M::NONE, 3);
            let expected = match item {
                C::Start | C::PlayFirst => E::Play,
                C::Continue => E::PlayNext,
                C::Remove => E::Remove,
                C::MoveUp | C::MoveDown => E::Swap,
                C::Add => E::Browse,
                C::Shuffle => E::Shuffle,
                C::Clear => E::Clear,
                C::Back => E::Idle,
                _ => unreachable!(),
            };
            assert_eq!(action.effect, expected);
            if row != 3 {
                assert_eq!(action.index, row);
            }
            if item == C::MoveUp {
                assert_eq!(action.other, row - 1);
            }
            if item == C::MoveDown {
                assert_eq!(action.other, row + 1);
            }
            assert_eq!(
                view.choices().is_empty(),
                !matches!(expected, E::Play | E::PlayNext)
            );
        }
    }
}

#[test]
fn playlist_rebuild_resets_underlying_selection_only() {
    use performous_core::{
        input::ffi::{NavButton as B, NavMenu as M},
        playlist::{Choice as C, Effect as E, list},
    };
    let mut view = list();
    view.rebuild((0..12).map(|i| i.to_string()).collect());
    for _ in 0..9 {
        view.navigate(B::NONE, M::A_NEXT, 11);
    }
    let layout = view.layout();
    assert_eq!(layout.count, 7);
    assert_eq!(layout.rows[0].index, 5);
    assert!(layout.rows[4].selected);
    view.navigate(B::START, M::NONE, 11);
    view.navigate(B::NONE, M::A_NEXT, 11);
    view.rebuild(vec!["More".into()]);
    assert_eq!(view.layout().count, 1);
    assert_eq!(view.choices()[view.selected() as usize], C::Remove);
    let stale = view.navigate(B::START, M::NONE, 0);
    assert_eq!((stale.effect, stale.index), (E::Remove, 9));
    assert_eq!(view.selected(), 0);
    view.navigate(B::CANCEL, M::NONE, 0);
    assert_eq!(view.choices().first(), Some(&C::Continue));
    view.navigate(B::CANCEL, M::NONE, 0);
    assert!(view.choices().is_empty());
}

#[test]
fn stale_play_requests_keep_the_popup_until_the_player_backs_out() {
    use performous_core::{
        input::ffi::{NavButton as B, NavMenu as M},
        playlist::{Update, list, new_queue},
    };
    let mut list = list();
    let queue = new_queue();
    list.rebuild(vec!["First".into(), "Options".into()]);
    assert_eq!(
        queue.dispatch(&mut list, B::START, M::NONE).update,
        Update::Show
    );
    let stale = queue.dispatch(&mut list, B::START, M::NONE);
    assert_eq!(stale.update, Update::Idle);
    assert!(stale.song.is_null());
    assert!(!stale.changed);
    assert!(!list.choices().is_empty());
    assert_eq!(
        queue.dispatch(&mut list, B::CANCEL, M::NONE).update,
        Update::Idle
    );
    assert!(list.choices().is_empty());
}

mod queue {
    use cxx::SharedPtr;
    use performous_core::{
        input::ffi::{NavButton as B, NavMenu as M},
        library::empty_chart,
        playlist::{Queue, Update, list, new_queue},
    };

    fn filled(size: i32) -> Box<Queue> {
        let queue = new_queue();
        for index in 0..size {
            queue.push(SharedPtr::new(empty_chart(index)));
        }
        queue
    }

    #[test]
    fn out_of_range_indices_are_ignored() {
        let queue = filled(2);
        let frame = queue.snapshot();
        assert!(!queue.remove(4_000_000_000));
        assert!(!queue.remove(2));
        queue.swap(0, 7);
        queue.move_song(9, 0);
        queue.move_song(0, 9);
        assert!(queue.take(2).is_null());
        assert_eq!(queue.size(), 2);
        assert_eq!(frame.items().as_ptr(), queue.snapshot().items().as_ptr());
    }

    #[test]
    fn valid_indices_swap_remove_and_take_the_same_live_chart() {
        let queue = filled(3);
        let old = queue.snapshot();
        queue.swap(0, 2);
        let new = queue.snapshot();
        assert_eq!(new.items()[0].song.as_ptr(), old.items()[2].song.as_ptr());
        assert_eq!(new.items()[2].song.as_ptr(), old.items()[0].song.as_ptr());
        assert!(queue.remove(1));
        assert_eq!(queue.size(), 2);
        assert_eq!(queue.take(0).as_ptr(), old.items()[2].song.as_ptr());
        assert_eq!(queue.size(), 1);
    }

    #[test]
    fn concurrent_edits_leave_the_current_frame_intact() {
        let queue = filled(4);
        let frame = queue.snapshot();
        assert_eq!(queue.snapshot().items().as_ptr(), frame.items().as_ptr());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                queue.move_song(3, 0);
                assert_eq!(queue.take(0).as_ptr(), frame.items()[3].song.as_ptr());
                queue.move_song(0, 2);
                assert_eq!(queue.take(0).as_ptr(), frame.items()[1].song.as_ptr());
                queue.clear();
                queue.notify_edit();
            });
            assert_eq!(frame.items().len(), 4);
        });
        assert!(queue.take_edit());
        assert!(!queue.take_edit());
        assert!(queue.empty());
        assert!(queue.take(0).is_null());
        assert_eq!(frame.items().len(), 4);
        assert!(!frame.items()[0].song.is_null());
    }

    #[test]
    fn popup_moves_removes_and_plays_from_the_live_queue() {
        let queue = filled(2);
        let mut viewer = list();
        let rebuild = |viewer: &mut performous_core::playlist::List| {
            let frame = queue.snapshot();
            let mut rows: Vec<_> = frame
                .items()
                .iter()
                .map(|row| row.song.info.title.clone())
                .collect();
            rows.push("More".into());
            viewer.rebuild(rows);
        };
        let original = queue.snapshot();
        rebuild(&mut viewer);
        assert_eq!(
            queue.dispatch(&mut viewer, B::START, M::NONE).update,
            Update::Show
        );
        for _ in 0..2 {
            queue.dispatch(&mut viewer, B::NONE, M::A_NEXT);
        }
        assert_eq!(queue.snapshot().items().as_ptr(), original.items().as_ptr());
        assert_eq!(
            queue.dispatch(&mut viewer, B::START, M::NONE).update,
            Update::Rebuild
        );
        let moved = queue.snapshot();
        assert_eq!(
            moved.items()[0].song.as_ptr(),
            original.items()[1].song.as_ptr()
        );
        assert_eq!(
            moved.items()[1].song.as_ptr(),
            original.items()[0].song.as_ptr()
        );
        rebuild(&mut viewer);
        assert_eq!(
            queue.dispatch(&mut viewer, B::START, M::NONE).update,
            Update::Show
        );
        queue.dispatch(&mut viewer, B::NONE, M::A_NEXT);
        assert_eq!(
            queue.dispatch(&mut viewer, B::START, M::NONE).update,
            Update::Rebuild
        );
        assert_eq!(queue.snapshot().items().len(), 1);
        assert_eq!(
            queue.snapshot().items()[0].song.as_ptr(),
            original.items()[0].song.as_ptr()
        );
        rebuild(&mut viewer);
        assert_eq!(
            queue.dispatch(&mut viewer, B::START, M::NONE).update,
            Update::Show
        );
        let play = queue.dispatch(&mut viewer, B::START, M::NONE);
        assert_eq!(play.update, Update::Play);
        assert_eq!(play.song.as_ptr(), original.items()[0].song.as_ptr());
        assert!(queue.empty());
        assert_eq!(original.items().len(), 2);
        assert_eq!(moved.items().len(), 2);
    }

    #[test]
    fn shuffle_preserves_live_charts_and_invalidates_only_the_cached_view() {
        let queue = filled(64);
        let before = queue.snapshot();
        queue.shuffle().unwrap();
        let after = queue.snapshot();
        assert_ne!(before.items().as_ptr(), after.items().as_ptr());
        let mut indices: Vec<_> = after
            .items()
            .iter()
            .map(|row| row.song.random_index)
            .collect();
        indices.sort_unstable();
        assert!(indices.into_iter().eq(0..64));
    }
}
