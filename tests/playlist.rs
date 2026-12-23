use performous::playlist::{Action, Schedule, Viewer, covers};

#[test]
fn navigation_cancels_the_countdown_and_button_takes_precedence() {
    use performous::input::types::{NavButton, NavMenu};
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
fn elapsed_time_keeps_complete_days() {
    let mut time = Schedule::default();
    assert_eq!(time.caption(1, "", "", 45.5, 15), "#1:  -  +00:00:00");
    assert_eq!(time.caption(2, "A", "B", 59.5, 15), "#2: A - B +00:01:00");
    assert_eq!(
        time.caption(3, "A", "BC", 86400.0, 0),
        "#3: A - BC +00:02:15"
    );
    assert_eq!(time.caption(4, "A", "Bé", 0.0, 0), "#4: A - Bé +24:02:15");
    assert_eq!(time.caption(5, "A", "B", 0.0, 0), "#5: A - B +24:02:15");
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
    use performous::{
        input::types::{NavButton as B, NavMenu as M},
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
            let songs = queue::filled(3).snapshot();
            let id = songs.items().get(row as usize).map(|row| row.id);
            view.rebuild(
                vec!["One".into(), "Two".into(), "Three".into(), "More".into()],
                songs,
            );
            for _ in 0..row {
                view.navigate(B::NONE, M::B_NEXT);
            }
            assert_eq!(view.selected(), row);
            assert_eq!(view.navigate(B::START, M::NONE), E::Show);
            assert_eq!(view.choices(), choices);
            for _ in 0..i {
                view.navigate(B::NONE, M::A_NEXT);
            }
            let action = view.navigate(B::START, M::NONE);
            let expected = match item {
                C::Start | C::PlayFirst => E::Play(id.unwrap()),
                C::Continue => E::PlayNext,
                C::Remove => E::Remove(id.unwrap()),
                C::MoveUp => E::MoveUp(id.unwrap()),
                C::MoveDown => E::MoveDown(id.unwrap()),
                C::Add => E::Browse,
                C::Shuffle => E::Shuffle,
                C::Clear => E::Clear,
                C::Back => E::Idle,
            };
            assert_eq!(action, expected);
            assert!(view.choices().is_empty());
        }
    }
}

#[test]
fn playlist_rebuild_resets_underlying_selection_only() {
    use performous::{
        input::types::{NavButton as B, NavMenu as M},
        playlist::{Choice as C, Effect as E, list},
    };
    let mut view = list();
    let songs = queue::filled(11).snapshot();
    let target = songs.items()[9].id;
    view.rebuild((0..12).map(|i| i.to_string()).collect(), songs);
    for _ in 0..9 {
        view.navigate(B::NONE, M::A_NEXT);
    }
    let layout = view.layout();
    assert_eq!(layout.count, 7);
    assert_eq!(layout.rows[0].index, 5);
    assert!(layout.rows[4].selected);
    view.navigate(B::START, M::NONE);
    view.navigate(B::NONE, M::A_NEXT);
    view.rebuild(vec!["More".into()], Default::default());
    assert_eq!(view.layout().count, 1);
    assert_eq!(view.choices()[view.selected() as usize], C::Remove);
    let stale = view.navigate(B::START, M::NONE);
    assert_eq!(stale, E::Remove(target));
    assert_eq!(view.selected(), 0);
    view.navigate(B::CANCEL, M::NONE);
    assert_eq!(view.choices().first(), Some(&C::Continue));
    view.navigate(B::CANCEL, M::NONE);
    assert!(view.choices().is_empty());
}

#[test]
fn replacing_a_request_with_the_same_song_does_not_redirect_a_popup() {
    use performous::{
        input::types::{NavButton as B, NavMenu as M},
        playlist::{Update, list},
    };
    let mut list = list();
    let queue = queue::filled(1);
    list.rebuild(vec!["First".into(), "Options".into()], queue.snapshot());
    queue.dispatch(&mut list, B::START, M::NONE);
    queue.push(queue.take(0));
    let stale = queue.dispatch(&mut list, B::START, M::NONE);
    assert_eq!(stale.update, Update::Rebuild);
    assert!(stale.song.is_null());
    assert!(!stale.changed);
    assert!(list.choices().is_empty());
    assert_eq!(queue.size(), 1);
}

