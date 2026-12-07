//! Оновлення (як на Mac): через 10 с після старту, далі кожні 6 год і на «Перевірити зараз» — останній випуск
//! на GitHub (voice_core::update). Є новіша — блок у панелі, рядок у «Налаштуваннях», пункт у треї.
//! «Оновити»: встановлювач у %TEMP% (з відсотками, перевірка розміру й SHA-256), далі — щойно Voice нічого
//! не записує й не розпізнає — встановлювач тихо (/VERYSILENT … /UPDATE=1), а Voice закривається;
//! встановлювач сам запускає нову версію, і вона один раз показує «Оновлено до …».
//! Збої зв'язку й ліміти GitHub — лише в журнал.
use super::{Controller, ShellCmd, Timer, UserEvent};
use crate::i18n::tf;
use crate::model::{Phase, UpdateView};
use crate::platform;
use std::path::PathBuf;
use voice_bar::{BarState, BarTint};
use voice_core::update::{self, current_version, Release};
use voice_core::vlog;

impl Controller {
    /// Старт: щойно оновились — сказати «Оновлено до …» (один раз); перша перевірка — за 10 с.
    pub(super) fn update_launch(&mut self) {
        if let Some(from) = self.settings.updated_from.take() {
            self.settings.save();
            let now = current_version();
            if update::is_newer(now, &from) {
                vlog!("оновлено: {from} → {now}");
                self.bar.show(BarState::message("checkmark", BarTint::Success, &tf("Оновлено до {0}", &[&now]), None), Some(3.0));
            } else {
                vlog!("оновлення: версія лишилась {now} (було {from})");
            }
        }
        self.after(update::FIRST_CHECK_SECONDS, Timer::UpdateCheck);
    }

    /// Новий стан оновлення: панель, «Налаштування» і пункт у треї.
    fn set_update(&mut self, v: UpdateView) {
        if self.update != v {
            self.update = v;
            self.panel.update = self.update.clone();
            self.prefs.update = self.update.clone();
            self.shell.push(ShellCmd::UpdateMenu);
        }
    }

    /// Пункт меню трею: «Оновити до 1.3.0» (і чи його можна натиснути); None — пункту немає.
    pub fn update_menu(&self) -> Option<(String, bool)> {
        self.update.offered().map(|v| (tf("Оновити до {0}", &[&v]), self.update.can_start()))
    }

    /// Сторінка випуску («Що нового», «Завантажити вручну»).
    pub fn open_release_page(&mut self) {
        let page = self.update_release.as_ref().map(|r| r.page.clone()).unwrap_or_else(|| update::RELEASES_PAGE.into());
        platform::open_url(&page);
    }

    /// Перевірити, чи є новіша версія (у фоні). `manual` — «Перевірити зараз».
    pub fn check_updates(&mut self, manual: bool) {
        if self.update_checking || matches!(self.update, UpdateView::Downloading(..) | UpdateView::Installing(_)) {
            return;
        }
        self.update_checking = true;
        if matches!(self.update, UpdateView::Unknown | UpdateView::Latest) {
            self.update_before_check = self.update.clone();
            self.set_update(UpdateView::Checking);
        }
        let n = self.notifier.clone();
        std::thread::spawn(move || {
            let result = update::check(&update::update_url(), current_version());
            n.send(UserEvent::UpdateChecked { result, manual });
        });
    }

    pub(super) fn update_checked(&mut self, result: Result<Option<Release>, String>, manual: bool) {
        self.update_checking = false;
        // поки перевіряли, почали завантажувати чи ставити — нічого не міняти
        if matches!(self.update, UpdateView::Downloading(..) | UpdateView::Installing(_)) {
            return;
        }
        match result {
            Ok(Some(rel)) => {
                let shown = self.update.offered().map(String::from);
                if shown.as_deref() != Some(rel.version.as_str()) {
                    vlog!("оновлення: є {}", rel.version);
                    self.set_update(UpdateView::Available(rel.version.clone()));
                }
                self.update_release = Some(rel);
            }
            Ok(None) => {
                if manual {
                    vlog!("оновлення: {} — найновіша", current_version());
                }
                // новішої немає (наприклад, випуск забрали) — і пропозиції більше немає
                self.update_release = None;
                self.set_update(UpdateView::Latest);
            }
            Err(why) => {
                vlog!("оновлення: не перевірено ({why})");
                if self.update == UpdateView::Checking {
                    let before = std::mem::take(&mut self.update_before_check);
                    self.set_update(before);
                }
            }
        }
        self.refresh();
    }

