//! Mixer: um canal por linha, com nível medido e ganho no mesmo eixo.
//!
//! Os controles rápidos do painel esquerdo usam estas mesmas funções e o mesmo
//! estado; não existe uma segunda cópia dos volumes.

use super::meter;
use crate::core::{Category, Core, Page, decimal};
use crate::theme::{self, Icon, Tone};
use eframe::egui::*;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::level::{GAIN_MAX_DB, GAIN_MIN_DB, gain_from_db, gain_to_db};

const ROW: f32 = 43.0;
/// Marcas do eixo. As intermediárias somem quando falta espaço.
const TICKS: [i32; 14] = [-60, -54, -48, -42, -36, -30, -24, -18, -12, -6, -3, 0, 6, 12];

pub fn channel_icon(channel: &str) -> Icon {
    match channel {
        "system" => Icon::Volume,
        "mic" => Icon::Microphone,
        "master" => Icon::Mixer,
        _ => Icon::Games,
    }
}

/// Texto de um ganho. O mínimo do controle é silêncio, não -60 dB.
pub fn gain_text(db: f32) -> String {
    if db <= GAIN_MIN_DB { "-∞ dB".into() } else { format!("{} dB", decimal(db as f64, 1)) }
}

fn parse_gain(text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches("dB").trim().replace(',', ".").replace('−', "-");
    match t.as_str() {
        "-∞" | "-inf" => Some(GAIN_MIN_DB as f64),
        t => t.parse::<f64>().ok().filter(|v| v.is_finite()),
    }
}

/// Todos os canais, com a mistura final no fim.
pub fn show(ui: &mut Ui, core: &mut Core) {
    core.backend.want_meters();
    ui.spacing_mut().item_spacing.y = 0.0;
    for channel in core.settings.audio.channels() {
        row(ui, core, &channel);
        theme::divider(ui);
    }
    row(ui, core, "master");
    if !core.settings.audio.apps.is_empty() {
        ui.add_space(6.0);
        ui.add(Label::new(theme::small(tr("mixer.apps_note"))).wrap().halign(Align::LEFT));
    }
}

/// Aviso no lugar do nível, quando não há o que medir.
fn condition(core: &Core, channel: &str) -> Option<(&'static str, Color32)> {
    let muted = channel != "master" && core.is_muted(channel);
    if muted {
        return Some((tr("mixer.muted"), theme::TEXT2));
    }
    match core.levels.get(channel) {
        Some(l) if !l.connected => Some((tr("mixer.disconnected"), theme::WARNING)),
        Some(l) => {
            (channel == "mic" && core.settings.audio.push_to_talk && meter::loudest(l).0 <= GAIN_MIN_DB)
                .then_some((tr("mixer.ptt"), theme::TEXT2))
        }
        None if channel.starts_with("app:") => Some((tr("mixer.closed"), theme::TEXT2)),
        None => Some((tr("mixer.unavailable"), theme::TEXT2)),
    }
}

fn row(ui: &mut Ui, core: &mut Core, channel: &str) {
    let (rect, area) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let narrow = rect.width() < 640.0;
    let master = channel == "master";
    let mid = rect.center().y;
    let name_w = if narrow { 84.0 } else { 132.0 };
    let icon_at = Rect::from_center_size(pos2(rect.left() + 13.0, mid), Vec2::splat(18.0));
    let muted = !master && core.is_muted(channel);
    let color = if muted { theme::MUTED } else { theme::TEXT };
    theme::icon(ui.painter(), icon_at, channel_icon(channel), color);

    let name = core.channel_name(channel);
    let name_rect = Rect::from_min_size(pos2(rect.left() + 34.0, mid - 11.0), vec2(name_w, 22.0));
    let left_to_right = UiBuilder::new().layout(Layout::left_to_right(Align::Center));
    ui.scope_builder(left_to_right.clone().max_rect(name_rect), |ui| {
        let label = Label::new(RichText::new(&name).color(color)).truncate().selectable(false);
        ui.add(label).on_hover_text(match core.gain(channel).1 {
            Some(g) if !master => format!("{name}\n{}", tr_with("mixer.from_profile", &[("game", &g)])),
            _ => name.clone(),
        });
    });

    let tools = if master { 74.0 } else { 74.0 + 2.0 * 40.0 };
    // A mistura final reserva o mesmo espaço, para o eixo ficar alinhado.
    let axis = Rect::from_min_max(
        pos2(name_rect.right() + 12.0, rect.top()),
        pos2(rect.right() - 74.0 - 2.0 * 40.0 - 24.0, rect.bottom()),
    );
    draw_axis(ui, core, channel, axis);
    let buttons = Rect::from_min_max(pos2(axis.right() + 16.0, mid - 17.0), pos2(rect.right(), mid + 17.0));
    if master {
        let at = Rect::from_min_size(buttons.min, vec2(tools, 34.0));
        let text = core.levels.get(channel).map(|l| meter::loudest(l).0).filter(|p| *p > GAIN_MIN_DB);
        ui.scope_builder(left_to_right.max_rect(at), |ui| {
            let t = text.map_or("-∞".into(), |p| decimal(p as f64, 1));
            theme::digits(ui, &format!("{t} dB"), FontId::proportional(13.0), theme::TEXT2)
                .on_hover_text(tr("mixer.peak"));
        });
        return;
    }
    fader(ui, core, channel, axis, &name);
    ui.scope_builder(left_to_right.max_rect(buttons), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        value(ui, core, channel, &name);
        let (icon, label) = if muted { (Icon::Muted, "mixer.unmute") } else { (Icon::Volume, "mixer.mute") };
        let label = format!("{}: {name}", tr(label));
        if theme::icon_state(ui, icon, &label, Vec2::splat(34.0), muted).clicked() {
            core.set_muted(channel, !muted);
        }
        let more = theme::icon_state(ui, Icon::More, tr("mixer.options"), Vec2::splat(34.0), false);
        Popup::menu(&more).show(|ui| options(ui, core, channel));
    });
    area.context_menu(|ui| options(ui, core, channel));
}

