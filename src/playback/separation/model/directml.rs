//! Pick the same DXGI adapter for the budget check and DirectML. Shared
//! system memory is deliberately excluded from the fast-path budget.
use windows::{
    Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO,
        IDXGIAdapter3, IDXGIFactory1,
    },
    core::Interface,
};

pub(super) fn adapter() -> Option<i32> {
    // SAFETY: the factory and adapters are owned COM interfaces kept alive
    // throughout the queries. Node zero is the default node, and the query
    // writes to a fully initialized DXGI_QUERY_VIDEO_MEMORY_INFO.
    #[allow(unsafe_code)]
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..)
            .map_while(|i| factory.EnumAdapters1(i).ok().map(|a| (i, a)))
            .filter_map(|(index, adapter)| {
                let dedicated = adapter.GetDesc1().ok()?.DedicatedVideoMemory as u64;
                let adapter: IDXGIAdapter3 = adapter.cast().ok()?;
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                adapter
                    .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                    .ok()?;
                let available = info.Budget.min(dedicated).saturating_sub(info.CurrentUsage);
                // Leave room for the display, game and driver allocations.
                (available >= 6 << 30).then_some((available, index as i32))
            })
            .max_by_key(|&(available, _)| available)
            .map(|(_, index)| index)
    }
}
