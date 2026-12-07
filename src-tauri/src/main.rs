//! Точка входа TuneX.
//!
//! Вся логика собрана в библиотечном крейте `tunex_lib`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tunex_lib::run();
}