/// Medidor, escala e trilha do ganho.
fn draw_axis(ui: &mut Ui, core: &Core, channel: &str, axis: Rect) {
    let p = ui.painter();
    let level = core.levels.get(channel);
    let state = condition(core, channel);
    let bars = Rect::from_min_max(pos2(axis.left(), axis.top() + 5.0), pos2(axis.right(), axis.top() + 15.0));
    meter::paint(p, bars, level.filter(|l| l.connected), state.is_some());
    // Aceso por um tempo depois de cada estouro, mesmo que o pico já tenha caído.
    let clipping = level.is_some_and(|l| l.sides.iter().any(|s| s.clipping()));
    let zero = meter::x(axis.x_range(), 0.0);
    if clipping {
        let r = Rect::from_min_size(pos2(zero + 2.0, bars.top()), vec2(34.0, 11.0));
        p.rect_filled(r, 1.0, theme::AUDIO_RED);
        p.text(r.center(), Align2::CENTER_CENTER, "CLIP", theme::bold_font(9.0), Color32::BLACK);
    }
    let y = axis.top() + 20.0;
    p.hline(axis.x_range(), y, Stroke::new(2.0, theme::BORDER_HOVER));
    let font = FontId::proportional(10.5);
    let mut last = f32::MIN;
    for t in TICKS {
        let x = meter::x(axis.x_range(), t as f32);
        let text = if t > 0 { format!("+{t}") } else { t.to_string() };
        let g = p.layout_no_wrap(text, font.clone(), theme::MUTED);
        let left = (x - g.size().x / 2.0).clamp(axis.left() - 4.0, axis.right() - g.size().x + 6.0);
        let last_tick = zero - g.size().x * 1.5;
        // 0 dB sempre aparece; as vizinhas cedem o lugar.
        if left < last + 7.0 || (t < 0 && left + g.size().x > last_tick) {
            continue;
        }
        p.vline(x, y + 1.0..=y + 5.0, Stroke::new(1.0, theme::BORDER_HOVER));
        last = left + g.size().x;
        p.galley(pos2(left, y + 7.0), g, theme::MUTED);
    }
    if let Some((text, color)) = state {
        let g = p.layout_no_wrap(text.into(), FontId::proportional(11.0), color);
        let at = Rect::from_min_size(pos2(axis.left(), bars.center().y - 8.0), g.size() + vec2(12.0, 3.0));
        p.rect_filled(at, 2.0, theme::PANEL2);
        p.galley(at.min + vec2(6.0, 1.5), g, color);
    }
}

fn remember(ui: &Ui, core: &Core, channel: &str) {
    let gain = core.gain(channel).0;
    ui.data_mut(|d| d.insert_temp(Id::unique(("previous-gain", channel)), gain));
}

