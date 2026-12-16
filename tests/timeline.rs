use performous_core::charts::{Seek, ffi::Section, timeline};

#[test]
fn preview_probes_only_when_needed_and_remembers_fallbacks() {
    for (band, preview, duration, probe, expected) in [
        (true, f64::NAN, 0.0, false, 5.0),
        (true, 0.0, 100.0, false, 0.0),
        (false, -1.0, 0.0, false, -1.0),
        (false, f64::NAN, 0.99, true, 5.0),
        (false, f64::NAN, 1.0, false, 5.0),
        (false, f64::NAN, 49.999, false, 5.0),
        (false, f64::NAN, 50.0, false, 30.0),
    ] {
        let mut chart = performous_core::library::empty_chart(0);
        if band {
            chart.format = performous_core::charts::ffi::Format::Ini;
        }
        chart.timeline.preview = preview;
        chart.set_cached_duration(duration);
        assert_eq!(chart.needs_preview_duration(), probe);
        assert_eq!(chart.timeline.preview_start(band, duration), expected);
        assert!(!chart.needs_preview_duration());
        assert_eq!(chart.timeline.preview_start(false, 240.0), expected);
    }
}

#[test]
fn section_seek_keeps_file_order_and_timer_waits_an_extra_second() {
    let mut song = timeline();
    for (begin, name) in [(0.0, "Intro"), (58.0, "Refrão"), (10.0, "Solo")] {
        song.sections.push(Section {
            begin,
            name: name.into(),
        });
    }
    for (time, forward, absolute, seconds) in [
        (0.0, true, true, 58.0),
        (58.0, true, false, 5.0),
        (1.0, false, false, -5.0),
        (11.0, false, true, 0.0),
        (70.0, false, true, 10.0),
    ] {
        let target = match song.seek(time, forward) {
            Seek::Section(section) => (true, section.begin),
            Seek::Relative(offset) => (false, offset),
        };
        assert_eq!(target, (absolute, seconds));
    }
    song.sections.pop();
    assert_eq!(song.clock_text(2), "00:02");
    assert_eq!(song.clock_text(60), "01:00 - Intro");
    assert_eq!(song.clock_text(61), "01:01 - Refrão");
    assert_eq!(song.clock_text(6001), "100:01 - Refrão");
}
