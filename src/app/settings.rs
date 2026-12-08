//! Settings tab: widget/metric customization, device selection, refresh
//! intervals and modal editors. All changes are written atomically to the
//! XDG configuration file.

use super::state::{DetailRow, Modal, SettingsPane};
use super::App;
use crate::config::{self, WidgetId};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn detail_rows(widget: WidgetId) -> Vec<DetailRow> {
    let mut rows = vec![DetailRow::Refresh];
    if !matches!(widget, WidgetId::Cpu | WidgetId::Memory) {
        rows.push(DetailRow::Device);
    }
    rows.push(DetailRow::Compact);
    for def in config::metrics_for(widget) {
        rows.push(DetailRow::Metric(def.id.to_string()));
    }
    rows
}

impl App {
    pub fn selected_settings_widget(&self) -> WidgetId {
        self.config
            .dashboard
            .order
            .get(self.settings.widget_sel)
            .copied()
            .unwrap_or(WidgetId::Cpu)
    }

    pub fn invalidate_widget(&mut self, widget: WidgetId) {
        self.widget_seen.remove(&widget);
        self.force_refresh
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.needs_redraw = true;
    }

    pub fn toggle_metric(&mut self, widget: WidgetId, id: &str) {
        let label = if self.config.widgets.get(widget).metric_enabled(id) {
            "disabled"
        } else {
            "enabled"
        };
        {
            let cfg = self.config.widgets.get_mut(widget);
            if let Some(pos) = cfg.metrics.iter().position(|m| m == id) {
                cfg.metrics.remove(pos);
            } else {
                cfg.metrics.push(id.to_string());
            }
        }
        self.persist();
        self.invalidate_widget(widget);
        self.toast(format!("{widget} metric {id} {label}"));
    }

    pub fn on_settings_key(&mut self, key: KeyEvent) {
        match self.settings.focus {
            SettingsPane::Widgets => self.on_settings_widgets(key),
            SettingsPane::Details => self.on_settings_details(key),
        }
    }