fn fader(ui: &mut Ui, core: &mut Core, channel: &str, axis: Rect, name: &str) {
    let hit = Rect::from_min_max(
        pos2(axis.left() - 8.0, axis.top() + 3.0),
        pos2(axis.right() + 8.0, axis.top() + 31.0),
    );
    let r = ui.interact(hit, ui.scope_id().with(("fader", channel)), Sense::click_and_drag());
    let before = gain_to_db(core.gain(channel).0);
    let mut db = before;
    if r.drag_started() || r.gained_focus() {
        remember(ui, core, channel);
    }
    let fine = ui.input(|i| i.modifiers.shift);
    if r.double_clicked() {
        db = 0.0;
    } else if r.dragged() && fine {
        db += r.drag_delta().x / axis.width() * (GAIN_MAX_DB - GAIN_MIN_DB) * 0.1;
    } else if let Some(at) = r.interact_pointer_pos().filter(|_| r.dragged() || r.clicked()) {
        db = meter::db(axis.x_range(), at.x);
        // Um clique perto de 0 dB quase sempre quer exatamente 0 dB.
        if db.abs() < 0.4 {
            db = 0.0;
        }
    }
    db = (db + theme::arrows(ui, &r)).clamp(GAIN_MIN_DB, GAIN_MAX_DB);
    if db != before {
        core.set_gain(channel, gain_from_db(db), r.dragged());
    } else if r.drag_stopped() {
        core.set_gain(channel, core.gain(channel).0, false);
    }
    r.widget_info(|| WidgetInfo::slider(true, db as f64, tr_with("mixer.gain_of", &[("name", name)])));
    let hot = r.hovered() || r.dragged() || r.has_focus();
    let at = pos2(meter::x(axis.x_range(), db), axis.top() + 20.0);
    let handle = Rect::from_center_size(at, if hot { vec2(9.0, 18.0) } else { vec2(8.0, 16.0) });
    let p = ui.painter();
    p.rect(handle, 2.0, theme::TEXT, Stroke::new(1.0, theme::BG), StrokeKind::Outside);
    if r.has_focus() {
        p.rect_stroke(handle.expand(3.0), 3.0, Stroke::new(1.5, theme::ACCENT_HOVER), StrokeKind::Outside);
    }
    let r = r.on_hover_cursor(CursorIcon::ResizeHorizontal);
    // Depois do primeiro ajuste a dica só cobriria os medidores de baixo.
    let learned = Id::unique("fader-learned");
    if r.changed() || r.dragged() || r.clicked() {
        ui.data_mut(|d| d.insert_temp(learned, true));
    }
    if !ui.data(|d| d.get_temp(learned).unwrap_or(false)) {
        r.on_hover_text(tr("mixer.fader_hint"));
    }
}

/// Valor em dB, que também aceita digitação.
fn value(ui: &mut Ui, core: &mut Core, channel: &str, name: &str) {
    let before = gain_to_db(core.gain(channel).0);
    let mut db = before;
    let field = DragValue::new(&mut db)
        .range(GAIN_MIN_DB..=GAIN_MAX_DB)
        .speed(0.1)
        .custom_formatter(|v, _| gain_text(v as f32))
        .custom_parser(parse_gain);
    let r = ui.add_sized(vec2(74.0, 28.0), field).on_hover_text(tr("mixer.type_hint"));
    r.widget_info(|| WidgetInfo::slider(true, db as f64, tr_with("mixer.gain_of", &[("name", name)])));
    if r.drag_started() || r.gained_focus() {
        remember(ui, core, channel);
    }
    if db != before {
        core.set_gain(channel, gain_from_db(db), r.dragged());
    } else if r.drag_stopped() {
        core.set_gain(channel, core.gain(channel).0, false);
    }
}

fn options(ui: &mut Ui, core: &mut Core, channel: &str) {
    theme::menu(ui, 210.0);
    let close = |ui: &mut Ui, text: &str| {
        let hit = ui.button(text).clicked();
        if hit {
            ui.close();
        }
        hit
    };
    if channel == "system" || channel == "mic" {
        ui.menu_button(tr("mixer.device"), |ui| devices(ui, core, channel == "mic"));
    }
    if close(ui, tr("media.rename")) {
        let state = (channel.to_string(), core.channel_name(channel));
        ui.data_mut(|d| d.insert_temp(Id::unique("mixer-rename"), Some(state)));
    }
    ui.separator();
    let muted = core.is_muted(channel);
    if close(ui, tr(if muted { "mixer.unmute" } else { "mixer.mute" })) {
        core.set_muted(channel, !muted);
    }
    if close(ui, tr("mixer.reset")) {
        remember(ui, core, channel);
        core.set_gain(channel, 1.0, false);
    }
    let previous: Option<f64> = ui.data(|d| d.get_temp(Id::unique(("previous-gain", channel))));
    if let Some(v) = previous.filter(|v| *v != core.gain(channel).0) {
        let text = tr_with("mixer.previous", &[("db", &gain_text(gain_to_db(v)))]);
        if close(ui, &text) {
            remember(ui, core, channel);
            core.set_gain(channel, v, false);
        }
    }
    ui.separator();
    if channel == "mic" && close(ui, tr("mixer.filters")) {
        core.page = Page::Audio;
    }
    let mut separate = core.settings.audio.separate_tracks;
    if ui.checkbox(&mut separate, tr("audio.separate")).on_hover_text(tr("audio.separate_hint")).changed() {
        core.settings.audio.separate_tracks = separate;
    }
    let order = core.settings.audio.channels();
    let at = order.iter().position(|c| c == channel).unwrap_or(0);
    for (text, to) in [("mixer.up", at.checked_sub(1)), ("mixer.down", Some(at + 1))] {
        if let Some(to) = to.filter(|t| *t < order.len())
            && close(ui, tr(text))
        {
            let mut order = order.clone();
            order.swap(at, to);
            core.settings.audio.order = order;
        }
    }
    if let Some(name) = channel.strip_prefix("app:") {
        ui.separator();
        if close(ui, tr("mixer.remove")) {
            core.settings.audio.apps.retain(|a| a != name);
        }
    }
}

