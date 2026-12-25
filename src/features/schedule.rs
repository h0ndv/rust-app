use chrono::Datelike;
use contracts::ScheduleEventDto;
use dioxus::prelude::*;

use crate::components::{EmptyNote, ErrorNote, Loading, Screen};
use crate::course::course_name;
use crate::format::weekdays;
use crate::i18n::{Language, resolve_language, t};
use crate::state::use_app;
use crate::timetable::{merge_blocks, minutes, time_range};

fn active_language() -> Language {
    resolve_language(&rust_i18n::locale())
}

/// Height the week aims for, and the limits that keep a short class readable
/// and a long day from growing without end. In pixels.
const WEEK_HEIGHT: f64 = 540.0;
const MINUTE_HEIGHT: (f64, f64) = (0.95, 1.7);

struct BlockView {
    id: String,
    title: String,
    tooltip: String,
    time: String,
    room: String,
    instructor: Option<String>,
    /// Custom properties with its place on the grid.
    style: String,
}

struct DayView {
    number: usize,
    label: String,
    blocks: Vec<BlockView>,
}

struct WeekView {
    days: Vec<DayView>,
    /// Height of the grid, or `None` when a block has no usable time: then no
    /// block can be placed and each day is a plain list.
    height: Option<f64>,
}

fn span_of(event: &ScheduleEventDto) -> Option<(u32, u32)> {
    let start = minutes(event.start.as_deref()?)?;
    let end = minutes(event.end.as_deref()?)?;
    (end > start).then_some((start, end))
}

/// Puts blocks that overlap side by side: the lane of each one, and how many
/// lanes the day needs.
fn lanes(blocks: &[ScheduleEventDto]) -> (Vec<usize>, usize) {
    let mut ends: Vec<u32> = Vec::new();
    let lanes = blocks
        .iter()
        .map(|block| {
            let (start, end) = span_of(block).unwrap_or_default();
            match ends.iter().position(|busy| *busy <= start) {
                Some(lane) => {
                    ends[lane] = end;
                    lane
                }
                None => {
                    ends.push(end);
                    ends.len() - 1
                }
            }
        })
        .collect();
    (lanes, ends.len().max(1))
}