    fn on_settings_widgets(&mut self, key: KeyEvent) {
        let len = self.config.dashboard.order.len();
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if shift {
                    self.move_widget(-1);
                } else {
                    self.settings.widget_sel = self.settings.widget_sel.saturating_sub(1);
                    self.settings.detail_sel = 0;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if shift {
                    self.move_widget(1);
                } else {
                    self.settings.widget_sel =
                        (self.settings.widget_sel + 1).min(len.saturating_sub(1));
                    self.settings.detail_sel = 0;
                }
            }
            KeyCode::Right | KeyCode::Enter => {
                self.settings.focus = SettingsPane::Details;
                self.settings.detail_sel = 0;
            }
            KeyCode::Char(' ') => {
                let widget = self.selected_settings_widget();
                let enabled = self.config.widget_enabled(widget);
                self.config.widgets.get_mut(widget).enabled = !enabled;
                self.persist();
                self.invalidate_widget(widget);
                self.toast(format!(
                    "{widget} {}",
                    if enabled { "disabled" } else { "enabled" }
                ));
            }
            KeyCode::Char('a') | KeyCode::Char('A') => {
                let widget = self.selected_settings_widget();
                self.config.widgets.get_mut(widget).enabled = true;
                self.persist();
                self.invalidate_widget(widget);
            }
            KeyCode::Delete => {
                let widget = self.selected_settings_widget();
                self.config.widgets.get_mut(widget).enabled = false;
                self.persist();
                self.invalidate_widget(widget);
                self.toast(format!("{widget} removed from dashboard"));
            }
            KeyCode::Char('R') => {
                self.modal = Some(Modal::ConfirmReset {
                    yes_selected: false,
                });
            }
            _ => {}
        }
    }

    fn move_widget(&mut self, delta: isize) {
        let len = self.config.dashboard.order.len();
        if len < 2 {
            return;
        }
        let idx = self.settings.widget_sel.min(len - 1);
        let target = (idx as isize + delta).clamp(0, len as isize - 1) as usize;
        if target != idx {
            self.config.dashboard.order.swap(idx, target);
            self.settings.widget_sel = target;
            self.persist();
            self.toast("Widget order updated");
        }
    }

    fn on_settings_details(&mut self, key: KeyEvent) {
        let widget = self.selected_settings_widget();
        let rows = self.detail_rows(widget);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        self.settings.detail_sel = self.settings.detail_sel.min(rows.len().saturating_sub(1));
        let row = rows.get(self.settings.detail_sel).cloned();
        match key.code {
            KeyCode::Esc | KeyCode::Left => {
                self.settings.focus = SettingsPane::Widgets;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if shift {
                    self.move_metric(widget, -1);
                } else {
                    self.settings.detail_sel = self.settings.detail_sel.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if shift {
                    self.move_metric(widget, 1);
                } else {
                    self.settings.detail_sel =
                        (self.settings.detail_sel + 1).min(rows.len().saturating_sub(1));
                }
            }
            KeyCode::Char(' ') => self.activate_row(widget, row, false),
            KeyCode::Enter => self.activate_row(widget, row, true),
            KeyCode::Char('a') | KeyCode::Char('A') => self.open_add_metric(widget),
            KeyCode::Delete => self.delete_row(widget, row),
            KeyCode::Char('R') => {
                self.modal = Some(Modal::ConfirmReset {
                    yes_selected: false,
                })
            }
            _ => {}
        }
    }

    fn activate_row(&mut self, widget: WidgetId, row: Option<DetailRow>, enter: bool) {
        match row {
            Some(DetailRow::Refresh) => {
                if enter {
                    let current = self.config.widgets.get(widget).refresh_ms;
                    self.modal = Some(Modal::RefreshEdit {
                        widget,
                        buffer: current.to_string(),
                    });
                }
            }
            Some(DetailRow::Device) => {
                if enter {
                    self.open_device_modal(widget);
                }
            }
            Some(DetailRow::Compact) => {
                let cfg = self.config.widgets.get_mut(widget);
                cfg.compact = !cfg.compact;
                self.persist();
                self.invalidate_widget(widget);
            }
            Some(DetailRow::Metric(id)) => self.toggle_metric(widget, &id),
            None => {}
        }
    }

    fn delete_row(&mut self, widget: WidgetId, row: Option<DetailRow>) {
        match row {
            Some(DetailRow::Metric(id)) => {
                let cfg = self.config.widgets.get_mut(widget);
                cfg.metrics.retain(|m| *m != id);
                self.persist();
                self.invalidate_widget(widget);
                self.toast(format!("{widget} metric {id} removed"));
            }
            Some(DetailRow::Device) => {
                self.config.widgets.get_mut(widget).device = "auto".to_string();
                self.persist();
                self.invalidate_widget(widget);
                self.toast("Device reset to auto");
            }
            _ => {}
        }
    }

    fn move_metric(&mut self, widget: WidgetId, delta: isize) {
        let rows = self.detail_rows(widget);
        let Some(DetailRow::Metric(id)) = rows.get(self.settings.detail_sel).cloned() else {
            return;
        };
        let cfg = self.config.widgets.get_mut(widget);
        let Some(pos) = cfg.metrics.iter().position(|m| *m == id) else {
            return;
        };
        let target = (pos as isize + delta).clamp(0, cfg.metrics.len() as isize - 1) as usize;
        if target != pos {
            cfg.metrics.swap(pos, target);
            self.persist();
            self.invalidate_widget(widget);
        }
    }

    fn open_add_metric(&mut self, widget: WidgetId) {
        let cfg = self.config.widgets.get(widget);
        let available = config::metrics_for(widget)
            .iter()
            .any(|def| !cfg.metric_enabled(def.id));
        if !available {
            self.toast(format!("All {widget} metrics are already enabled"));
            return;
        }
        self.modal = Some(Modal::AddMetric {
            widget,
            selected: 0,
        });
    }

    fn open_device_modal(&mut self, widget: WidgetId) {
        let options = self.device_options(widget);
        if options.len() <= 1 {
            self.toast("No alternate devices detected");
            return;
        }
        let current = self.config.widgets.get(widget).device.clone();
        let selected = options.iter().position(|o| *o == current).unwrap_or(0);
        self.modal = Some(Modal::Device {
            widget,
            selected,
            options,
        });
    }

    pub fn available_metrics(&self, widget: WidgetId) -> Vec<config::MetricDef> {
        let cfg = self.config.widgets.get(widget);
        config::metrics_for(widget)
            .iter()
            .filter(|def| !cfg.metric_enabled(def.id))
            .cloned()
            .collect()
    }

    /// Handles keys while a modal is open. The modal was taken out of
    /// `self.modal` by the caller and is re-installed when still open.
    pub fn handle_modal(&mut self, key: KeyEvent, modal: Modal) {
        match modal {
            Modal::AddMetric { widget, selected } => {
                let options = self.available_metrics(widget);
                match key.code {
                    KeyCode::Esc => {}
                    KeyCode::Up => {
                        self.modal = Some(Modal::AddMetric {
                            widget,
                            selected: selected.saturating_sub(1),
                        });
                    }
                    KeyCode::Down => {
                        self.modal = Some(Modal::AddMetric {
                            widget,
                            selected: (selected + 1).min(options.len().saturating_sub(1)),
                        });
                    }
                    KeyCode::Enter => {
                        if let Some(def) = options.get(selected) {
                            let id = def.id.to_string();
                            self.config.widgets.get_mut(widget).metrics.push(id.clone());
                            self.persist();
                            self.invalidate_widget(widget);
                            self.toast(format!("{widget} metric {id} added"));
                        }
                    }
                    _ => self.modal = Some(Modal::AddMetric { widget, selected }),
                }
            }
            Modal::Device {
                widget,
                selected,
                options,
            } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Up => {
                    self.modal = Some(Modal::Device {
                        widget,
                        selected: selected.saturating_sub(1),
                        options,
                    });
                }
                KeyCode::Down => {
                    self.modal = Some(Modal::Device {
                        widget,
                        selected: (selected + 1).min(options.len().saturating_sub(1)),
                        options,
                    });
                }
                KeyCode::Enter => {
                    if let Some(choice) = options.get(selected) {
                        self.config.widgets.get_mut(widget).device = choice.clone();
                        self.persist();
                        self.invalidate_widget(widget);
                        self.toast(format!("{widget} device: {choice}"));
                    }
                }
                _ => {
                    self.modal = Some(Modal::Device {
                        widget,
                        selected,
                        options,
                    })
                }
            },
            Modal::RefreshEdit { widget, mut buffer } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    buffer.pop();
                    self.modal = Some(Modal::RefreshEdit { widget, buffer });
                }
                KeyCode::Char(c) if c.is_ascii_digit() && buffer.len() < 5 => {
                    buffer.push(c);
                    self.modal = Some(Modal::RefreshEdit { widget, buffer });
                }
                KeyCode::Enter => match buffer.parse::<u64>() {
                    Ok(ms) if ms == 0 || (250..=60_000).contains(&ms) => {
                        self.config.widgets.get_mut(widget).refresh_ms = ms;
                        self.persist();
                        self.invalidate_widget(widget);
                        self.toast(if ms == 0 {
                            format!("{widget} refresh: global interval")
                        } else {
                            format!("{widget} refresh: {ms} ms")
                        });
                    }
                    _ => {
                        self.toast("Interval must be 0 (global) or 250-60000 ms");
                        self.modal = Some(Modal::RefreshEdit { widget, buffer });
                    }
                },
                _ => self.modal = Some(Modal::RefreshEdit { widget, buffer }),
            },
            Modal::ConfirmReset { yes_selected } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                    self.modal = Some(Modal::ConfirmReset {
                        yes_selected: !yes_selected,
                    });
                }
                KeyCode::Char('y') | KeyCode::Char('Y') => self.reset_config(),
                KeyCode::Char('n') | KeyCode::Char('N') => {}
                KeyCode::Enter => {
                    if yes_selected {
                        self.reset_config();
                    }
                }
                _ => self.modal = Some(Modal::ConfirmReset { yes_selected }),
            },
        }
    }
}
