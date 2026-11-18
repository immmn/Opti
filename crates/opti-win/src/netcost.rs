//! Чи лімітне з'єднання (мобільний трафік): `INetworkCostManager` з Windows 8.

use std::ptr::null;
use windows::Win32::Networking::NetworkListManager::{
    INetworkCostManager, NetworkListManager, NLM_CONNECTION_COST_FIXED, NLM_CONNECTION_COST_OVERDATALIMIT,
    NLM_CONNECTION_COST_ROAMING, NLM_CONNECTION_COST_VARIABLE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

/// `RPC_E_CHANGED_MODE`: потік уже ініціалізовано як STA; COM придатний, але `CoUninitialize` не наш.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

/// Чи з'єднання лімітне (для всієї машини). Не вдалося визначити — так, лімітне:
/// зайве підтвердження дешевше за витрачений трафік.
pub fn metered() -> bool {
    // SAFETY: звичайна ініціалізація COM для поточного потоку.
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let owns_init = hr.is_ok();
    if !owns_init && hr.0 != RPC_E_CHANGED_MODE {
        return from_cost(None);
    }
    // Інтерфейс звільняється всередині `cost` — до `CoUninitialize`.
    let cost = cost();
    if owns_init {
        // SAFETY: парний до успішного `CoInitializeEx` вище.
        unsafe { CoUninitialize() };
    }
    from_cost(cost)
}

/// Біти `NLM_CONNECTION_COST` для всієї машини (без адреси призначення).
fn cost() -> Option<u32> {
    // SAFETY: CLSID відомий, COM у потоці ініціалізовано.
    let manager: INetworkCostManager = unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) }.ok()?;
    let mut cost = 0u32;
    // SAFETY: живий інтерфейс; null — вартість для всієї машини.
    unsafe { manager.GetCost(&mut cost, null()) }.ok()?;
    Some(cost)
}

/// Лімітне — будь-який із бітів «фіксований тариф», «змінний», «понад ліміт», «роумінг».
fn from_cost(cost: Option<u32>) -> bool {
    let limited = NLM_CONNECTION_COST_FIXED.0
        | NLM_CONNECTION_COST_VARIABLE.0
        | NLM_CONNECTION_COST_OVERDATALIMIT.0
        | NLM_CONNECTION_COST_ROAMING.0;
    cost.is_none_or(|cost| cost & limited as u32 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Networking::NetworkListManager::NLM_CONNECTION_COST_UNRESTRICTED;

    #[test]
    fn metered_answers_without_panic() {
        // Значення залежить від ПК; перевіряємо лише, що відповідь є і швидка.
        let started = Instant::now();
        let _ = metered();
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }

    #[test]
    fn cost_bits_decide_metered() {
        assert!(!from_cost(Some(NLM_CONNECTION_COST_UNRESTRICTED.0 as u32)));
        assert!(from_cost(Some(NLM_CONNECTION_COST_FIXED.0 as u32)));
        assert!(from_cost(Some((NLM_CONNECTION_COST_UNRESTRICTED.0 | NLM_CONNECTION_COST_ROAMING.0) as u32)));
        assert!(from_cost(None), "не вдалося визначити — вважаємо лімітним");
    }
}
