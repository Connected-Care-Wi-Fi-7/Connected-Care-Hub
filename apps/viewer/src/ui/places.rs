//! Plain words for where and when something happened (#113).

use super::Feed;
use crate::alarms::{Alarm, Source};

/// Where an alert happened, by zone name. A zone alert carries its zone. A
/// possible fall does not, so use the person's position at that moment.
pub(super) fn of_alarm(feed: &Feed, alarm: &Alarm) -> Option<String> {
    let Source::Pipeline(alert) = &alarm.source else {
        return None;
    };
    if let Some(id) = alert.zone_id {
        let name = feed.overlay.zone_name(id).map(str::to_owned);
        return Some(name.unwrap_or_else(|| format!("Zone {id}")));
    }
    let trails = &feed.trails;
    let trail = match alert.track_id {
        Some(id) => trails.active.get(&id),
        // Without a track ID, only a person who is alone can be meant.
        None => trails
            .active
            .values()
            .next()
            .filter(|_| trails.active.len() == 1),
    };
    let point = trail
        .map(|trail| trail.latest)
        .or_else(|| trails.held_position())?;
    let zone = feed.overlay.zone_at(feed.room.project_position(point))?;
    Some(zone.to_owned())
}

/// How long ago something happened, from seconds.
pub(super) fn ago(seconds: f64) -> String {
    // A negative or invalid age becomes zero.
    let seconds = seconds.max(0.0) as u64;
    match seconds {
        0..5 => "just now".into(),
        5..60 => format!("{seconds} s ago"),
        60..3600 => format!("{} min ago", seconds / 60),
        _ => format!("{} h ago", seconds / 3600),
    }
}

/// Starts a line with a capital: "Just now".
pub(super) fn sentence(text: String) -> String {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => text,
    }
}

/// "Bed · 12 s ago" or "Just now", leaving out what is not known.
pub(super) fn where_and_when(alarm: &Alarm, now: f64) -> String {
    let when = alarm.received.map(|at| ago(now - at));
    let parts = [alarm.place.clone(), when];
    sentence(parts.into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

#[cfg(test)]
mod tests {
    use super::{ago, sentence};

    #[test]
    fn a_line_starts_with_a_capital() {
        assert_eq!(sentence(ago(0.0)), "Just now");
        assert_eq!(sentence("12 s ago".into()), "12 s ago");
        assert_eq!(sentence(String::new()), "");
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        for (seconds, text) in [
            (-3.0, "just now"),
            (f64::NAN, "just now"),
            (4.9, "just now"),
            (12.0, "12 s ago"),
            (59.9, "59 s ago"),
            (60.0, "1 min ago"),
            (3599.0, "59 min ago"),
            (7300.0, "2 h ago"),
        ] {
            assert_eq!(ago(seconds), text);
        }
    }
}
