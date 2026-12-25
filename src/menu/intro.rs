//! The intro has three levels. A schema section with no items opens a
//! separate screen. A section whose items are all hidden stays disabled.
use super::{
    Intro,
    types::{Action, Caption, IntroCommand, IntroItem, ItemKind, Layout, Style},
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
            kind: ItemKind::Screen(target.to_owned()),
            image,
            enabled: true,
        }
    }
    fn group(caption: Caption, count: usize) -> Self {
        Self {
            caption,
            kind: ItemKind::Group,
            image: 2,
            enabled: count != 0,
        }
    }
    pub(super) fn binding(&self) -> Option<&crate::settings::Binding> {
        match &self.kind {
            ItemKind::Setting(setting) => Some(setting),
            _ => None,
        }
    }
}

impl Intro {
    pub(crate) fn unbind(&mut self) {
        self.pages.clear();
        self.theme = None;
    }

    /// Menu edits and drawing use the same live setting.
    pub fn bind(&mut self, captions: [Caption; 4], sections: &[Menu], registry: &crate::settings::Registry) {
        let [perform, practice, configure, quit] = captions;
        self.nav = super::state();
        self.pages.clear();
        self.pages.push(vec![
            IntroItem::screen(perform, 0, "Songs"),
            IntroItem::screen(practice, 1, "Practice"),
            IntroItem::group(configure, sections.len()),
            IntroItem {
                caption: quit,
                kind: ItemKind::Quit,
                image: 3,
                enabled: true,
            },
        ]);
        self.pages.push(Vec::with_capacity(sections.len()));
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
                    kind: ItemKind::Setting(registry.setting(key)),
                    caption: Caption::default(),
                    image: 0,
                    enabled: true,
                });
            }
            self.pages[1].push(if section.items.is_empty() {
                IntroItem::screen(caption, 2, &section.name)
            } else {
                IntroItem::group(caption, rows.len())
            });
            self.pages.push(rows);
        }
    }

    pub fn level(&self) -> u32 {
        self.nav.parents.len() as u32
    }

    pub fn selected(&self) -> usize {
        self.nav.selected as usize
    }

    pub(crate) fn items(&self) -> &[IntroItem] {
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

    pub(crate) fn handle(&mut self, button: NavButton) -> IntroCommand {
        use IntroCommand::*;
        if !self.nav.open {
            return Idle;
        }
        let action = self.nav.navigate(Style::Intro, button, self.items().len());
        let command = match action {
            Action::Pause => Pause,
            Action::Activate | Action::Decrease => {
                let Some(item) = self.items().get(self.selected()) else {
                    return Idle;
                };
                match &item.kind {
                    ItemKind::Group => {
                        let name = item.caption.name.clone();
                        let child = if self.level() == 0 { 1 } else { 2 + self.selected() };
                        self.nav.enter(self.pages[child].len());
                        Enter(name)
                    }
                    ItemKind::Setting(binding) => {
                        Change(binding.clone(), if action == Action::Decrease { -1 } else { 1 })
                    }
                    ItemKind::Screen(name) => Activate(name.clone()),
                    ItemKind::Quit => Quit,
                }
            }
            _ => Idle,
        };
        if matches!(command, Activate(_) | Quit) {
            self.nav.reset();
            self.nav.open = false;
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
        menu.bind(root_captions(), &[], &crate::settings::registry());
        let entries = menu.items();
        assert_eq!(
            entries.iter().map(|e| e.caption.name.as_str()).collect::<Vec<_>>(),
            ["Perform", "Practice", "Configure", "Quit"]
        );
        assert_eq!(entries[0].caption.comment, "Start performing!");
        assert_eq!(entries[1].caption.comment, "Check your skills or test the microphones.");
        assert_eq!(entries[2].caption.comment, "Configure audio and game options.");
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
        let mut registry = crate::settings::registry();
        registry.setup_item("game/language".into()).name = "game/language".into();
        intro.bind(Default::default(), &sections, &registry);
        intro.handle(B::Down);
        intro.handle(B::Right);
        assert!(matches!(intro.handle(B::Start), IntroCommand::Enter(_)));
        intro.handle(B::Down);
        intro.handle(B::Start);
        assert_eq!(intro.level(), 2);
        intro.handle(B::Down);
        let change = intro.handle(B::Left);
        assert!(matches!(change,IntroCommand::Change(binding,-1) if binding.get().name=="game/language"));
        assert!(matches!(intro.handle(B::Right), IntroCommand::Change(_, 1)));
        assert!(matches!(intro.handle(B::Start), IntroCommand::Change(_, 1)));
        intro.handle(B::Cancel);
        assert_eq!((intro.level(), intro.selected()), (1, 1));
        intro.handle(B::Cancel);
        assert_eq!((intro.level(), intro.selected()), (0, 2));
        intro.handle(B::Start);
        let open = intro.handle(B::Start);
        assert!(matches!(open,IntroCommand::Activate(name) if name=="AudioDevices"));
        assert!(matches!(intro.handle(B::Start), IntroCommand::Idle));
        intro.start(true);
        assert!(matches!(intro.handle(B::Start), IntroCommand::Activate(name) if name=="Songs"));
        intro.start(true);
        intro.handle(B::Cancel);
        assert!(matches!(intro.handle(B::Start), IntroCommand::Quit));
    }

    #[test]
    fn hidden_web_settings_never_turn_a_group_into_a_screen() {
        let mut intro = super::super::intro();
        intro.bind(
            Default::default(),
            &[Menu {
                items: vec!["game/webserver_access".into()],
                ..Menu::default()
            }],
            &crate::settings::registry(),
        );
        intro.handle(B::Down);
        intro.handle(B::Down);
        intro.handle(B::Start);
        let web = cfg!(feature = "webserver");
        assert_eq!(intro.pages[2].len(), usize::from(web));
        assert_eq!(intro.items()[0].enabled, web);
        assert!(matches!(intro.handle(B::Start), IntroCommand::Enter(_)));
        assert_eq!(intro.level(), if web { 2 } else { 1 });
    }
}
