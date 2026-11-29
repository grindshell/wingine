//! Rows of tabs along the top of a screen: the scenes', the songs' and a plugin screen's files'.

use std::{fmt::Debug, hash::Hash};

/// Lays out a row of tabs, which `contents` adds, in a strip that scrolls sideways when there are
/// more than fit across, by the mouse wheel too, as a plain row would widen what's under it. `id`
/// tells the strip apart from others, and `shown` names the tab shown: `contents` is told whether
/// to scroll that one into view, as it is when it changes.
pub fn row<R>(
    ui: &mut egui::Ui,
    id: impl Hash + Debug,
    shown: Option<&str>,
    contents: impl FnOnce(&mut egui::Ui, bool) -> R,
) -> R {
    let id = egui::Id::unique(("tabs", id));
    let shown = shown.map(str::to_owned);
    // The tab last scrolled into view, so that the strip stays where it's scrolled to otherwise.
    let reveal = ui.data(|data| data.get_temp::<Option<String>>(id)) != Some(shown.clone());
    if reveal {
        ui.data_mut(|data| data.insert_temp(id, shown));
    }
    ui.scope(|ui| {
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal()
            .id_salt(id)
            .show(ui, |ui| ui.horizontal(|ui| contents(ui, reveal)).inner)
            .inner
    })
    .inner
}
