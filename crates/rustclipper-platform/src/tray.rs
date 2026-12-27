//! Ícone na área de notificação.

use crate::icon::State;

/// Ação escolhida no menu. Os identificadores são os mesmos dos atalhos,
/// mais os que só existem no menu.
pub type OnAction = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// Rótulos já traduzidos, na ordem do menu: (ação, texto). Texto vazio é um
/// separador.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    pub state: State,
    pub tooltip: String,
    pub items: Vec<(String, String)>,
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};

    struct Item {
        model: Model,
        act: OnAction,
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            rustclipper_core::APP_ID.into()
        }
        fn title(&self) -> String {
            rustclipper_core::APP_NAME.into()
        }
        fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
            (self.act)("open");
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            [22, 32, 48]
                .map(|size| {
                    let mut data = crate::icon::rgba(size as u32, self.model.state);
                    // O protocolo usa ARGB em ordem de rede.
                    data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.rotate_right(1));
                    ksni::Icon { width: size, height: size, data }
                })
                .into()
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: rustclipper_core::APP_NAME.into(),
                description: self.model.tooltip.clone(),
                ..Default::default()
            }
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let item = |(action, label): &(String, String)| {
                if label.is_empty() {
                    return ksni::MenuItem::Separator;
                }
                let action = action.clone();
                ksni::menu::StandardItem {
                    label: label.replace('_', "__"),
                    activate: Box::new(move |t: &mut Self, _| (t.act)(&action)),
                    ..Default::default()
                }
                .into()
            };
            self.model.items.iter().map(item).collect()
        }
    }

    pub struct Tray(Option<Handle<Item>>);

    impl Tray {
        /// Continua sem bandeja quando o ambiente não oferece uma.
        pub fn start(model: Model, act: OnAction) -> Self {
            // Registrar o item mesmo sem um painel ainda aberto cobre o login,
            // quando o RustClipper pode iniciar antes dele.
            match (Item { model, act }).assume_sni_available(true).spawn() {
                Ok(h) => Self(Some(h)),
                Err(e) => {
                    tracing::warn!("bandeja indisponível: {e}");
                    Self(None)
                }
            }
        }
        pub fn update(&self, model: Model) {
            if let Some(h) = &self.0 {
                h.update(|t| t.model = model);
            }
        }
        pub fn available(&self) -> bool {
            self.0.as_ref().is_some_and(|h| !h.is_stopped())
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::mpsc::{Sender, channel};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray {
        tx: Sender<Model>,
    }

    fn icon(state: State) -> Option<Icon> {
        Icon::from_rgba(crate::icon::rgba(32, state), 32, 32).ok()
    }

    fn menu(m: &Model) -> Menu {
        let menu = Menu::new();
        for (action, label) in &m.items {
            let _ = if label.is_empty() {
                menu.append(&PredefinedMenuItem::separator())
            } else {
                menu.append(&MenuItem::with_id(action.as_str(), label.replace('&', "&&"), true, None))
            };
        }
        menu
    }

    impl Tray {
        pub fn start(model: Model, act: OnAction) -> Self {
            let (tx, rx) = channel::<Model>();
            let on_menu = act.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                on_menu(e.id.as_ref())
            })));
            TrayIconEvent::set_event_handler(Some(move |e| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = e
                {
                    act("open");
                }
            }));
            let r = std::thread::Builder::new().name("tray".into()).spawn(move || {
                let mut current = model;
                let tray: Option<TrayIcon> = TrayIconBuilder::new()
                    .with_menu(Box::new(menu(&current)))
                    .with_menu_on_left_click(false)
                    .with_tooltip(rustclipper_core::APP_NAME)
                    .with_icon(icon(current.state).unwrap_or_else(|| unreachable!("ícone 32x32")))
                    .build()
                    .map_err(|e| tracing::warn!("bandeja indisponível: {e}"))
                    .ok();
                let Some(tray) = tray else { return };
                crate::hotkeys::message_loop(|| {
                    while let Ok(next) = match rx.try_recv() {
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
                        r => r,
                    } {
                        if next.state != current.state {
                            let _ = tray.set_icon(icon(next.state));
                        }
                        if next.items != current.items {
                            tray.set_menu(Some(Box::new(menu(&next))));
                        }
                        let _ = tray.set_tooltip(Some(&next.tooltip));
                        current = next;
                    }
                    true
                });
            });
            if let Err(e) = r {
                tracing::warn!("bandeja indisponível: {e}");
            }
            Self { tx }
        }
        pub fn update(&self, model: Model) {
            let _ = self.tx.send(model);
        }
        pub fn available(&self) -> bool {
            true
        }
    }
}

pub use imp::Tray;
