//! hoomate for macOS and Linux.
//!
//! `hoomate-desktop` opens the window paired with the saved host (or the host on this laptop);
//! `hoomate-desktop --pair LINE` pairs first.

mod app;
mod chrome;
mod device;
mod document;
mod field;
mod html_page;
mod line;
mod notify;
mod own_host;
mod pairing;
mod permissions;
mod settings;
#[cfg(target_os = "macos")]
mod share;
mod theme;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pair = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--pair" => pair = it.next().cloned(),
            "--version" | "-V" => {
                println!("hoomate-desktop {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--help" | "-h" => {
                println!("Usage: hoomate-desktop [--pair hoomate://host:port?token=…]");
                return;
            }
            other => {
                eprintln!("hoomate-desktop: unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let pairing = match pair {
        Some(line) => match hoomate_client::Pairing::parse(&line) {
            Ok(p) => {
                if let Err(e) = pairing::save(&p) {
                    eprintln!("hoomate-desktop: could not save the pairing: {e}");
                }
                Some(pairing::paired(p))
            }
            Err(e) => {
                eprintln!("hoomate-desktop: {e}");
                std::process::exit(2);
            }
        },
        None => pairing::load(),
    };

    gpui_platform::application()
        .with_assets(chrome::Assets)
        .run(move |cx: &mut App| {
            // The document viewer draws with Inkuno's fonts.
            inkuno_ui::assets::init_fonts(cx);
            let mut keys = line::bindings();
            keys.extend(field::bindings());
            keys.extend(app::bindings());
            keys.extend(settings::bindings());
            keys.extend(document::bindings());
            cx.bind_keys(keys);
            let settings = device::DeviceSettings::load();
            device::follow_zoom(&settings);
            cx.set_global(settings);
            cx.on_action(|_: &app::Quit, cx| cx.quit());
            cx.on_action(|_: &app::TextBigger, cx| app::zoom_text(cx, hoomate_core::zoom::bigger));
            cx.on_action(|_: &app::TextSmaller, cx| {
                app::zoom_text(cx, hoomate_core::zoom::smaller)
            });
            cx.on_action(|_: &app::TextNormal, cx| {
                app::zoom_text(cx, |_| hoomate_core::zoom::NORMAL)
            });
            cx.on_action(|_: &settings::OpenSettings, cx| settings::open(cx));
            cx.set_menus([gpui::Menu::new("hoomate").items([
                gpui::MenuItem::action("Settings…", settings::OpenSettings),
                gpui::MenuItem::separator(),
                gpui::MenuItem::action("Quit hoomate", app::Quit),
            ])]);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("hoomate".into()),
                    // macOS: the content runs under a clear title bar, as in Inkuno.
                    appears_transparent: cfg!(target_os = "macos"),
                    ..Default::default()
                }),
                // Linux: hoomate draws its own title band and window buttons.
                window_decorations: Some(gpui::WindowDecorations::Client),
                app_id: Some("dev.hoomate.Hoomate".into()),
                window_min_size: Some(size(px(640.), px(420.))),
                ..Default::default()
            };
            let pairing = pairing.clone();
            // gpui opens the window on its next turn: wait for it, and quit if it fails.
            let opening = cx.open_window(options, move |window, cx| {
                cx.new(|cx| app::Hoomate::new(pairing, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(e) = opening.await {
                    eprintln!("hoomate-desktop: could not open a window: {e}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_key_binding_parses() {
        // KeyBinding::new panics on keys it cannot read: build them all once.
        let n = super::line::bindings().len()
            + super::field::bindings().len()
            + super::app::bindings().len()
            + super::settings::bindings().len();
        assert!(n > 30);
    }
}
