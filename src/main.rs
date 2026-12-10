#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ui;
mod win32;

fn main() {
    ui::run();
}
