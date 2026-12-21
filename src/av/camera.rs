#[cfg(performous_avdevice)]
pub(crate) fn register() {
    use std::sync::Once;
    // SAFETY: libavdevice's global registration is called once before
    // opening any camera or enumerating DirectShow sources.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn avdevice_register_all();
    }
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| avdevice_register_all());
}

#[cfg(all(windows, performous_avdevice))]
pub(crate) fn name(id: i32) -> Option<String> {
    use super::*;
    use abistr::CStrPtr;

    enum Driver {}
    resource!(Devices, avdevice_free_list_devices);
    // SAFETY: the list owns all descriptions and their strings. The
    // header accessors check both device and media indexes. Copy the
    // selected name before dropping the list on every exit path.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn av_find_input_format(name: CStrPtr<'_>) -> Option<Handle<'static, Driver>>;
        safe fn avdevice_list_input_sources(
            driver: Handle<'_, Driver>,
            name: Null,
            options: Null,
            list: &mut Option<Owner<Devices>>,
        ) -> i32;
        safe fn performous_av_device_name(list: Handle<'_, Devices>, index: i32) -> CStrPtr<'_>;
        safe fn performous_av_media_type(list: Handle<'_, Devices>, index: i32, media: i32) -> i32;
    }

    register();
    let id = usize::try_from(id).ok()?;
    let driver = av_find_input_format(c"dshow".into())?;
    let mut devices = None;
    let count = avdevice_list_input_sources(driver, NONE, NONE, &mut devices);
    let list = devices?;
    let index = (0..count)
        .filter(|&index| {
            (0..)
                .map(|media| performous_av_media_type(list.handle(), index, media))
                .take_while(|&kind| kind != i32::MIN)
                .any(|kind| kind == 0)
        })
        .nth(id)?;
    let name = performous_av_device_name(list.handle(), index);
    Some(name.to_str().ok()?.to_owned())
}