    /// «Оновити» / «Спробувати ще»: завантажити встановлювач (у фоні, з відсотками).
    pub fn start_update(&mut self) {
        if !self.update.can_start() {
            return;
        }
        let Some(rel) = self.update_release.clone() else { return };
        self.set_update(UpdateView::Downloading(rel.version.clone(), 0));
        let n = self.notifier.clone();
        std::thread::spawn(move || {
            let path = update::installer_path(&rel.version);
            let mut last = 0u8;
            let r = update::download(&rel.asset, &path, &mut |done, total| {
                let p = update::percent(done, total);
                if p != last {
                    last = p;
                    n.send(UserEvent::UpdateProgress(p));
                }
            });
            n.send(UserEvent::UpdateDownloaded(r.map(|_| path)));
        });
        self.refresh();
    }

    pub(super) fn update_progress(&mut self, p: u8) {
        if let UpdateView::Downloading(v, _) = &self.update {
            let v = v.clone();
            self.set_update(UpdateView::Downloading(v, p));
        }
    }

    pub(super) fn update_downloaded(&mut self, r: Result<PathBuf, String>) {
        let UpdateView::Downloading(v, _) = self.update.clone() else { return };
        match r {
            Ok(path) => {
                vlog!("оновлення: завантажено {v}");
                self.update_ready = Some(path);
                self.update_waiting_logged = false;
                self.set_update(UpdateView::Installing(v));
                self.install_when_idle();
            }
            Err(why) => {
                vlog!("оновлення: не завантажено {v} ({why})");
                self.set_update(UpdateView::Failed(v));
            }
        }
        self.refresh();
    }

    /// Ніколи не перебивати: поки йде запис, розпізнавання, повтор чи вставка — чекати.
    fn update_busy(&self) -> bool {
        self.phase != Phase::Idle || self.current.is_some() || !self.retrying.is_empty() || self.restore_pending
    }

    pub(super) fn install_when_idle(&mut self) {
        if self.update_ready.is_none() {
            return;
        }
        if self.update_busy() {
            if !self.update_waiting_logged {
                self.update_waiting_logged = true;
                vlog!("оновлення: чекаю, поки скінчиться диктовка");
            }
            self.after(1.0, Timer::UpdateInstall);
            return;
        }
        let Some(path) = self.update_ready.take() else { return };
        let v = self.update.offered().unwrap_or("?").to_string();
        // нова версія побачить, з якої оновились, і скаже «Оновлено до …»
        self.settings.updated_from = Some(current_version().to_string());
        self.settings.save();
        vlog!("оновлення: ставлю {v}");
        match platform::run_installer(&path) {
            // встановлювач закриє й замінить Voice.exe, а потім запустить нову версію; вихід — як із меню
            Ok(()) => self.shell.push(ShellCmd::Quit),
            Err(e) => {
                vlog!("оновлення: встановлювач не запустився ({e})");
                self.settings.updated_from = None;
                self.settings.save();
                let _ = std::fs::remove_file(&path);
                self.set_update(UpdateView::Failed(v));
                self.refresh();
            }
        }
    }

    /// Планова перевірка (і наступна — за 6 год). Заразом прибрати встановлювач, яким сюди оновились.
    pub(super) fn update_timer(&mut self) {
        let _ = std::fs::remove_file(update::installer_path(current_version()));
        self.check_updates(false);
        self.after(update::CHECK_EVERY_SECONDS, Timer::UpdateCheck);
    }
}
