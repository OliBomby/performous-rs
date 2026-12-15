//! Folder menu navigation. Paths in the directory are suitable for file
//! access, while saved preferences use the platform's narrow spelling.
use super::ffi::{Action, Caption, NavButton, PanelHost, State, Style};
use crate::graph::{
    self,
    ffi::{AudioDevicesTheme, Painter, Window},
};
use crate::library::{Directory, directory, ffi::FolderAction};
use crate::{
    assets,
    logging::{
        ffi::{Level, System},
        record,
    },
};
use std::{io, pin::Pin};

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
    root: Vec<u8>,
    parent: Vec<u8>,
    native: Vec<u8>,
}

fn native(path: &[u8]) -> io::Result<Vec<u8>> {
    assets::narrow(assets::ffi::Name {
        bytes: path.to_vec(),
    })
}

// Path::parent normalizes trailing separators and ".". The menu exposes
// both as separate steps when a user opens a configured path.
#[cfg(unix)]
fn parent(path: &[u8]) -> &[u8] {
    let Some(last) = path.iter().rposition(|&b| b == b'/') else {
        return &[];
    };
    if let Some(end) = path[..last].iter().rposition(|&b| b != b'/') {
        &path[..=end]
    } else if last + 1 == path.len() {
        path
    } else {
        &path[..1]
    }
}

impl Location {
    fn new(path: &[u8]) -> io::Result<Self> {
        #[cfg(windows)]
        let parent = crate::logging::ffi::parent_path(path).map_err(io::Error::other)?;
        #[cfg(unix)]
        let parent = parent(path).to_vec();
        Ok(Self {
            root: path.to_vec(),
            parent,
            native: native(path)?,
        })
    }

    fn warn(&self, action: &str, message: &str) -> io::Result<()> {
        let mut line = format!("Cannot {action} folders in ").into_bytes();
        line.extend(assets::locations().label_bytes(&self.root)?);
        line.extend_from_slice(b": ");
        line.extend_from_slice(message.as_bytes());
        record(System::FILESYSTEM, Level::Warning, &line);
        Ok(())
    }
}

fn display_name(path: &[u8]) -> io::Result<String> {
    String::from_utf8(native(path)?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "data for rust::String is not utf-8",
        )
    })
}

pub struct FolderPicker {
    theme: Option<AudioDevicesTheme>,
    nav: State,
    listing: Directory,
    labels: FolderLabels,
    captions: Vec<Caption>,
}

pub fn folder_picker() -> Box<FolderPicker> {
    Box::new(FolderPicker {
        theme: None,
        nav: super::state(),
        listing: Directory::default(),
        labels: FolderLabels::default(),
        captions: Vec::new(),
    })
}

impl PanelHost {
    fn folders(&self) -> graph::AssetResult<crate::settings::Binding> {
        let item = self.painter().settings().setting("paths/songs");
        item.get().check_list()?;
        Ok(item)
    }

    fn hidden(&self) -> graph::AssetResult<bool> {
        Ok(self
            .painter()
            .settings()
            .read("paths/showhiddenfolders", crate::settings::ffi::Item::flag)?)
    }
}

impl FolderPicker {
    pub fn open(&mut self, painter: &Painter, host: Pin<&mut PanelHost>) -> graph::AssetResult<()> {
        let caption = |name, comment| -> Result<Caption, cxx::Exception> {
            Ok(Caption {
                name: painter.translate(name)?,
                comment: painter.translate(comment)?,
            })
        };
        let labels = FolderLabels {
            hide: caption("Hide hidden folders", "Hide hidden folders")?,
            show: caption("Show hidden folders", "Show hidden folders")?,
            add: caption("Add this folder", "Add current folder to song folders")?,
            remove: caption(
                "Remove this folder",
                "Remove current folder from song folders",
            )?,
            parent: caption("..", "Go to parent folder")?,
            child: painter.translate("Open folder")?,
        };
        let home = Location::new(&assets::locations().home.bytes)?;
        self.theme = Some(graph::audio_devices_theme(painter)?);
        self.labels = labels;
        self.populate(host, home)?;
        Ok(())
    }

    fn populate(
        &mut self,
        host: Pin<&mut PanelHost>,
        location: Location,
    ) -> graph::AssetResult<()> {
        self.nav.reset();
        self.captions.clear();
        let configured = host.folders()?.get().value.contains(&location.native);
        self.listing = directory(&location.root, &location.parent, host.hidden()?, configured);
        if !self.listing.warning.is_empty() {
            location.warn("list", &self.listing.warning)?;
        }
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
                _ => break,
            };
            self.captions.push(caption);
        }
        Ok(())
    }

    pub fn control(
        &mut self,
        host: Pin<&mut PanelHost>,
        button: NavButton,
    ) -> graph::AssetResult<()> {
        match self.nav.navigate(Style::Paths, button, self.captions.len()) {
            Action::Pause => host.audio().toggle_pause(),
            Action::ReturnHome => host.views().activate("Intro")?,
            Action::Decrease | Action::Activate if !self.captions.is_empty() => {
                let index = self.nav.selected as usize;
                record(
                    System::LOGGER,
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
                    host.painter()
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
    }

    pub fn paint(
        &mut self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let theme = self.theme.as_mut().ok_or("Missing folder theme")?;
        painter.image_at(window.as_mut(), &theme.bg, &painter.area(&theme.bg))?;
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
                painter.image_at(window.as_mut(), &theme.back_h, &highlight)?;
            }
            let alpha = if row.selected { 1. } else { 0.8 };
            painter.alpha(window.as_mut(), alpha, |window| {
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
        painter.image_at(window.as_mut(), &theme.comment_bg, &area)?;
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

#[cfg(unix)]
#[test]
fn folder_parent_keeps_the_lexical_directory_and_root() {
    for (input, expected) in [
        ("", ""),
        ("abc", ""),
        ("abc/", "abc"),
        ("abc//", "abc"),
        ("/", "/"),
        ("//", "//"),
        ("//abc", "/"),
        ("//abc///def", "//abc"),
        ("///b", "/"),
        ("/a//b", "/a"),
        ("a/./b", "a/."),
        ("a/../b", "a/.."),
        ("/a/..", "/a"),
        ("./dir", "."),
    ] {
        assert_eq!(parent(input.as_bytes()), expected.as_bytes(), "{input}");
    }
    assert_eq!(parent(b"/songs/\xff/set"), b"/songs/\xff");
}