/// Escolha do dispositivo. Um que sumiu continua marcado: outro microfone
/// nunca é escolhido sozinho.
pub fn devices(ui: &mut Ui, core: &mut Core, mic: bool) {
    let list: Vec<_> = core.devices.iter().filter(|d| d.microphone == mic).cloned().collect();
    let source = if mic { &mut core.settings.audio.microphone } else { &mut core.settings.audio.system };
    if ui.radio(source.device.is_none(), tr("audio.default")).clicked() {
        source.device = None;
        ui.close();
    }
    for d in &list {
        if ui.radio(source.device.as_ref() == Some(&d.id), &d.name).clicked() {
            source.device = Some(d.id.clone());
            ui.close();
        }
    }
    if source.device.as_ref().is_some_and(|id| !list.iter().any(|d| d.id == *id)) {
        let _ = ui.radio(true, RichText::new(tr("audio.missing")).color(theme::WARNING));
    }
}

/// Botão com os aplicativos que podem virar canais próprios.
pub fn add_source(ui: &mut Ui, core: &mut Core) {
    let r = theme::labeled(ui, Tone::Secondary, Icon::Plus, tr("mixer.add"));
    if r.clicked() {
        core.backend.refresh_sources();
    }
    Popup::menu(&r).show(|ui| {
        theme::menu(ui, 270.0);
        ui.set_max_width(270.0);
        ui.add(Label::new(theme::small(tr("mixer.add_hint"))).wrap().halign(Align::LEFT));
        ui.separator();
        let game = core.status.game.as_ref().map(|g| g.executable.to_lowercase());
        let mut names: Vec<String> =
            core.audio_apps.iter().filter(|a| !core.settings.audio.apps.contains(a)).cloned().collect();
        names.sort_by_key(|n| (game.as_deref() != Some(&n.to_lowercase()), n.to_lowercase()));
        names.dedup();
        if names.is_empty() {
            ui.label(theme::muted(tr("audio.no_apps")));
        }
        for n in names {
            let is_game = game.as_deref() == Some(&n.to_lowercase());
            let text = if is_game { format!("{n} ({})", tr("home.game")) } else { n.clone() };
            if ui.button(text).clicked() {
                core.settings.audio.apps.push(n);
                ui.close();
            }
        }
    });
}

/// Diálogo de renomear um canal, aberto pelo menu.
pub fn dialogs(ui: &mut Ui, core: &mut Core) {
    let id = Id::unique("mixer-rename");
    let Some(Some((channel, mut text))) = ui.data(|d| d.get_temp::<Option<(String, String)>>(id)) else {
        return;
    };
    let mut keep = true;
    let m = theme::modal("mixer-dialog").show(ui.ctx(), |ui| {
        ui.set_width(360.0);
        theme::dialog_title(ui, tr("mixer.rename"));
        let r = ui.add(TextEdit::singleline(&mut text).char_limit(40).desired_width(f32::INFINITY));
        r.request_focus();
        ui.add(Label::new(theme::small(tr("mixer.rename_hint"))).wrap().halign(Align::LEFT));
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        if super::media::buttons(ui, tr("media.rename"), &mut keep) || enter {
            keep = false;
            let names = &mut core.settings.audio.names;
            names.remove(&channel);
            if !text.trim().is_empty() {
                names.insert(channel.clone(), text.trim().into());
                // O nome padrão não precisa ser guardado e segue o idioma.
                let given = core.channel_name(&channel);
                let custom = core.settings.audio.names.remove(&channel);
                if core.channel_name(&channel) != given
                    && let Some(n) = custom
                {
                    core.settings.audio.names.insert(channel.clone(), n);
                }
            }
        }
    });
    let next = (keep && !m.should_close()).then_some((channel, text));
    ui.data_mut(|d| d.insert_temp(id, next));
}

