//! 📎 in the composers: pick files, see them as chips above the field (× takes one off), and
//! send them with the words. The host saves them in the channel's folder; the limits and the
//! names are the core's (`hoomate_core::attach`).

use crate::device::zpx;
use std::path::PathBuf;

use gpui::{ClickEvent, Context, PathPromptOptions, SharedString, div, prelude::*};
use hoomate_core::attach;
use hoomate_protocol::{Attachment, Document};

use super::Hoomate;
use crate::chrome::{self, Tip};

/// Which composer the files are for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Composer {
    /// The channel's composer (an ask).
    Channel,
    /// The task pane's composer (a reply to its worker).
    Task,
}

/// Files picked for the two composers, not yet sent, and why the last pick or send failed.
#[derive(Default)]
pub(super) struct Picked {
    pub channel: Vec<PathBuf>,
    pub task: Vec<PathBuf>,
    pub notice: Option<(Composer, String)>,
}

impl Picked {
    pub fn files(&self, c: Composer) -> &Vec<PathBuf> {
        match c {
            Composer::Channel => &self.channel,
            Composer::Task => &self.task,
        }
    }

    fn files_mut(&mut self, c: Composer) -> &mut Vec<PathBuf> {
        match c {
            Composer::Channel => &mut self.channel,
            Composer::Task => &mut self.task,
        }
    }

    /// Adds picked paths (a path picked twice is kept once), or says why they don't fit.
    pub fn add(&mut self, c: Composer, paths: Vec<PathBuf>) {
        let mut next = self.files(c).clone();
        for p in paths {
            if !next.contains(&p) {
                next.push(p);
            }
        }
        let sizes: Vec<u64> = next
            .iter()
            .map(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
            .collect();
        match attach::check_sizes(&sizes) {
            Ok(()) => {
                *self.files_mut(c) = next;
                self.notice = None;
            }
            Err(reason) => self.notice = Some((c, reason)),
        }
    }

    /// Files dropped on a composer: the files are added as picked; a folder is refused with a
    /// notice unless `add` already said why (a size refusal stays); anything else is ignored.
    pub fn drop_paths(&mut self, c: Composer, paths: Vec<PathBuf>) {
        let (files, rest): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|p| p.is_file());
        let folders = rest.iter().any(|p| p.is_dir());
        self.add(c, files);
        if folders && self.notice.is_none() {
            self.notice = Some((c, "Folders can't be attached.".into()));
        }
    }

    pub fn remove(&mut self, c: Composer, i: usize) {
        let files = self.files_mut(c);
        if i < files.len() {
            files.remove(i);
        }
        self.notice = None;
    }

    /// Reads the picked files for the wire and clears them; on a failure nothing is cleared
    /// and the reason is kept to show.
    pub fn take(&mut self, c: Composer) -> Option<Vec<Attachment>> {
        match read(self.files(c)) {
            Ok(out) => {
                self.files_mut(c).clear();
                self.notice = None;
                Some(out)
            }
            Err(reason) => {
                self.notice = Some((c, reason));
                None
            }
        }
    }
}

