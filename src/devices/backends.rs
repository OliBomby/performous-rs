//! The settings menu sorts and deduplicates backend names. The diagnostic
//! tree retains PortAudio's enumeration order and its unfiltered counts.
use super::{
    enumerate,
    types::{Device, Discovery},
};
use std::fmt::Write;

#[derive(Default)]
struct Backend {
    index: i32,
    name: String,
    count: i32,
    devices: Vec<Device>,
}

// Auto is a menu choice. Newer APIs can have numeric IDs beyond the
// last enum value understood by the PortAudio headers used for the build.
const AUTO: i32 = 1337;
const AUDIO_SCIENCE_HPI: i32 = 14;
// Checked against the linked headers in the PortAudio adapter.
const HOST_API_NOT_FOUND: i32 = -9979;

fn resolve_api(host: &Discovery, backend: i32) -> i32 {
    if (0..=AUDIO_SCIENCE_HPI).contains(&backend) {
        return host.api_index(backend);
    }
    if backend > AUDIO_SCIENCE_HPI && backend != AUTO {
        for index in 0..host.api_count() {
            if host.describe(index).is_some_and(|api| api.kind == backend) {
                return index;
            }
        }
    }
    HOST_API_NOT_FOUND
}

pub(super) fn detect(host: &Discovery, backend: i32) -> Result<Vec<Device>, String> {
    let preferred = crate::platform::defaults().backend;
    let selected = if backend == AUTO { preferred } else { backend };
    let mut index = resolve_api(host, selected);
    // Only paHostApiNotFound permits a fallback. Preserve other errors.
    if index == HOST_API_NOT_FOUND {
        index = resolve_api(host, preferred);
    }
    let count = host.describe(index).map_or(0, |api| api.count);
    let mut devices = Vec::new();
    for local in 0..count {
        if let Some(device) = host.device(index, local)? {
            devices.push(device);
        }
    }
    Ok(enumerate(devices))
}

fn discover(host: &Discovery, include_devices: bool) -> Result<Vec<Backend>, String> {
    let count = host.api_count();
    if count <= 0 {
        return Err("No suitable audio backends found.".into());
    }
    let mut rows = Vec::new();
    for index in 0..count {
        let Some(api) = host.describe(index) else {
            continue;
        };
        if api.count < 1 {
            continue;
        }
        rows.push(Backend {
            index,
            name: crate::encoding::decode(&api.name, &[])?.into_owned(),
            count: api.count,
            devices: if include_devices {
                detect(host, api.kind)?
            } else {
                Vec::new()
            },
        });
    }
    Ok(rows)
}

pub(super) fn discover_names(host: &Discovery) -> Result<Vec<String>, String> {
    Ok(backend_names(discover(host, false)?))
}

pub(crate) fn discover_report(host: &Discovery) -> Result<String, String> {
    Ok(backend_report(&discover(host, true)?))
}

fn backend_names(backends: Vec<Backend>) -> Vec<String> {
    let mut names: Vec<_> = backends.into_iter().map(|b| b.name).collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn backend_report(backends: &[Backend]) -> String {
    const BRANCH: &str = "             └---";
    let mut text = String::from("PortAudio backends:\n");
    for b in backends {
        writeln!(
            text,
            "{BRANCH}#{}: {} ({} devices):",
            b.index, b.name, b.count
        )
        .unwrap();
        for d in &b.devices {
            writeln!(text, "      {BRANCH}#{}: {}", d.id, d.description()).unwrap();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_preserves_native_indices_and_menu_merges_duplicate_labels() {
        let backends = vec![
            Backend {
                index: 1,
                name: "MME".into(),
                count: 4,
                devices: vec![
                    Device {
                        id: 2,
                        name: "Mic".into(),
                        inputs: 2,
                        ..Device::default()
                    },
                    Device {
                        id: 3,
                        name: "USB".into(),
                        inputs: 1,
                        outputs: 2,
                        ..Device::default()
                    },
                ],
            },
            Backend {
                index: 3,
                name: "ASIO".into(),
                count: 1,
                ..Backend::default()
            },
            Backend {
                index: 4,
                name: "MME".into(),
                count: 1,
                ..Backend::default()
            },
        ];
        assert_eq!(
            backend_report(&backends),
            concat!(
                "PortAudio backends:\n",
                "             └---#1: MME (4 devices):\n",
                "                   └---#2: Mic (2 in)\n",
                "                   └---#3: USB (1 in, 2 out)\n",
                "             └---#3: ASIO (1 devices):\n",
                "             └---#4: MME (1 devices):\n"
            )
        );
        assert_eq!(backend_names(backends), ["ASIO", "MME"]);
        assert_eq!(backend_report(&[]), "PortAudio backends:\n");
    }
}
