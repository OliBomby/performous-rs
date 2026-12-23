//! The intro has three levels. A schema section with no items opens a
//! separate screen. A section whose items are all hidden stays disabled.
use super::{
    Intro,
    types::{Action, Caption, IntroAction, IntroCommand, IntroItem, ItemKind, Layout, Style},
};
use crate::{input::types::NavButton, settings::types::Menu};

pub(super) fn root_captions() -> [Caption; 4] {
    [
        ("Perform", "Start performing!"),
        ("Practice", "Check your skills or test the microphones."),
        ("Configure", "Configure audio and game options."),
        ("Quit", "Leave the game."),
    ]
    .map(|(name, comment)| Caption {
        name: name.into(),
        comment: comment.into(),
    })
}

impl IntroItem {
    fn screen(caption: Caption, image: usize, target: &str) -> Self {
        Self {
            caption,
            kind: ItemKind::Screen,
            image,
            binding: 0,
            screen: target.to_owned(),
            enabled: true,
        }
    }

    fn group(caption: Caption, count: usize) -> Self {
        Self {
            kind: ItemKind::Group,
            enabled: count != 0,
            ..Self::screen(caption, 2, "")
        }
    }
}

impl Intro {
    /// Keep a handle for rendering and the schema key for edits. Never
    /// hold a reference to the rendered value during a settings callback.
    pub fn bind(
        &mut self,
        captions: [Caption; 4],
        sections: &[Menu],
        registry: &crate::settings::Registry,
    ) {
        self.bindings = self
            .configure(captions, sections)
            .into_iter()
            .map(|name| {
                let item = registry.setting(&name);
                (name, item)
            })
            .collect();
    }

    pub(crate) fn unbind(&mut self) {
        self.images = None;
        self.bindings.clear();
        self.theme = None;
    }

    pub fn configure(&mut self, captions: [Caption; 4], sections: &[Menu]) -> Vec<String> {
        let [perform, practice, configure, quit] = captions;
        self.nav = super::state();
        self.pages.clear();
        self.pages.push(vec![
            IntroItem::screen(perform, 0, "Songs"),
            IntroItem::screen(practice, 1, "Practice"),
            IntroItem::group(configure, sections.len()),
            IntroItem::screen(quit, 3, ""),
        ]);
        self.pages.push(Vec::with_capacity(sections.len()));
        let mut keys = Vec::new();
        for section in sections {
            let caption = Caption {
                name: section.short_desc.clone(),
                comment: section.long_desc.clone(),
            };
            let mut rows = Vec::with_capacity(section.items.len());
            for key in &section.items {
                if !cfg!(feature = "webserver") && key.contains("game/webserver") {
                    continue;
                }
                rows.push(IntroItem {
                    kind: ItemKind::Setting,
                    binding: keys.len(),
                    ..IntroItem::screen(Caption::default(), 0, "")
                });
                keys.push(key.clone());
            }
            self.pages[1].push(if section.items.is_empty() {
                IntroItem::screen(caption, 2, &section.name)
            } else {
                IntroItem::group(caption, rows.len())
            });
            self.pages.push(rows);
        }
        keys
    }

    pub fn level(&self) -> u32 {
        self.nav.parents.len() as u32
    }

    pub fn selected(&self) -> usize {
        self.nav.selected as usize
    }

    pub fn items(&self) -> &[IntroItem] {
        let page = match self.nav.parents.as_slice() {
            [] => 0,
            [_] => 1,
            [_, section] => 2 + *section as usize,
            _ => return &[],
        };
        self.pages.get(page).map_or(&[], Vec::as_slice)
    }

    pub fn list(&self) -> Layout {
        self.nav.layout(
            Style::Intro,
            self.items().len(),
            self.level() == 2,
            self.depth(),
            self.selection(),
        )
    }

