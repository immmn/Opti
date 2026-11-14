//! Списки інтерфейсу, що оновлюються на місці.
//!
//! Якщо замість списку щоразу підставляти новий, Slint перебудовує всі його елементи:
//! зникає відгук під курсором (новий елемент «не знає», що курсор над ним) і росте
//! зайва робота. Тому список живе довше за одне оновлення, а змінюються лише рядки,
//! що справді змінились.

use slint::{Model, ModelRc, VecModel};
use std::rc::Rc;

/// Переносить рядки в модель: змінює лише ті, що відрізняються; кількість — лише коли змінилась.
pub fn sync<T: Clone + PartialEq + 'static>(model: &Rc<VecModel<T>>, rows: Vec<T>) {
    if model.row_count() == rows.len() {
        for (i, row) in rows.into_iter().enumerate() {
            if model.row_data(i).as_ref() != Some(&row) {
                model.set_row_data(i, row);
            }
        }
    } else {
        model.set_vec(rows);
    }
}

/// Прив'язує модель до властивості вікна, якщо ще не прив'язана (наприклад, після
/// перебудови вікна), і оновлює її рядки.
pub fn bind<T: Clone + PartialEq + 'static>(
    model: &Rc<VecModel<T>>,
    rows: Vec<T>,
    get: impl Fn() -> ModelRc<T>,
    set: impl Fn(ModelRc<T>),
) {
    sync(model, rows);
    let wanted = ModelRc::from(model.clone());
    if get() != wanted {
        set(wanted);
    }
}
