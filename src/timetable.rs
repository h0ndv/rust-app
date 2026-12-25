//! Class blocks as a student reads them. Banner cuts one class into several
//! blocks with a short break between them.

use contracts::ScheduleEventDto;

/// A break up to this many minutes does not split a class.
const BREAK_MINUTES: u32 = 15;

/// Minutes since midnight of `HH:MM`.
pub fn minutes(time: &str) -> Option<u32> {
    let (hours, minutes) = time.split_once(':')?;
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

fn continues(previous: &ScheduleEventDto, next: &ScheduleEventDto) -> bool {
    let end = previous.end.as_deref().and_then(minutes);
    let start = next.start.as_deref().and_then(minutes);
    let (Some(end), Some(start)) = (end, start) else {
        return false;
    };

    previous.day == next.day
        && previous.title == next.title
        && previous.room == next.room
        && start >= end
        && start - end <= BREAK_MINUTES
}

/// Sorts by day and start, then joins the blocks of one class.
pub fn merge_blocks(mut events: Vec<ScheduleEventDto>) -> Vec<ScheduleEventDto> {
    events.sort_by(|a, b| (a.day, &a.start).cmp(&(b.day, &b.start)));

    let mut merged: Vec<ScheduleEventDto> = Vec::with_capacity(events.len());
    for event in events {
        match merged.last_mut() {
            Some(previous) if continues(previous, &event) => previous.end = event.end,
            _ => merged.push(event),
        }
    }
    merged
}

/// `18:40 – 20:00`.
pub fn time_range(event: &ScheduleEventDto) -> String {
    format!(
        "{} – {}",
        event.start.as_deref().unwrap_or_default(),
        event.end.as_deref().unwrap_or_default()
    )
}
