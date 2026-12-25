//! Redrawn after Pixelarticons by Gerrit Halfmann, MIT; the licence is in
//! `assets/licenses/pixelarticons.txt`.
//!
//! The originals use a grid of 24, and at 16 px each line falls on 1.33 pixels
//! and blurs. These use a grid of 16 with lines of one pixel: keep the size at
//! 16 px, or a multiple of it.

use dioxus::prelude::*;

fn icon(class: &str, path: &'static str) -> Element {
    rsx! {
        svg {
            class: "size-4 shrink-0 {class}",
            xmlns: "http://www.w3.org/2000/svg",
            view_box: "0 0 16 16",
            fill: "currentColor",
            "aria-hidden": "true",
            path { d: path }
        }
    }
}

pub fn home(class: &str) -> Element {
    icon(
        class,
        "M7 1h2v1h-2zM6 2h1v1h-1zM9 2h1v1h-1zM5 3h1v1h-1zM10 3h1v1h-1zM4 4h1v1h-1zM11 4h1v1h-1zM3 5h1v10h-1zM12 5h1v10h-1zM2 6h1v1h-1zM13 6h1v1h-1zM1 7h1v1h-1zM14 7h1v1h-1zM6 10h1v5h-1zM7 10h2v1h-2zM9 10h1v5h-1zM4 14h2v1h-2zM10 14h2v1h-2z",
    )
}

pub fn book_open(class: &str) -> Element {
    icon(
        class,
        "M3 2h5v1h-5zM9 2h5v1h-5zM2 3h1v10h-1zM8 3h1v11h-1zM14 3h1v10h-1zM10 5h3v1h-3zM10 7h3v1h-3zM3 12h5v1h-5zM9 12h5v1h-5z",
    )
}

pub fn checklist(class: &str) -> Element {
    icon(
        class,
        "M13 2h1v1h-1zM12 3h1v1h-1zM1 4h6v1h-6zM9 4h1v1h-1zM11 4h1v1h-1zM10 5h1v1h-1zM9 9h1v1h-1zM13 9h1v1h-1zM10 10h1v1h-1zM12 10h1v1h-1zM1 11h6v1h-6zM11 11h1v1h-1zM10 12h1v1h-1zM12 12h1v1h-1zM9 13h1v1h-1zM13 13h1v1h-1z",
    )
}

pub fn folder(class: &str) -> Element {
    icon(
        class,
        "M2 2h5v1h-5zM1 3h1v10h-1zM7 3h1v1h-1zM8 4h6v1h-6zM14 5h1v8h-1zM2 13h12v1h-12z",
    )
}

pub fn chart_bar(class: &str) -> Element {
    icon(
        class,
        "M7 2h1v12h-1zM8 2h1v12h-1zM12 6h1v8h-1zM13 6h1v8h-1zM2 9h1v5h-1zM3 9h1v5h-1z",
    )
}

pub fn calendar(class: &str) -> Element {
    icon(
        class,
        "M5 1h1v3h-1zM10 1h1v3h-1zM2 3h1v11h-1zM3 3h2v1h-2zM6 3h4v1h-4zM11 3h2v1h-2zM13 3h1v11h-1zM3 6h10v1h-10zM3 13h10v1h-10z",
    )
}

pub fn archive(class: &str) -> Element {
    icon(
        class,
        "M1 2h1v4h-1zM2 2h12v1h-12zM14 2h1v4h-1zM2 5h1v9h-1zM3 5h10v1h-10zM13 5h1v9h-1zM6 8h4v1h-4zM3 13h10v1h-10z",
    )
}

pub fn notes(class: &str) -> Element {
    icon(
        class,
        "M3 1h1v14h-1zM4 1h8v1h-8zM12 1h1v14h-1zM5 4h6v1h-6zM5 7h6v1h-6zM5 10h4v1h-4zM4 14h8v1h-8z",
    )
}

