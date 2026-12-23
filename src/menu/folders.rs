//! Folder menu navigation. Paths in the directory are suitable for file
//! access, while saved preferences use the platform's narrow spelling.
use super::types::{Action, Caption, NavButton, PanelHost, State, Style};
use crate::game::ScreenId;
use crate::graph::{
    self,
    types::{AudioDevicesTheme, DrawState, Painter},
};
use crate::library::{Directory, directory, types::FolderAction};
use crate::{
    assets,
    logging::{
        record,
        types::{Level, System},
    },
};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct FolderLabels {
    hide: Caption,
    show: Caption,
    add: Caption,
    remove: Caption,
    parent: Caption,
    child: String,
}

struct Location {
    root: PathBuf,
    parent: PathBuf,
    native: Vec<u8>,
}

fn native(path: &Path) -> io::Result<Vec<u8>> {
    Ok(assets::narrow_bytes(path.as_os_str().as_encoded_bytes())?.into_owned())
}

impl Location {
    fn new(path: &Path) -> io::Result<Self> {
        let native = native(path)?;
        let parent = crate::platform::paths::folder_parent(path)?;
        Ok(Self {
            root: path.to_owned(),
            parent: parent.to_owned(),
            native,
        })
    }

    fn warn(&self, action: &str, message: &str) -> io::Result<()> {
        let mut line = format!("Cannot {action} folders in ").into_bytes();
        line.extend(assets::locations().label_bytes(self.root.as_os_str().as_encoded_bytes())?);
        line.extend_from_slice(b": ");
        line.extend_from_slice(message.as_bytes());
        record(System::Filesystem, Level::Warning, &line);
        Ok(())
    }
}

fn display_name(path: &Path) -> io::Result<String> {
    String::from_utf8(native(path)?)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid UTF-8 string"))
}

pub struct FolderPicker {
    theme: Option<AudioDevicesTheme>,
    nav: State,
    listing: Directory,
    labels: FolderLabels,
    captions: Vec<Caption>,
}

pub(crate) fn folder_picker() -> Box<FolderPicker> {
    Box::new(FolderPicker {
        theme: None,
        nav: super::state(),
        listing: Directory::default(),
        labels: FolderLabels::default(),
        captions: Vec::new(),
    })
}

impl PanelHost<'_> {
    fn folders(&self) -> graph::AssetResult<crate::settings::Binding> {
        let item = self.painter.settings().setting("paths/songs");
        item.get().check_list()?;
        Ok(item)
    }

    fn hidden(&self) -> graph::AssetResult<bool> {
        Ok(self.painter.settings().read(
            "paths/showhiddenfolders",
            crate::settings::types::Item::flag,
        )?)
    }
}

impl FolderPicker {
    pub fn open(&mut self, painter: &Painter, host: &mut PanelHost<'_>) -> graph::AssetResult<()> {
        let labels = FolderLabels {
            hide: painter.caption("Hide hidden folders", "Hide hidden folders")?,
            show: painter.caption("Show hidden folders", "Show hidden folders")?,
            add: painter.caption("Add this folder", "Add current folder to song folders")?,
            remove: painter.caption(
                "Remove this folder",
                "Remove current folder from song folders",
            )?,
            parent: painter.caption("..", "Go to parent folder")?,
            child: painter.translate("Open folder")?,
        };
        let home = Location::new(&assets::locations().home)?;
        self.theme = Some(graph::audio_devices_theme(painter)?);
        self.labels = labels;
        self.populate(host, home)?;
        Ok(())
    }

    fn populate(&mut self, host: &mut PanelHost<'_>, location: Location) -> graph::AssetResult<()> {
        let configured = host.folders()?.get().value.contains(&location.native);
        let listing = directory(&location.root, &location.parent, host.hidden()?, configured);
        if !listing.warning.is_empty() {
            location.warn("list", &listing.warning)?;
            host.banners.notice_text(&listing.warning);
        }
        self.show_listing(&location, listing)
    }

