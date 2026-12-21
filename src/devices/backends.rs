//! The settings menu sorts and deduplicates backend names. The diagnostic
//! tree retains PortAudio's enumeration order and its unfiltered counts.
use super::{
    enumerate,
    ffi::{Device, Discovery, Lookup},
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

pub(super) fn resolve_api(host: &Discovery, backend: i32) -> Result<Lookup, String> {
    if (0..=AUDIO_SCIENCE_HPI).contains(&backend) {
        let index = host.api_index(backend);
        // Only paHostApiNotFound permits a fallback. Preserve other errors.
        return Ok(Lookup {
            index,
            missing: index == HOST_API_NOT_FOUND,
        });
    }
    if backend > AUDIO_SCIENCE_HPI && backend != AUTO {
        for index in 0..host.api_count() {
            let api = host.describe(index).map_err(|e| e.to_string())?;
            if api.available && api.kind == backend {
                return Ok(Lookup {
                    index,
                    missing: false,
                });
            }
        }
    }
    Ok(Lookup {
        index: HOST_API_NOT_FOUND,
        missing: true,
    })
}

// Live queries copy labels from PortAudio. Scripted descriptors borrow
// bytes from the fixture and use the same two conversions.
fn menu_label(bytes: impl AsRef<[u8]>) -> Result<String, std::str::Utf8Error> {
    std::str::from_utf8(bytes.as_ref()).map(str::to_owned)
}

fn device_label(bytes: impl AsRef<[u8]>) -> Result<String, String> {
    Ok(crate::encoding::decode(bytes.as_ref(), &[])?.into_owned())
}

pub(crate) fn backend_name(host: &Discovery, id: i32) -> Result<(i32, Option<String>), String> {
    let index = resolve_api(host, id)?.index;
    if index < 0 {
        return Ok((index, None));
    }
    let api = host.describe(index).map_err(|e| e.to_string())?;
    // Settings use the original UTF-8 name even for a driver with no
    // devices. The diagnostic report separately decodes the host encoding.
    let name = api
        .available
        .then(|| menu_label(api.name))
        .transpose()
        .map_err(|_| "data for rust::String is not utf-8")?;
    Ok((index, name))
}

pub(super) fn preferred_backend() -> i32 {
    crate::platform::defaults().backend
}

pub(super) fn detect(host: &Discovery, backend: i32) -> Result<Vec<Device>, String> {
    let preferred = preferred_backend();
    let selected = if backend == AUTO { preferred } else { backend };
    let mut api = resolve_api(host, selected)?;
    if api.missing {
        api = resolve_api(host, preferred)?;
    }
    let count = host.describe(api.index).map_err(|e| e.to_string())?.count;
    let mut devices = Vec::new();
    for local in 0..count {
        let info = host.device(api.index, local).map_err(|e| e.to_string())?;
        if info.name.is_empty() {
            continue;
        }
        let name = device_label(info.name)?;
        devices.push(Device {
            id: local,
            index: info.index,
            name,
            inputs: info.inputs,
            outputs: info.outputs,
            ..Default::default()
        });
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
        let api = host.describe(index).map_err(|e| e.to_string())?;
        if api.count < 1 {
            continue;
        }
        rows.push(Backend {
            index,
            name: device_label(api.name)?,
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