pub fn search(class: &str) -> Element {
    icon(
        class,
        "M4 1h4v1h-4zM3 2h1v1h-1zM8 2h1v1h-1zM2 3h1v1h-1zM9 3h1v1h-1zM1 4h1v4h-1zM10 4h1v4h-1zM2 8h1v1h-1zM9 8h1v1h-1zM3 9h1v1h-1zM8 9h2v1h-2zM4 10h4v1h-4zM10 10h1v1h-1zM11 11h1v1h-1zM12 12h1v1h-1zM13 13h1v1h-1zM14 14h1v1h-1z",
    )
}

pub fn sidebar(class: &str) -> Element {
    icon(
        class,
        "M1 3h1v10h-1zM2 3h3v1h-3zM5 3h1v10h-1zM6 3h8v1h-8zM14 3h1v10h-1zM2 12h3v1h-3zM6 12h8v1h-8z",
    )
}

pub fn sun(class: &str) -> Element {
    icon(
        class,
        "M8 1h1v1h-1zM8 2h1v1h-1zM3 3h1v1h-1zM13 3h1v1h-1zM7 5h3v1h-3zM6 6h1v1h-1zM10 6h1v1h-1zM5 7h1v3h-1zM11 7h1v3h-1zM1 8h2v1h-2zM14 8h2v1h-2zM6 10h1v1h-1zM10 10h1v1h-1zM7 11h3v1h-3zM3 13h1v1h-1zM13 13h1v1h-1zM8 14h1v1h-1zM8 15h1v1h-1z",
    )
}

pub fn moon(class: &str) -> Element {
    icon(
        class,
        "M6 2h3v1h-3zM4 3h2v1h-2zM7 3h1v1h-1zM3 4h1v1h-1zM6 4h1v4h-1zM3 5h1v1h-1zM2 6h1v4h-1zM7 8h1v1h-1zM13 8h1v3h-1zM8 9h1v1h-1zM12 9h1v1h-1zM3 10h1v1h-1zM9 10h3v1h-3zM3 11h1v1h-1zM12 11h1v1h-1zM4 12h2v1h-2zM10 12h2v1h-2zM6 13h4v1h-4z",
    )
}

pub fn sliders(class: &str) -> Element {
    icon(
        class,
        "M3 1h1v14h-1zM8 1h1v14h-1zM13 1h1v14h-1zM6 4h2v1h-2zM9 4h2v1h-2zM1 9h2v1h-2zM4 9h2v1h-2zM11 10h2v1h-2zM14 10h2v1h-2z",
    )
}

pub fn check(class: &str) -> Element {
    icon(
        class,
        "M13 3h2v1h-2zM12 4h2v1h-2zM11 5h2v1h-2zM10 6h2v1h-2zM9 7h2v1h-2zM2 8h2v1h-2zM8 8h2v1h-2zM3 9h2v1h-2zM7 9h2v1h-2zM4 10h4v1h-4zM5 11h2v1h-2z",
    )
}

pub fn circle(class: &str) -> Element {
    icon(
        class,
        "M5 2h6v1h-6zM4 3h1v1h-1zM11 3h1v1h-1zM3 4h1v1h-1zM12 4h1v1h-1zM2 5h1v6h-1zM13 5h1v6h-1zM3 11h1v1h-1zM12 11h1v1h-1zM4 12h1v1h-1zM11 12h1v1h-1zM5 13h6v1h-6z",
    )
}

pub fn loader(class: &str) -> Element {
    icon(
        class,
        "M7 1h1v4h-1zM8 1h1v4h-1zM3 3h1v1h-1zM12 3h1v1h-1zM4 4h1v1h-1zM11 4h1v1h-1zM1 7h4v1h-4zM11 7h4v1h-4zM1 8h4v1h-4zM11 8h4v1h-4zM4 11h1v1h-1zM7 11h1v4h-1zM8 11h1v4h-1zM11 11h1v1h-1zM3 12h1v1h-1zM12 12h1v1h-1z",
    )
}

pub fn x(class: &str) -> Element {
    icon(
        class,
        "M4 4h2v1h-2zM11 4h2v1h-2zM5 5h2v1h-2zM10 5h2v1h-2zM6 6h1v1h-1zM7 6h1v4h-1zM9 6h1v4h-1zM10 6h1v1h-1zM8 7h1v1h-1zM8 8h1v1h-1zM6 9h1v1h-1zM10 9h1v1h-1zM5 10h2v1h-2zM10 10h2v1h-2zM4 11h2v1h-2zM11 11h2v1h-2z",
    )
}