mod queue {
    use performous::library::Song;
    use performous::{
        input::types::{NavButton as B, NavMenu as M},
        library::empty_chart,
        playlist::{Queue, Update, list, new_queue},
    };

    pub(super) fn filled(size: i32) -> Box<Queue> {
        let queue = new_queue();
        for index in 0..size {
            queue.push(Song::new(empty_chart(index)));
        }
        queue
    }

    #[test]
    fn popup_targets_follow_the_request_after_a_remote_removal() {
        for choice in 0..=3 {
            let queue = filled(3);
            let mut view = list();
            let original = queue.snapshot();
            view.rebuild(
                ["A", "B", "C", "More"].map(String::from).to_vec(),
                queue.snapshot(),
            );
            queue.dispatch(&mut view, B::NONE, M::B_NEXT);
            queue.dispatch(&mut view, B::START, M::NONE);
            for _ in 0..choice {
                queue.dispatch(&mut view, B::NONE, M::A_NEXT);
            }
            assert!(queue.remove(0));
            view.rebuild(
                ["B", "C", "More"].map(String::from).to_vec(),
                queue.snapshot(),
            );
            let result = queue.dispatch(&mut view, B::START, M::NONE);
            let b = &original.items()[1].song;
            let c = &original.items()[2].song;
            assert_eq!(result.changed, choice != 2);
            match choice {
                0 => assert!(result.song.same(b)),
                1 => assert_eq!(queue.size(), 1),
                2 => assert!(queue.take(0).same(b)), // Already at the top.
                _ => assert!(queue.take(1).same(b)),
            }
            assert!(queue.take(0).same(c));
        }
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
        assert!(new.items()[0].song.same(&old.items()[2].song));
        assert!(new.items()[2].song.same(&old.items()[0].song));
        assert!(queue.remove(1));
        assert_eq!(queue.size(), 2);
        assert!(queue.take(0).same(&old.items()[2].song));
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
                assert!(queue.take(0).same(&frame.items()[3].song));
                queue.move_song(0, 2);
                assert!(queue.take(0).same(&frame.items()[1].song));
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
        let rebuild = |viewer: &mut performous::playlist::List| {
            let frame = queue.snapshot();
            let mut rows: Vec<_> = frame
                .items()
                .iter()
                .map(|row| row.song.read().unwrap().info.title.clone())
                .collect();
            rows.push("More".into());
            viewer.rebuild(rows, frame);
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
        assert!(moved.items()[0].song.same(&original.items()[1].song));
        assert!(moved.items()[1].song.same(&original.items()[0].song));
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
        assert!(
            queue.snapshot().items()[0]
                .song
                .same(&original.items()[0].song)
        );
        rebuild(&mut viewer);
        assert_eq!(
            queue.dispatch(&mut viewer, B::START, M::NONE).update,
            Update::Show
        );
        let play = queue.dispatch(&mut viewer, B::START, M::NONE);
        assert_eq!(play.update, Update::Play);
        assert!(play.song.same(&original.items()[0].song));
        assert!(queue.empty());
        assert_eq!(original.items().len(), 2);
        assert_eq!(moved.items().len(), 2);
    }

    #[test]
    fn shuffle_preserves_live_charts_and_invalidates_only_the_cached_view() {
        let queue = filled(64);
        let before = queue.snapshot();
        queue.shuffle();
        let after = queue.snapshot();
        assert_ne!(before.items().as_ptr(), after.items().as_ptr());
        let mut indices: Vec<_> = after
            .items()
            .iter()
            .map(|row| row.song.read().unwrap().random_index)
            .collect();
        indices.sort_unstable();
        assert!(indices.into_iter().eq(0..64));
    }
}
