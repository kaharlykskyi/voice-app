//! Voice для Windows: модулі програми (бінарник — main.rs). Окремою бібліотекою — щоб приклади
//! (перевірка вигляду) могли малювати ті самі екрани без вікон.
pub mod audio;
pub mod barview;
pub mod controller;
pub mod gui;
pub mod i18n;
pub mod icons;
pub mod model;
pub mod platform;
pub mod sounds;
pub mod theme;
pub mod trayicon;
pub mod ui;
pub mod windows_ui;