/// Resolves the copy, the order and the geometry before RSX, so the markup only
/// displays strings. Days outside 1..=7 have no column, and the weekend has one
/// only when it has classes.
fn week_view(events: Vec<ScheduleEventDto>, language: Language) -> WeekView {
    let events: Vec<ScheduleEventDto> = merge_blocks(events)
        .into_iter()
        .filter(|event| event.day.is_some_and(|day| (1..=7).contains(&day)))
        .collect();

    let spans: Option<Vec<(u32, u32)>> = events.iter().map(span_of).collect();
    let bounds = spans.and_then(|spans| {
        let start = spans.iter().map(|(start, _)| *start).min()?;
        let end = spans.iter().map(|(_, end)| *end).max()?;
        Some((start, f64::from(end - start)))
    });
    let scale = bounds.map_or(1.0, |(_, length)| {
        (WEEK_HEIGHT / length).clamp(MINUTE_HEIGHT.0, MINUTE_HEIGHT.1)
    });

    let mut by_day: [Vec<ScheduleEventDto>; 7] = std::array::from_fn(|_| Vec::new());
    for event in events {
        by_day[(event.day.unwrap_or(1) - 1) as usize].push(event);
    }

    let class_fallback = t("schedule.classFallback");
    let no_room = t("schedule.noRoom");
    let days = weekdays(language)
        .into_iter()
        .zip(by_day)
        .enumerate()
        .filter(|(index, (_, blocks))| *index < 5 || !blocks.is_empty())
        .map(|(index, (label, blocks))| {
            let (lanes, lane_count) = lanes(&blocks);
            let blocks = blocks
                .into_iter()
                .zip(lanes)
                .map(|(block, lane)| {
                    let style = match (bounds, span_of(&block)) {
                        (Some((first, _)), Some((start, end))) => format!(
                            "--top:{:.0}px;--height:{:.0}px;--left:{:.2}%;--width:{:.2}%",
                            f64::from(start - first) * scale,
                            f64::from(end - start) * scale - 4.0,
                            100.0 * lane as f64 / lane_count as f64,
                            100.0 / lane_count as f64,
                        ),
                        _ => String::new(),
                    };
                    let name = course_name(&block.title);
                    let time = time_range(&block);
                    let room = block.room.unwrap_or_else(|| no_room.clone());

                    BlockView {
                        id: block.id,
                        tooltip: [name.full.as_str(), time.as_str(), room.as_str()]
                            .into_iter()
                            .chain(block.instructor.as_deref())
                            .filter(|part| !part.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · "),
                        title: if name.short.is_empty() {
                            class_fallback.clone()
                        } else {
                            name.short
                        },
                        time,
                        room,
                        instructor: block.instructor,
                        style,
                    }
                })
                .collect();

            DayView {
                number: index + 1,
                label,
                blocks,
            }
        })
        .collect();

    WeekView {
        days,
        height: bounds.map(|(_, length)| length * scale),
    }
}

/// `today` is the weekday to mark, 1 = Monday.
#[component]
pub fn ScheduleView(events: Vec<ScheduleEventDto>, #[props(default)] today: usize) -> Element {
    if events.is_empty() {
        return rsx! {
            EmptyNote { "{t(\"schedule.empty\")}" }
        };
    }

    let WeekView { days, height } = week_view(events, active_language());
    let grid = match days.len() {
        5 => "-mx-6 grid gap-3 lg:grid-cols-5",
        6 => "-mx-6 grid gap-3 lg:grid-cols-6",
        _ => "-mx-6 grid gap-3 lg:grid-cols-7",
    };
    // Narrow windows stack the days, so the place on the grid only applies
    // from `lg` up.
    let column = if height.is_some() {
        "relative flex flex-col gap-2 lg:block lg:h-(--day)"
    } else {
        "flex flex-col gap-2"
    };
    let place = if height.is_some() {
        "lg:absolute lg:top-(--top) lg:left-(--left) lg:h-(--height) lg:w-(--width)"
    } else {
        ""
    };

    rsx! {
        div { class: grid, style: "--day:{height.unwrap_or_default():.0}px",
            for day in days {
                section {
                    key: "{day.number}",
                    class: "flex min-w-0 flex-col gap-3 rounded-2xl bg-card px-2.5 py-3.5",
                    aria_current: (day.number == today).then_some("date"),
                    h3 {
                        class: if day.number == today {
                            "px-1 font-semibold text-link first-letter:uppercase"
                        } else {
                            "px-1 font-semibold first-letter:uppercase"
                        },
                        "{day.label}"
                    }
                    if day.blocks.is_empty() {
                        span { class: "px-1 text-xs text-muted-foreground",
                            "{t(\"schedule.noClasses\")}"
                        }
                    } else {
                        div { class: column,
                            for block in day.blocks {
                                article {
                                    key: "{block.id}",
                                    class: if day.number == today {
                                        "flex flex-col overflow-hidden rounded-lg border border-link/40 bg-link/10 px-2.5 py-1.5 text-xs text-secondary-foreground {place}"
                                    } else {
                                        "flex flex-col overflow-hidden rounded-lg border border-border bg-background px-2.5 py-1.5 text-xs text-secondary-foreground {place}"
                                    },
                                    style: block.style,
                                    title: block.tooltip,
                                    span { class: "text-[13px]/[18px] font-semibold text-foreground",
                                        "{block.title}"
                                    }
                                    span { "{block.time}" }
                                    span { "{block.room}" }
                                    if let Some(instructor) = block.instructor {
                                        span { class: "lg:hidden", "{instructor}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ScheduleScreen() -> Element {
    let app = use_app();
    let api = app.api.clone();
    let data_version = app.data_version;

    let mut schedule = use_resource(move || {
        let _ = data_version();
        let api = api.clone();
        async move { api.get_schedule().await }
    });

    let body = match schedule.cloned() {
        Some(Ok(events)) => rsx! {
            ScheduleView {
                events,
                today: chrono::Local::now().weekday().number_from_monday() as usize,
            }
        },
        Some(Err(error)) => {
            rsx! { ErrorNote { kind: error.kind, on_retry: move |_| schedule.restart() } }
        }
        None => rsx! { Loading {} },
    };

    rsx! {
        Screen { title: t("schedule.title"), subtitle: t("schedule.subtitle"),
            {body}
        }
    }
}
