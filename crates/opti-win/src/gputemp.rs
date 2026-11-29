//! Graphics card temperature: the same source as Task Manager (the display driver's performance
//! data, WDDM 2.7+, Windows 10 2004 and later). No administrator rights needed.

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTER_PERFDATA,
    D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, KMTQAITYPE_ADAPTERPERFDATA,
};

/// The hottest graphics card, °C. `None` — no driver reports a temperature (older Windows or
/// driver, a virtual machine, the basic display adapter).
pub fn hottest() -> Option<f32> {
    let mut list = D3DKMT_ENUMADAPTERS2::default();
    // SAFETY: the first call with no buffer only fills in the number of adapters.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 || list.NumAdapters == 0 {
        return None;
    }
    let mut adapters = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
    list.pAdapters = adapters.as_mut_ptr();
    // SAFETY: `pAdapters` holds `NumAdapters` entries.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return None;
    }
    adapters.truncate(list.NumAdapters as usize);
    let mut hottest: Option<f32> = None;
    for adapter in &adapters {
        let mut perf = D3DKMT_ADAPTER_PERFDATA::default();
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: adapter.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: (&raw mut perf).cast(),
            PrivateDriverDataSize: size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
        };
        // SAFETY: `perf` outlives the call and its size is passed.
        let ok = unsafe { D3DKMTQueryAdapterInfo(&mut query) } >= 0;
        // Tenths of a degree; 0 — this adapter does not report it.
        if ok && perf.Temperature > 0 {
            let celsius = perf.Temperature as f32 / 10.0;
            hottest = Some(hottest.map_or(celsius, |h| h.max(celsius)));
        }
        let close = D3DKMT_CLOSEADAPTER { hAdapter: adapter.hAdapter };
        // SAFETY: the handle came from `D3DKMTEnumAdapters2` and is closed once.
        unsafe { D3DKMTCloseAdapter(&close) };
    }
    hottest
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_reported_temperature_is_plausible() {
        // Not every PC reports one (virtual machines, old drivers); when it does, it is sane.
        if let Some(t) = super::hottest() {
            assert!((5.0..120.0).contains(&t), "{t} °C");
        }
    }
}
