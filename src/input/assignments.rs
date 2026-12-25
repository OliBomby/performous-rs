//! Profile precedence and per-source assignment. Device names come from
//! SDL or PortMidi and are byte strings, including on Windows.
use super::dispatch::report;
use super::types::Profiles;
use super::{Assignment, Batch, Definition, InputEvent, Profile, Router, Source, SourceState};
use crate::logging::types::Level;
use regex::bytes::Regex;
use std::collections::BTreeMap;

struct Controller {
    profile: Profile,
    filter: Option<Regex>,
}

#[derive(Default)]
pub struct Bindings {
    // Match in the original std::map order, independent of file order.
    names: BTreeMap<String, usize>,
    controllers: Vec<Controller>,
    assigned: BTreeMap<u32, Option<usize>>,
}

pub fn bindings() -> Box<Bindings> {
    Box::default()
}

impl Bindings {
    pub fn install(&mut self, profiles: Profiles) -> Result<(), String> {
        for warning in profiles.warnings {
            report(Level::Warning, warning);
        }
        for profile in profiles.definitions {
            let definition = self.define(profile)?;
            let profile = &self.controllers[definition.index].profile;
            let action = if definition.replaced {
                "Overriding"
            } else {
                "Controller"
            };
            report(
                Level::Info,
                format!("{action} definition: {}: {}.", profile.name, profile.description),
            );
        }
        Ok(())
    }

    pub fn define(&mut self, profile: Profile) -> Result<Definition, String> {
        let filter = profile
            .has_regex
            .then(|| super::pattern::compile(&profile.pattern))
            .transpose()
            .map_err(|e| format!("Controller {}: {e}", profile.name))?;
        let slot = self.controllers.len();
        let index = *self.names.entry(profile.name.clone()).or_insert(slot);
        let controller = Controller { profile, filter };
        if index == slot {
            self.controllers.push(controller);
        } else {
            self.controllers[index] = controller;
        }
        self.assigned.clear();
        Ok(Definition {
            index,
            native: false,
            replaced: index != slot,
        })
    }

    pub fn assign(&mut self, source: Source, name: &[u8]) -> Result<Assignment, String> {
        let index = *self.assigned.entry(source.key()).or_insert_with(|| {
            self.names.values().copied().find(|&index| {
                let controller = &self.controllers[index];
                controller.profile.matches(source)
                    && controller.filter.as_ref().is_some_and(|filter| filter.is_match(name))
            })
        });
        Ok(Assignment {
            found: index.is_some(),
            name: index
                .map(|i| self.controllers[i].profile.name.clone())
                .unwrap_or_default(),
        })
    }
}

impl Router {
    pub fn route_device(&mut self, event: InputEvent, bindings: &Bindings) -> Batch {
        match bindings.assigned.get(&event.source.key()) {
            Some(Some(index)) => self.route(event, &bindings.controllers[*index].profile),
            Some(None) => Batch::empty(event, SourceState::Missing),
            None => Batch::empty(event, SourceState::Unknown),
        }
    }
}