    pub fn handle(&mut self, button: NavButton) -> IntroCommand {
        let mut command = IntroCommand {
            action: IntroAction::Idle,
            name: String::new(),
            binding: 0,
            direction: 0,
        };
        if !self.nav.open {
            return command;
        }
        let count = self.items().len();
        let action = self.nav.navigate(Style::Intro, button, count);
        match action {
            Action::Pause => command.action = IntroAction::Pause,
            Action::Activate | Action::Decrease => {
                let Some(item) = self.items().get(self.selected()) else {
                    return command;
                };
                match item.kind {
                    ItemKind::Group => {
                        command.action = IntroAction::Enter;
                        command.name.clone_from(&item.caption.name);
                        let child = if self.level() == 0 {
                            1
                        } else {
                            2 + self.selected()
                        };
                        self.nav.enter(self.pages[child].len());
                    }
                    ItemKind::Setting => {
                        command.action = IntroAction::Change;
                        command.binding = item.binding;
                        command.direction = if action == Action::Decrease { -1 } else { 1 };
                    }
                    ItemKind::Screen => {
                        command.name.clone_from(&item.screen);
                        command.action = if item.screen.is_empty() {
                            IntroAction::Quit
                        } else {
                            IntroAction::Activate
                        };
                        self.nav.reset();
                        self.nav.open = false;
                    }
                }
            }
            _ => {}
        }
        self.target(self.nav.selected, self.level());
        command
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NavButton as B;

    #[test]
    fn root_captions_are_untranslated_until_the_current_frame() {
        let mut menu = super::super::intro();
        menu.configure(root_captions(), &[]);
        let entries = menu.items();
        assert_eq!(
            entries
                .iter()
                .map(|e| e.caption.name.as_str())
                .collect::<Vec<_>>(),
            ["Perform", "Practice", "Configure", "Quit"]
        );
        assert_eq!(entries[0].caption.comment, "Start performing!");
        assert_eq!(
            entries[1].caption.comment,
            "Check your skills or test the microphones."
        );
        assert_eq!(
            entries[2].caption.comment,
            "Configure audio and game options."
        );
        assert_eq!(entries[3].caption.comment, "Leave the game.");
    }

    #[test]
    fn settings_restore_both_parent_selections_and_open_device_screens() {
        let mut intro = super::super::intro();
        let sections = [
            Menu {
                name: "AudioDevices".into(),
                ..Menu::default()
            },
            Menu {
                items: vec!["audio/backend".into(), "game/language".into()],
                ..Menu::default()
            },
        ];
        let keys = intro.configure(Default::default(), &sections);
        assert_eq!(keys, ["audio/backend", "game/language"]);
        intro.handle(B::Down);
        intro.handle(B::Right);
        assert_eq!(intro.handle(B::Start).action, IntroAction::Enter);
        intro.handle(B::Down);
        intro.handle(B::Start);
        assert_eq!(intro.level(), 2);
        intro.handle(B::Down);
        let change = intro.handle(B::Left);
        assert_eq!(change.action, IntroAction::Change);
        assert_eq!((change.binding, change.direction), (1, -1));
        assert_eq!(intro.handle(B::Right).direction, 1);
        assert_eq!(intro.handle(B::Start).direction, 1);
        intro.handle(B::Cancel);
        assert_eq!((intro.level(), intro.selected()), (1, 1));
        intro.handle(B::Cancel);
        assert_eq!((intro.level(), intro.selected()), (0, 2));
        intro.handle(B::Start);
        let open = intro.handle(B::Start);
        assert_eq!(open.action, IntroAction::Activate);
        assert_eq!(open.name, "AudioDevices");
        assert_eq!(intro.handle(B::Start).action, IntroAction::Idle);
        intro.start(true);
        assert_eq!(intro.handle(B::Start).name, "Songs");
        intro.start(true);
        intro.handle(B::Cancel);
        assert_eq!(intro.handle(B::Start).action, IntroAction::Quit);
    }

    #[test]
    fn hidden_web_settings_never_turn_a_group_into_a_screen() {
        let mut intro = super::super::intro();
        let keys = intro.configure(
            Default::default(),
            &[Menu {
                items: vec!["game/webserver_access".into()],
                ..Menu::default()
            }],
        );
        intro.handle(B::Down);
        intro.handle(B::Down);
        intro.handle(B::Start);
        let web = cfg!(feature = "webserver");
        assert_eq!(keys.len(), usize::from(web));
        assert_eq!(intro.items()[0].enabled, web);
        assert_eq!(intro.handle(B::Start).action, IntroAction::Enter);
        assert_eq!(intro.level(), if web { 2 } else { 1 });
    }
}
