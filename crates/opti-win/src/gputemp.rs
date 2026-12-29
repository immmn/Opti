//! Graphics cards and their sensors: the same source as Task Manager (the display driver's
//! performance data, WDDM 2.7+, Windows 10 2004 and later). No administrator rights needed.

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTEnumAdapters2, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERREGISTRYINFO,
    D3DKMT_ADAPTERTYPE, D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTER_PERFDATACAPS, D3DKMT_CLOSEADAPTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, D3DKMT_SEGMENTSIZEINFO, KMTQAITYPE_ADAPTERPERFDATA,
    KMTQAITYPE_ADAPTERPERFDATA_CAPS, KMTQAITYPE_ADAPTERREGISTRYINFO, KMTQAITYPE_ADAPTERTYPE, KMTQAITYPE_GETSEGMENTSIZE,
    KMTQUERYADAPTERINFOTYPE,
};

/// One graphics card now.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// Windows' id of the adapter until the next restart: the load counter names it too.
    pub luid: u64,
    pub name: String,
    /// Part of the processor, with no memory of its own to speak of.
    pub integrated: bool,
    /// °C, when the driver reports it.
    pub temperature: Option<f32>,
    /// Fan speed, turns per minute, when the driver reports it.
    pub fan: Option<u32>,
}

/// Bits of `D3DKMT_ADAPTERTYPE`.
const RENDERS: u32 = 1;
const SOFTWARE: u32 = 1 << 2;
const HYBRID_DISCRETE: u32 = 1 << 4;
const HYBRID_INTEGRATED: u32 = 1 << 5;
const INDIRECT_DISPLAY: u32 = 1 << 6;
/// Integrated graphics borrow the PC's memory and keep at most this much for themselves.
const INTEGRATED_MEMORY: u64 = 600 << 20;

fn ask<T: Default>(adapter: u32, what: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
    let mut answer = T::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: what,
        pPrivateDriverData: (&raw mut answer).cast(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    // SAFETY: `answer` outlives the call and its size is passed.
    (unsafe { D3DKMTQueryAdapterInfo(&mut query) } >= 0).then_some(answer)
}

fn card(adapter: &D3DKMT_ADAPTERINFO) -> Option<Card> {
    let kind = ask::<D3DKMT_ADAPTERTYPE>(adapter.hAdapter, KMTQAITYPE_ADAPTERTYPE)?;
    // SAFETY: every bit pattern is a valid `Value`.
    let kind = unsafe { kind.Anonymous.Value };
    if kind & RENDERS == 0 || kind & (SOFTWARE | INDIRECT_DISPLAY) != 0 {
        return None;
    }
    let memory = ask::<D3DKMT_SEGMENTSIZEINFO>(adapter.hAdapter, KMTQAITYPE_GETSEGMENTSIZE)
        .map_or(u64::MAX, |m| m.DedicatedVideoMemorySize);
    let name = ask::<D3DKMT_ADAPTERREGISTRYINFO>(adapter.hAdapter, KMTQAITYPE_ADAPTERREGISTRYINFO).map(|r| {
        let end = r.AdapterString.iter().position(|c| *c == 0).unwrap_or(r.AdapterString.len());
        String::from_utf16_lossy(&r.AdapterString[..end])
    });
    let perf = ask::<D3DKMT_ADAPTER_PERFDATA>(adapter.hAdapter, KMTQAITYPE_ADAPTERPERFDATA).unwrap_or_default();
    let caps =
        ask::<D3DKMT_ADAPTER_PERFDATACAPS>(adapter.hAdapter, KMTQAITYPE_ADAPTERPERFDATA_CAPS).unwrap_or_default();
    let id = adapter.AdapterLuid;
    Some(Card {
        luid: u64::from(id.HighPart as u32) << 32 | u64::from(id.LowPart),
        name: name.unwrap_or_default(),
        integrated: kind & HYBRID_INTEGRATED != 0 || (kind & HYBRID_DISCRETE == 0 && memory < INTEGRATED_MEMORY),
        // Tenths of a degree; 0 — this adapter does not report it.
        temperature: (perf.Temperature > 0).then(|| perf.Temperature as f32 / 10.0),
        // A fan that stands still has a top speed; one the driver knows nothing of has none.
        fan: (perf.FanRPM > 0 || caps.MaxFanRPM > 0).then_some(perf.FanRPM),
    })
}

/// The real graphics cards, separate ones first. `None` — Windows did not answer this time.
pub fn cards() -> Option<Vec<Card>> {
    let mut list = D3DKMT_ENUMADAPTERS2::default();
    // SAFETY: the first call with no buffer only fills in the number of adapters.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return None;
    }
    let mut adapters = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
    list.pAdapters = adapters.as_mut_ptr();
    // SAFETY: `pAdapters` holds `NumAdapters` entries.
    if unsafe { D3DKMTEnumAdapters2(&mut list) } < 0 {
        return None;
    }
    adapters.truncate(list.NumAdapters as usize);
    let mut cards = Vec::new();
    for adapter in &adapters {
        cards.extend(card(adapter));
        let close = D3DKMT_CLOSEADAPTER { hAdapter: adapter.hAdapter };
        // SAFETY: the handle came from `D3DKMTEnumAdapters2` and is closed once.
        unsafe { D3DKMTCloseAdapter(&close) };
    }
    cards.sort_by_key(|c| c.integrated);
    Some(cards)
}

/// The hottest graphics card, °C. `None` — no driver reports a temperature (older Windows or
/// driver, a virtual machine, the basic display adapter).
pub fn hottest(cards: &[Card]) -> Option<f32> {
    cards.iter().filter_map(|c| c.temperature).reduce(f32::max)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_reported_temperature_is_plausible() {
        // Not every PC reports one (virtual machines, old drivers); when it does, it is sane.
        if let Some(t) = super::hottest(&super::cards().unwrap_or_default()) {
            assert!((5.0..120.0).contains(&t), "{t} °C");
        }
    }

    #[test]
    fn cards_have_names_and_their_own_ids() {
        let cards = super::cards().expect("Windows answers");
        eprintln!("{cards:?}");
        assert!(cards.iter().all(|c| !c.name.is_empty()));
        let mut ids: Vec<u64> = cards.iter().map(|c| c.luid).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), cards.len());
    }
}
