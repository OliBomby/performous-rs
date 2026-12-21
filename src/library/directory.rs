//! Song folder picker. Keep actions usable even when the filesystem
//! changes after an entry has appeared in the menu.
use super::{folders, path};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Action {
    Show,
    Hide,
    Add,
    Remove,
    Parent,
    Child,
    Refresh,
}

pub struct FolderRow {
    pub action: Action,
    pub path: Vec<u8>,
}

#[derive(Default)]
pub struct Directory {
    pub rows: Vec<FolderRow>,
    pub warning: String,
}

pub fn directory(root: &[u8], parent: &[u8], hidden: bool, configured: bool) -> Directory {
    let mut menu = Directory::default();
    menu.rows.push(FolderRow {
        action: if hidden { Action::Hide } else { Action::Show },
        path: root.to_vec(),
    });
    menu.rows.push(FolderRow {
        action: if configured {
            Action::Remove
        } else {
            Action::Add
        },
        path: root.to_vec(),
    });
    // A drive root or UNC share may be its own parent.
    if !parent.is_empty() && parent != root {
        menu.rows.push(FolderRow {
            action: Action::Parent,
            path: parent.to_vec(),
        });
    }
    if let Err(error) = menu.children(root, hidden) {
        menu.warning = error.to_string();
    }
    menu
}

impl Directory {
    fn children(&mut self, root: &[u8], hidden: bool) -> std::io::Result<()> {
        let children = folders(root, hidden)?;
        self.rows.reserve(children.len());
        let root = path(root)?;
        for child in children {
            let folder = root.join(path(&child.name)?);
            self.rows.push(FolderRow {
                action: Action::Child,
                path: folder.into_os_string().into_encoded_bytes(),
            });
        }
        Ok(())
    }

    // The configuration uses the host's narrow path encoding, which can
    // differ from the UTF-8 filesystem path used to browse on Windows.
    pub fn choose(
        &self,
        index: usize,
        path: &[u8],
        folders: &mut crate::settings::types::Control,
        hidden: &mut bool,
    ) {
        let found = folders.text.iter().position(|field| field.bytes == path);
        match (self.activation(index, found.is_some()), found) {
            (Action::Add, None) => folders.append(path),
            (Action::Remove, Some(pos)) => {
                folders.text.remove(pos);
            }
            (Action::Show, _) => *hidden = true,
            (Action::Hide, _) => *hidden = false,
            _ => {}
        }
    }

    pub fn activation(&self, index: usize, configured: bool) -> Action {
        // Resetting the configuration can replace the list without closing
        // this menu. Never turn a stale Add into a Remove, or vice versa.
        let Some(row) = self.rows.get(index) else {
            return Action::Refresh;
        };
        match row.action {
            Action::Add if configured => Action::Refresh,
            Action::Remove if !configured => Action::Refresh,
            action => action,
        }
    }
}

#[test]
fn folder_selection_uses_native_spelling_and_rechecks_after_reset() {
    let mut folders = crate::settings::types::Control::default();
    let mut hidden = false;
    let native = b"music-\xff";
    let mut menu = Directory::default();
    menu.rows.push(FolderRow {
        action: Action::Add,
        path: "music-ÿ".as_bytes().to_vec(),
    });
    menu.choose(0, native, &mut folders, &mut hidden);
    assert_eq!(folders.text[0].bytes, native);
    menu.choose(0, native, &mut folders, &mut hidden);
    assert_eq!(folders.text.len(), 1);
    menu.rows[0].action = Action::Remove;
    folders.text.clear();
    menu.choose(0, native, &mut folders, &mut hidden);
    assert!(folders.text.is_empty());
    assert!(!hidden);
}