/// The files' bytes, for the wire.
fn read(paths: &[PathBuf]) -> Result<Vec<Attachment>, String> {
    paths
        .iter()
        .map(|p| {
            let name = file_name(p);
            std::fs::read(p)
                .map(|bytes| attach::attachment(&name, &bytes))
                .map_err(|e| format!("{name} could not be read: {e}"))
        })
        .collect()
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

impl Hoomate {
    /// 📎: the system's file picker; the picked files join the composer's chips.
    pub(super) fn attach_button(&self, c: Composer, cx: &mut Context<Self>) -> impl IntoElement {
        let id = match c {
            Composer::Channel => "attach-channel",
            Composer::Task => "attach-task",
        };
        chrome::icon_button(id, "attach.svg", false, "Attach files", self.theme)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_files(c, cx)))
    }

    fn pick_files(&mut self, c: Composer, cx: &mut Context<Self>) {
        let picking = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = match picking.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Err(e)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.picked.notice =
                            Some((c, format!("The file picker did not open: {e}")));
                        cx.notify();
                    });
                    return;
                }
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                this.picked.add(c, paths);
                cx.notify();
            });
        })
        .detach();
    }

    /// Files dragged from Finder or the file manager onto a composer: attached as if picked,
    /// with the composer's border lit while they hover over it.
    pub(super) fn drop_files(
        &self,
        el: gpui::Div,
        c: Composer,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let accent = self.theme.accent;
        el.drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.border_color(accent).border_2())
            .on_drop(
                cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
                    this.picked.drop_paths(c, paths.paths().to_vec());
                    cx.notify();
                }),
            )
    }

    /// The picked files as chips above a composer's field, and why the last pick failed.
    pub(super) fn picked_row(&self, c: Composer, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let t = self.theme;
        let files = self.picked.files(c);
        let notice = self
            .picked
            .notice
            .as_ref()
            .filter(|(at, _)| *at == c)
            .map(|(_, n)| n.clone());
        if files.is_empty() && notice.is_none() {
            return None;
        }
        let mut row = div().flex().flex_wrap().gap(zpx(6.));
        for (i, p) in files.iter().enumerate() {
            let tip = p.to_string_lossy().into_owned();
            row = row.child(
                div()
                    .id(SharedString::from(format!("picked-{c:?}-{i}")))
                    .px(zpx(8.))
                    .h(zpx(24.))
                    .flex()
                    .items_center()
                    .gap(zpx(6.))
                    .rounded(zpx(6.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg)
                    .text_xs()
                    .text_color(t.text)
                    .tooltip(move |_, cx| {
                        let s = tip.clone();
                        cx.new(|_| Tip(s)).into()
                    })
                    .child(if attach::is_picture(&file_name(p)) {
                        "🖼️"
                    } else {
                        "📎"
                    })
                    .child(file_name(p))
                    .child(
                        div()
                            .id(SharedString::from(format!("unpick-{c:?}-{i}")))
                            .cursor_pointer()
                            .text_color(t.muted)
                            .hover(|s| s.text_color(t.text))
                            .child("✕")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.picked.remove(c, i);
                                cx.notify();
                            })),
                    ),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(zpx(4.))
                .when(!files.is_empty(), |d| d.child(row))
                .when_some(notice, |d, n| {
                    d.child(div().text_xs().text_color(t.red).child(n))
                }),
        )
    }

    /// The files a message carried, as chips that open them in the viewer.
    pub(super) fn sent_files(
        &self,
        i: usize,
        channel: &str,
        task: Option<&str>,
        files: &[String],
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let docs: Vec<Document> = files
            .iter()
            .map(|p| Document {
                path: p.clone(),
                kind: "file".into(),
                title: attach::shown_name(p).to_string(),
            })
            .collect();
        // Offset from the result chips' ids, which use the same message index.
        self.document_chips(100_000 + i, channel, task, &docs, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_files_fit_or_say_why() {
        let dir = std::env::temp_dir().join(format!("hoomate-pick-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = dir.join("plan.md");
        std::fs::write(&small, "# Plan").unwrap();
        let big = dir.join("big.bin");
        std::fs::write(&big, vec![0u8; attach::MAX_BYTES + 1]).unwrap();
        let mut p = Picked::default();
        p.add(Composer::Channel, vec![small.clone(), small.clone()]);
        assert_eq!(p.channel, vec![small.clone()]);
        p.add(Composer::Channel, vec![big]);
        assert_eq!(p.channel.len(), 1, "the big file is not added");
        assert!(matches!(&p.notice, Some((Composer::Channel, n)) if n.contains("5 MB")));
        let sent = p.take(Composer::Channel).unwrap();
        assert_eq!(sent[0].name, "plan.md");
        assert!(p.channel.is_empty() && p.notice.is_none());
        p.add(Composer::Task, vec![dir.join("gone.txt")]);
        assert!(p.take(Composer::Task).is_none());
        assert!(matches!(&p.notice, Some((Composer::Task, n)) if n.contains("gone.txt")));
        p.remove(Composer::Task, 0);
        assert!(p.task.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dropped_folders_say_so_unless_a_file_is_too_big() {
        let dir = std::env::temp_dir().join(format!("hoomate-drop-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let small = dir.join("plan.md");
        std::fs::write(&small, "# Plan").unwrap();
        let big = dir.join("big.bin");
        std::fs::write(&big, vec![0u8; attach::MAX_BYTES + 1]).unwrap();
        let gone = dir.join("gone");

        let mut p = Picked::default();
        p.drop_paths(Composer::Channel, vec![sub.clone(), small.clone()]);
        assert_eq!(p.channel, vec![small.clone()]);
        assert!(
            matches!(&p.notice, Some((Composer::Channel, n)) if n == "Folders can't be attached.")
        );

        // A size refusal from the files is not overwritten by the folder notice.
        let mut p = Picked::default();
        p.drop_paths(Composer::Task, vec![sub, big]);
        assert!(p.task.is_empty());
        assert!(matches!(&p.notice, Some((Composer::Task, n)) if n.contains("5 MB")));

        // A path that no longer exists is not a folder: ignored without a notice.
        let mut p = Picked::default();
        p.drop_paths(Composer::Task, vec![gone]);
        assert!(p.task.is_empty() && p.notice.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
