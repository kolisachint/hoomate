//! Taking an artefact out of hoomate: Save a copy, Share (the Mac's own menu) and playing a video.
//! Each works on a file of this machine: the artefact itself when it is here, else the copy the
//! client keeps, so they work while the host is away too.

use std::path::{Path, PathBuf};

use gpui::{AsyncApp, Context, WeakEntity};
use hoomate_core::artefacts::{full_path, open_path};
use hoomate_core::{attach, document};

use super::Hoomate;

impl Hoomate {
    /// The artefact as a file here: its name, and a way to get it off the UI thread (a copy may have
    /// to come from the host first).
    fn file_of(
        &self,
        id: &str,
    ) -> Option<(
        String,
        impl FnOnce() -> Result<PathBuf, String> + Send + 'static,
    )> {
        let a = self.ws.artefact(id)?;
        let name = attach::safe_name(&document::file_name(&open_path(a)));
        let here = PathBuf::from(full_path(&self.ws, a));
        let (client, id) = (self.client.clone(), id.to_string());
        Some((name, move || {
            if here.is_absolute() && here.is_file() {
                return Ok(here);
            }
            let client = client.ok_or("hoomate is not paired with a host.")?;
            client.artefact_file(&id)
        }))
    }

    /// Gets the file, then hands it to `then` on the UI thread, outside any update.
    fn with_file(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        then: impl FnOnce(PathBuf, &WeakEntity<Self>, &mut AsyncApp) + 'static,
    ) {
        let Some((_, get)) = self.file_of(id) else {
            return;
        };
        let got = cx.background_executor().spawn(async move { get() });
        cx.spawn(async move |this, cx| match got.await {
            Ok(file) => then(file, &this, cx),
            Err(why) => tell(&this, cx, why),
        })
        .detach();
    }

    /// Asks where, then saves a copy there.
    pub(super) fn save_copy(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((name, get)) = self.file_of(id) else {
            return;
        };
        let folder = downloads();
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let to = match asked.await {
                Ok(Ok(Some(to))) => to,
                // A Linux desktop without a file picker: Downloads, under a name that is free.
                Ok(Err(_)) => free_name(&folder, &name),
                _ => return,
            };
            let saved = cx
                .background_executor()
                .spawn(async move {
                    let from = get()?;
                    copy_to(&from, &to).map_err(|e| format!("It could not be saved: {e}"))?;
                    Ok::<_, String>(to)
                })
                .await;
            let said = match saved {
                Ok(to) => {
                    let place = to.parent().and_then(Path::file_name);
                    let place = place.map(|p| format!(" in {}", p.to_string_lossy()));
                    let name = to.file_name().unwrap_or_default().to_string_lossy();
                    format!("Saved {name}{}.", place.unwrap_or_default())
                }
                Err(why) => why,
            };
            tell(&this, cx, said);
        })
        .detach();
    }

    /// The Mac's Share menu, at the pointer.
    pub(super) fn share(&mut self, id: &str, cx: &mut Context<Self>) {
        self.with_file(id, cx, |file, this, cx| {
            #[cfg(target_os = "macos")]
            if crate::share::show(&file) {
                return;
            }
            let _ = file;
            tell(this, cx, "The Share menu did not open.".into());
        });
    }

    /// Plays a video in this machine's own player.
    pub(super) fn play(&mut self, id: &str, cx: &mut Context<Self>) {
        self.with_file(id, cx, |file, _, cx| {
            cx.update(|cx| cx.open_with_system(&file))
        });
    }
}

fn tell(this: &WeakEntity<Hoomate>, cx: &mut AsyncApp, words: String) {
    let _ = this.update(cx, |this, cx| {
        this.org.say(words);
        cx.notify();
    });
}

/// Copies a file, and leaves it alone when it is told to save it over itself: a copy would empty it.
fn copy_to(from: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() && from.canonicalize()? == to.canonicalize()? {
        return Ok(());
    }
    std::fs::copy(from, to).map(|_| ())
}

/// The person's Downloads folder, else their home.
fn downloads() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let there = home.join("Downloads");
    if there.is_dir() { there } else { home }
}

/// `name` in `folder`, or "name 2.md" and so on when it is taken.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() => (stem, format!(".{end}")),
        _ => (name, String::new()),
    };
    (1..)
        .map(|n| match n {
            1 => folder.join(name),
            n => folder.join(format!("{stem} {n}{end}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| folder.join(name))
}

#[cfg(test)]
mod tests {
    use super::{copy_to, free_name};

    #[test]
    fn a_saved_copy_takes_nobody_elses_place() {
        let dir = std::env::temp_dir().join(format!("hoomate-free-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "a.md"), dir.join("a.md"));
        std::fs::write(dir.join("a.md"), "").unwrap();
        assert_eq!(free_name(&dir, "a.md"), dir.join("a 2.md"));
        // Saved over itself, it keeps what it says.
        std::fs::write(dir.join("a.md"), "words").unwrap();
        copy_to(&dir.join("a.md"), &dir.join("a.md")).unwrap();
        assert_eq!(std::fs::read(dir.join("a.md")).unwrap(), b"words");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
