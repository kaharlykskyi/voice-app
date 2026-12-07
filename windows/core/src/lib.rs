//! Voice для Windows: логіка, що не залежить від системи. Те саме, що Swift-версія для Mac,
//! ті самі файли даних і формати. Перевірені rust-anything частини підключаються з ../../shared/ported/*/src/port.rs.
pub mod aai;
pub mod cleanup;
pub mod dictation;
pub mod history;
pub mod keys;
pub mod log;
pub mod logic;
pub mod paths;
pub mod ported;
pub mod settings;
pub mod sounds;
pub mod text;
pub mod time;
pub mod update;
pub mod usage;
pub mod wav;