pub fn shield(class: &str) -> Element {
    icon(
        class,
        "M2 2h1v7h-1zM3 2h10v1h-10zM13 2h1v7h-1zM3 9h1v1h-1zM12 9h1v1h-1zM4 10h1v1h-1zM11 10h1v1h-1zM5 11h1v1h-1zM10 11h1v1h-1zM6 12h1v1h-1zM9 12h1v1h-1zM7 13h2v1h-2z",
    )
}

pub fn arrow_left(class: &str) -> Element {
    icon(
        class,
        "M7 4h1v1h-1zM6 5h1v1h-1zM5 6h1v1h-1zM4 7h1v3h-1zM3 8h1v1h-1zM5 8h9v1h-9zM5 10h1v1h-1zM6 11h1v1h-1zM7 12h1v1h-1z",
    )
}

pub fn arrow_right(class: &str) -> Element {
    icon(
        class,
        "M9 4h1v1h-1zM10 5h1v1h-1zM11 6h1v1h-1zM12 7h1v3h-1zM3 8h9v1h-9zM13 8h1v1h-1zM11 10h1v1h-1zM10 11h1v1h-1zM9 12h1v1h-1z",
    )
}

pub fn chevron_left(class: &str) -> Element {
    icon(
        class,
        "M9 4h2v1h-2zM8 5h2v1h-2zM7 6h1v4h-1zM8 6h1v1h-1zM6 7h1v1h-1zM6 8h1v1h-1zM8 9h1v1h-1zM8 10h2v1h-2zM9 11h2v1h-2z",
    )
}

pub fn chevron_right(class: &str) -> Element {
    icon(
        class,
        "M6 4h2v1h-2zM7 5h2v1h-2zM8 6h1v1h-1zM9 6h1v4h-1zM10 7h1v1h-1zM10 8h1v1h-1zM8 9h1v1h-1zM7 10h2v1h-2zM6 11h2v1h-2z",
    )
}

pub fn chevron_down(class: &str) -> Element {
    icon(
        class,
        "M4 6h1v1h-1zM11 6h1v1h-1zM4 7h2v1h-2zM10 7h2v1h-2zM5 8h2v1h-2zM9 8h2v1h-2zM6 9h4v1h-4zM7 10h2v1h-2z",
    )
}

pub fn reload(class: &str) -> Element {
    icon(
        class,
        "M11 2h1v1h-1zM12 3h1v3h-1zM3 4h9v1h-9zM13 4h1v1h-1zM2 5h1v3h-1zM11 6h1v1h-1zM13 8h1v3h-1zM4 9h1v1h-1zM3 10h1v3h-1zM2 11h1v1h-1zM4 11h9v1h-9zM4 13h1v1h-1z",
    )
}

pub fn external_link(class: &str) -> Element {
    icon(
        class,
        "M9 2h4v1h-4zM13 2h1v5h-1zM12 3h1v1h-1zM2 4h1v10h-1zM3 4h4v1h-4zM11 4h1v1h-1zM10 5h1v1h-1zM9 6h1v1h-1zM8 7h1v1h-1zM7 8h1v1h-1zM11 9h1v5h-1zM3 13h8v1h-8z",
    )
}

pub fn upload(class: &str) -> Element {
    icon(
        class,
        "M8 2h1v9h-1zM7 3h1v1h-1zM9 3h1v1h-1zM6 4h1v1h-1zM10 4h1v1h-1zM5 5h1v1h-1zM11 5h1v1h-1zM2 10h1v4h-1zM14 10h1v4h-1zM3 13h11v1h-11z",
    )
}

pub fn file(class: &str) -> Element {
    icon(
        class,
        "M3 1h1v14h-1zM4 1h5v1h-5zM9 1h1v5h-1zM10 2h1v1h-1zM11 3h1v1h-1zM12 4h1v11h-1zM10 5h2v1h-2zM4 14h8v1h-8z",
    )
}
