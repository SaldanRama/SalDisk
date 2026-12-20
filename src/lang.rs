//! Bahasa tampilan. Kedua bahasa ditulis berdampingan di tempat dipakainya, jadi terjemahan yang lupa dibuat tidak bisa dikompilasi.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Id,
    En,
}

#[cfg(not(test))]
mod state {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static ENGLISH: AtomicBool = AtomicBool::new(false);
    pub fn get() -> bool {
        ENGLISH.load(Relaxed)
    }
    pub fn set(on: bool) {
        ENGLISH.store(on, Relaxed)
    }
}

/// Uji berjalan bersamaan di banyak thread, jadi bahasanya dipisah per thread.
#[cfg(test)]
mod state {
    use std::cell::Cell;
    thread_local!(static ENGLISH: Cell<bool> = const { Cell::new(false) });
    pub fn get() -> bool {
        ENGLISH.get()
    }
    pub fn set(on: bool) {
        ENGLISH.set(on)
    }
}

pub fn en() -> bool {
    state::get()
}

pub fn set(l: Lang) {
    state::set(l == Lang::En)
}

/// Teks tetap: `t!("Batal", "Cancel")`.
#[macro_export]
macro_rules! t {
    ($id:expr, $en:expr $(,)?) => {
        if $crate::lang::en() { $en } else { $id }
    };
}

/// Teks berisi nilai: `f!("{} kosong", "{} free", x)`.
#[macro_export]
macro_rules! f {
    ($id:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::en() { format!($en $(, $a)*) } else { format!($id $(, $a)*) }
    };
}