/// Volume em porcentagem para o painel esquerdo. A curva cúbica dá mais curso
/// aos volumes baixos, como o ouvido percebe.
pub fn quick(ui: &mut Ui, core: &mut Core, channel: &str) {
    let (gain, profile) = core.gain(channel);
    let muted = core.is_muted(channel);
    let name = core.channel_name(channel);
    let mic = channel == "mic";
    ui.horizontal(|ui| {
        let icon = match (muted, mic) {
            (true, true) => Icon::MicrophoneOff,
            (true, false) => Icon::Muted,
            _ => channel_icon(channel),
        };
        let label = format!("{}: {name}", tr(if muted { "mixer.unmute" } else { "mixer.mute" }));
        // Sem moldura enquanto há som; silenciado, precisa chamar a atenção.
        let r = if muted {
            theme::icon_state(ui, icon, &label, Vec2::splat(theme::size::CONTROL), true)
        } else {
            theme::bare_icon(ui, icon, &label, true)
        };
        if r.clicked() {
            core.set_muted(channel, !muted);
        }
        // O assistente não tem painel nem outras páginas para abrir.
        let tools = core.settings.first_run_done;
        let w = ui.available_width() - if tools { 38.0 } else { 0.0 };
        ui.allocate_ui_with_layout(vec2(w, 40.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.set_width(w);
            theme::line(ui, 18.0, |ui| {
                let label = Label::new(RichText::new(&name).size(theme::size::SECONDARY));
                let label = ui.add(label.selectable(false));
                if let Some(g) = profile {
                    label.on_hover_text(tr_with("mixer.from_profile", &[("game", &g)]));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (text, c) = if muted {
                        (tr("mixer.muted").to_string(), theme::MUTED)
                    } else {
                        (format!("{:.0}%", gain * 100.0), theme::TEXT2)
                    };
                    theme::digits(ui, &text, FontId::proportional(theme::size::SECONDARY), c)
                        .on_hover_text(gain_text(gain_to_db(gain)));
                });
            });
            let mut t = (gain / 2.0).cbrt() as f32;
            let r = theme::slider(ui, &mut t, w, &tr_with("mixer.gain_of", &[("name", &name)]));
            if r.changed() {
                let v = 2.0 * (t as f64).powi(3);
                // 100% é um encaixe: chegar nele não exige precisão.
                let v = if (v - 1.0).abs() < 0.03 { 1.0 } else { (v * 100.0).round() / 100.0 };
                core.set_gain(channel, v, r.dragged());
            } else if r.drag_stopped() {
                core.set_gain(channel, core.gain(channel).0, false);
            }
        });
        let side = vec2(30.0, 28.0);
        if !tools {
        } else if !mic {
            let i = &mut core.settings.interface;
            let open = i.panel_open && i.panel == "mixer";
            if theme::icon_state(ui, Icon::Mixer, tr("mixer.open"), side, open).clicked() {
                (i.panel, i.panel_open) = ("mixer".into(), true);
            }
        } else {
            let r = theme::icon_state(ui, Icon::More, tr("mixer.device"), side, false);
            if r.clicked() {
                core.backend.refresh_sources();
            }
            Popup::menu(&r).show(|ui| {
                theme::menu(ui, 230.0);
                devices(ui, core, true);
                ui.separator();
                if ui.button(tr("mixer.advanced")).clicked() {
                    core.page = Page::Audio;
                    ui.close();
                }
                if ui.button(tr("settings.devices")).clicked() {
                    (core.page, core.category) = (Page::Settings, Category::Devices);
                    ui.close();
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_gains_are_understood() {
        assert_eq!(parse_gain("-8,5 dB"), Some(-8.5));
        assert_eq!(parse_gain(" 3"), Some(3.0));
        assert_eq!(parse_gain("-∞ dB"), Some(-60.0));
        assert_eq!(parse_gain("abc"), None);
        assert_eq!(parse_gain("NaN"), None);
    }

    #[test]
    fn quick_slider_reaches_unity_and_double() {
        let v = |t: f64| 2.0 * t.powi(3);
        assert_eq!((v(0.0), v(1.0)), (0.0, 2.0));
        assert!(((1.0_f64 / 2.0).cbrt() - 0.794).abs() < 0.001);
    }
}
