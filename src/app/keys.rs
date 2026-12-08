//! Keyboard dispatch. Global shortcuts are handled first, then per-tab
//! navigation; modals, help and the process filter capture keys before that.

use super::App;
use crate::app::state::{SettingsPane, Tab};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    pub fn on_key(&mut self, key: KeyEvent) {
        self.needs_redraw = true;
        if self.help {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q')
            ) {
                self.help = false;
            }
            return;
        }
        if let Some(modal) = self.modal.take() {
            self.handle_modal(key, modal);
            return;
        }
        if self.processes.filtering {
            self.on_filter_key(key);
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => self.quit = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('t') | KeyCode::Char('T') => self.cycle_theme(),
            KeyCode::Char('f') | KeyCode::Char('F') => self.toggle_freeze(),
            KeyCode::Char('r') => self.request_refresh(),
            // Capital R refreshes outside Settings, where it resets config.
            KeyCode::Char('R') if self.tab != Tab::Settings => self.request_refresh(),
            KeyCode::Tab => self.next_tab(),
            KeyCode::BackTab => self.prev_tab(),
            KeyCode::Char(c @ '1'..='7') => {
                self.set_tab(Tab::from_index((c as u8 - b'1') as usize));
            }
            _ => self.on_tab_key(key),
        }
    }

    fn on_tab_key(&mut self, key: KeyEvent) {
        match self.tab {
            Tab::Overview => self.on_overview_key(key),
            Tab::Processes => self.on_processes_key(key),
            Tab::Hardware => self.on_scroll_key(key, &mut ScrollTarget::Hardware),
            Tab::Storage => self.on_storage_key(key),
            Tab::Network => self.on_network_key(key),
            Tab::Logs => self.on_logs_key(key),
            Tab::Settings => self.on_settings_key(key),
        }
    }

    fn on_overview_key(&mut self, key: KeyEvent) {
        let len = self.enabled_widgets().len();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.overview_selected = self.overview_selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if len > 0 {
                    self.overview_selected = (self.overview_selected + 1).min(len - 1);
                }
            }
            KeyCode::PageUp => self.overview_selected = self.overview_selected.saturating_sub(3),
            KeyCode::PageDown => {
                if len > 0 {
                    self.overview_selected = (self.overview_selected + 3).min(len - 1);
                }
            }
            KeyCode::Home => self.overview_selected = 0,
            KeyCode::End => self.overview_selected = len.saturating_sub(1),
            KeyCode::Char(' ') | KeyCode::Delete => {
                if let Some(widget) = self.selected_widget() {
                    let enabled = self.config.widget_enabled(widget);
                    self.config.widgets.get_mut(widget).enabled = !enabled;
                    self.persist();
                    self.invalidate_widget(widget);
                    self.toast(format!(
                        "{widget} {}",
                        if enabled {
                            "hidden from dashboard"
                        } else {
                            "shown on dashboard"
                        }
                    ));
                    let new_len = self.enabled_widgets().len();
                    self.overview_selected = self.overview_selected.min(new_len.saturating_sub(1));
                }
            }
            KeyCode::Enter => {
                if let Some(widget) = self.selected_widget() {
                    if let Some(pos) = self
                        .config
                        .dashboard
                        .order
                        .iter()
                        .position(|w| *w == widget)
                    {
                        self.settings.widget_sel = pos;
                    }
                    self.settings.focus = SettingsPane::Details;
                    self.settings.detail_sel = 0;
                    self.set_tab(Tab::Settings);
                }
            }
            _ => {}
        }
    }

    fn on_processes_key(&mut self, key: KeyEvent) {
        let len = self.processes_for_display().len();
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.processes.list.up(),
            KeyCode::Down | KeyCode::Char('j') => self.processes.list.down(len),
            KeyCode::PageUp => self.processes.list.page_up(10),
            KeyCode::PageDown => self.processes.list.page_down(len, 10),
            KeyCode::Home => self.processes.list.home(),
            KeyCode::End => self.processes.list.end(len),
            KeyCode::Char('/') => self.processes.filtering = true,
            KeyCode::Esc => {
                self.processes.filter.clear();
                self.processes.list.home();
            }
            _ => {}
        }
        self.processes.list.clamp(len, 10);
    }

    fn on_filter_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => self.processes.filtering = false,
            KeyCode::Esc => {
                self.processes.filtering = false;
                self.processes.filter.clear();
            }
            KeyCode::Backspace => {
                self.processes.filter.pop();
            }
            KeyCode::Char(c) => self.processes.filter.push(c),
            _ => {}
        }
        self.processes.list.home();
    }

    fn on_storage_key(&mut self, key: KeyEvent) {
        let (dev_len, mnt_len) = self
            .snapshot
            .as_ref()
            .map(|s| (s.disks.len(), s.mounts.len()))
            .unwrap_or((0, 0));
        match key.code {
            KeyCode::Left | KeyCode::Char('h') => self.storage.focus = 0,
            KeyCode::Right | KeyCode::Char('l') => self.storage.focus = 1,
            KeyCode::Up | KeyCode::Char('k') => {
                if self.storage.focus == 0 {
                    self.storage.devices.up();
                } else {
                    self.storage.mounts.up();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.storage.focus == 0 {
                    self.storage.devices.down(dev_len);
                } else {
                    self.storage.mounts.down(mnt_len);
                }
            }
            KeyCode::PageUp => {
                if self.storage.focus == 0 {
                    self.storage.devices.page_up(10);
                } else {
                    self.storage.mounts.page_up(10);
                }
            }
            KeyCode::PageDown => {
                if self.storage.focus == 0 {
                    self.storage.devices.page_down(dev_len, 10);
                } else {
                    self.storage.mounts.page_down(mnt_len, 10);
                }
            }
            KeyCode::Home => {
                if self.storage.focus == 0 {
                    self.storage.devices.home();
                } else {
                    self.storage.mounts.home();
                }
            }
            KeyCode::End => {
                if self.storage.focus == 0 {
                    self.storage.devices.end(dev_len);
                } else {
                    self.storage.mounts.end(mnt_len);
                }
            }
            KeyCode::Enter => {
                if let Some(snap) = &self.snapshot {
                    if let Some(dev) = snap.disks.get(self.storage.devices.selected) {
                        let name = dev.name.clone();
                        self.config.widgets.disk.device = name.clone();
                        self.persist();
                        self.invalidate_widget(crate::config::WidgetId::Disk);
                        self.toast(format!("Disk widget: {name}"));
                    }
                }
            }
            _ => {}
        }
        self.storage.devices.clamp(dev_len, 10);
        self.storage.mounts.clamp(mnt_len, 10);
    }

    fn on_network_key(&mut self, key: KeyEvent) {
        let len = self.snapshot.as_ref().map(|s| s.network.len()).unwrap_or(0);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.network.up(),
            KeyCode::Down | KeyCode::Char('j') => self.network.down(len),
            KeyCode::PageUp => self.network.page_up(8),
            KeyCode::PageDown => self.network.page_down(len, 8),
            KeyCode::Home => self.network.home(),
            KeyCode::End => self.network.end(len),
            KeyCode::Enter => {
                if let Some(snap) = &self.snapshot {
                    if let Some(iface) = snap.network.get(self.network.selected) {
                        let name = iface.name.clone();
                        self.config.widgets.network.device = name.clone();
                        self.persist();
                        self.invalidate_widget(crate::config::WidgetId::Network);
                        self.toast(format!("Network widget: {name}"));
                    }
                }
            }
            _ => {}
        }
        self.network.clamp(len, 8);
    }

    fn on_logs_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.logs_scroll = self.logs_scroll.saturating_sub(1)
            }
            KeyCode::Down | KeyCode::Char('j') => self.logs_scroll += 1,
            KeyCode::PageUp => self.logs_scroll = self.logs_scroll.saturating_sub(10),
            KeyCode::PageDown => self.logs_scroll += 10,
            KeyCode::Home => self.logs_scroll = 0,
            KeyCode::End => self.logs_scroll = usize::MAX / 2,
            KeyCode::Char('c') => {
                self.logs.clear();
                self.logs_scroll = 0;
                self.push_log(crate::collect::LogLevel::Info, "app", "log cleared");
            }
            _ => {}
        }
    }

    fn on_scroll_key(&mut self, key: KeyEvent, target: &mut ScrollTarget) {
        let scroll = match target {
            ScrollTarget::Hardware => &mut self.hardware_scroll,
        };
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *scroll += 1,
            KeyCode::PageUp => *scroll = scroll.saturating_sub(10),
            KeyCode::PageDown => *scroll += 10,
            KeyCode::Home => *scroll = 0,
            KeyCode::End => *scroll = usize::MAX / 2,
            _ => {}
        }
    }
}

enum ScrollTarget {
    Hardware,
}