    fn show_listing(&mut self, location: &Location, listing: Directory) -> graph::AssetResult<()> {
        // Keep the current selection on a failed move. On initial open or a
        // refresh of a vanished folder, still offer a way back to its parent.
        if !listing.warning.is_empty()
            && self
                .listing
                .rows
                .first()
                .is_some_and(|row| row.path.as_os_str() != location.root.as_os_str())
        {
            return Ok(());
        }
        self.nav.reset();
        self.captions.clear();
        self.listing = listing;
        self.captions.reserve(self.listing.rows.len());
        for row in &self.listing.rows {
            let caption = match row.action {
                FolderAction::Hide => self.labels.hide.clone(),
                FolderAction::Show => self.labels.show.clone(),
                FolderAction::Add => self.labels.add.clone(),
                FolderAction::Remove => self.labels.remove.clone(),
                FolderAction::Parent => self.labels.parent.clone(),
                FolderAction::Child => match display_name(&row.path) {
                    Ok(name) => Caption {
                        name,
                        comment: self.labels.child.clone(),
                    },
                    // Keep the preceding options selectable on a display
                    // conversion error, as in the original folder menu.
                    Err(error) => {
                        location.warn("display", &error.to_string())?;
                        break;
                    }
                },
                FolderAction::Refresh => break,
            };
            self.captions.push(caption);
        }
        Ok(())
    }

    pub fn control(
        &mut self,
        host: &mut PanelHost<'_>,
        button: NavButton,
    ) -> graph::AssetResult<()> {
        match self.nav.navigate(Style::Paths, button, self.captions.len()) {
            Action::Pause => host.performance.audio.toggle_pause(),
            Action::ReturnHome => host.desktop.activate(ScreenId::Intro),
            Action::Decrease | Action::Activate if !self.captions.is_empty() => {
                let index = self.nav.selected as usize;
                record(
                    System::Logger,
                    Level::Debug,
                    format!("Selected menu option={}", self.captions[index].name).as_bytes(),
                );
                let target = Location::new(&self.listing.rows[index].path)?;
                let before = host.hidden()?;
                let mut hidden = before;
                self.listing.choose(
                    index,
                    &target.native,
                    &mut host.folders()?.edit().value,
                    &mut hidden,
                );
                if hidden != before {
                    host.painter
                        .settings()
                        .setting("paths/showhiddenfolders")
                        .edit()
                        .set_flag(hidden)?;
                }
                self.populate(host, target)?;
            }
            _ => (),
        }
        Ok(())
    }

    pub fn close(&mut self) {
        self.theme = None;
        self.listing = Directory::default();
    }

    pub(crate) fn paint(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let theme = self.theme.as_mut().ok_or("Missing folder theme")?;
        painter.image_at(window, &theme.bg, &painter.area(&theme.bg))?;
        let mut highlight = painter.area(&theme.back_h);
        highlight.stretch(0., 0.065);
        let list = self
            .nav
            .layout(Style::Paths, self.captions.len(), false, 0., 0.);
        for row in &list.rows[..list.count] {
            let caption = &self.captions[row.index];
            if row.selected {
                highlight
                    .left_at(list.x - list.margin)
                    .center(list.highlight);
                painter.image_at(window, &theme.back_h, &highlight)?;
            }
            let alpha = if row.selected { 1. } else { 0.8 };
            painter.alpha(window, alpha, |window| {
                theme.device.dimensions.left_at(list.x).center(row.y);
                theme
                    .device
                    .draw_bytes(painter, window, caption.name.as_bytes())
            })?;
        }
        let current = self
            .captions
            .get(self.nav.selected as usize)
            .ok_or("Missing folder selection")?;
        let mut area = painter.area(&theme.comment_bg);
        area.center(0.).screen_bottom(-0.01);
        painter.image_at(window, &theme.comment_bg, &area)?;
        theme
            .comment
            .dimensions
            .left_at(-0.48)
            .screen_bottom(-0.028);
        theme
            .comment
            .draw_bytes(painter, window, current.comment.as_bytes())?;
        Ok(())
    }
}

#[test]
fn failed_navigation_keeps_the_previous_folder_and_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let child = path.join("child");
    std::fs::create_dir(&child).unwrap();
    let home = Location::new(path).unwrap();
    let target = Location::new(&child).unwrap();
    let mut picker = folder_picker();
    let read = |loc: &Location| directory(&loc.root, &loc.parent, false, false);
    picker.show_listing(&home, read(&home)).unwrap();
    let index = picker.listing.rows.len() - 1;
    picker.nav.selected = index as _;
    std::fs::remove_dir(&child).unwrap();
    let failed = read(&target);
    assert!(!failed.warning.is_empty());
    picker.show_listing(&target, failed).unwrap();
    assert_eq!(picker.nav.selected as usize, index);
    assert_eq!(picker.listing.rows[1].path, home.root);
    assert_eq!(picker.captions.len(), index + 1);
}
