//! Registro direto no KGlobalAccel, a interface D-Bus que a biblioteca pública
//! de mesmo nome usa em todo programa do KDE.
//!
//! O portal do Plasma grava os atalhos neste mesmo lugar, mas exige um App ID
//! derivado de como o programa foi aberto, ignora mudanças feitas no RustClipper
//! e deixa os atalhos vazios para sempre se o diálogo for fechado uma vez.

use super::keys::{Combo, describe_qt};
use super::linux::{Cx, Exit, interruptions, open_settings, owner_change, owner_changes, owner_of, signals};
use super::redirect::{self, Asked, Memory, Redirect};
use super::{Control, Owner, Service, Shortcut, Slot};
use anyhow::{Context, Result, bail};
use ashpd::zbus::{Connection, message::Message};
use futures_util::StreamExt;
use rustclipper_core::i18n::{tr, tr_with};
use rustclipper_core::settings::HOTKEY_ACTIONS;
use rustclipper_core::{APP_ID, APP_NAME};
use std::time::{Duration, Instant};

pub(super) const SERVICE: &str = "org.kde.kglobalaccel";
const PATH: &str = "/kglobalaccel";
const MAIN: &str = "org.kde.KGlobalAccel";
const COMPONENT: &str = "org.kde.kglobalaccel.Component";

/// Opções de `setShortcutKeys`, de `KGlobalAccelD::SetShortcutFlag`.
const PRESENT: u32 = 2;
const FORCE: u32 = 4;
const DEFAULT: u32 = 8;

/// `QKeySequence`: até quatro teclas em sequência; usamos só a primeira.
type Sequence = (Vec<i32>,);
/// `KGlobalShortcutInfo`: ação, nome, componente, nome, contexto, nome, teclas
/// atuais e teclas padrão.
type Info = (String, String, String, String, String, String, Vec<i32>, Vec<i32>);

fn sequences(keys: &[i32]) -> Vec<Sequence> {
    keys.iter().map(|k| (vec![*k, 0, 0, 0],)).collect()
}
fn codes(s: Vec<Sequence>) -> Vec<i32> {
    s.into_iter().filter_map(|(k,)| k.first().copied()).filter(|k| *k != 0).collect()
}

/// Serviços que cuidam de bloqueio, encerramento e energia: o usuário não deve
/// perder essas teclas por engano.
fn protected(o: &Owner) -> bool {
    ["ksmserver", "org_kde_powerdevil", "kaccess"].contains(&o.component.as_str())
}

/// Registro de atalhos do KDE.
struct Accel {
    bus: Connection,
}

impl Accel {
    async fn call<B, R>(&self, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + ashpd::zbus::wire::DynamicType,
        R: serde::de::DeserializeOwned + ashpd::zbus::wire::Type,
    {
        let m = self.bus.call_method(Some(SERVICE), PATH, Some(MAIN), method, body);
        let m = tokio::time::timeout(Duration::from_secs(10), m).await.context("KGlobalAccel")??;
        Ok(m.body().deserialize()?)
    }

    async fn keys(&self, id: &[String; 4]) -> Result<Vec<i32>> {
        Ok(codes(self.call("shortcutKeys", &(id.as_slice(),)).await?))
    }
    async fn register(&self, id: &[String; 4]) -> Result<()> {
        self.call("doRegister", &(id.as_slice(),)).await
    }
    async fn set(&self, id: &[String; 4], keys: &[i32], flags: u32) -> Result<Vec<i32>> {
        Ok(codes(self.call("setShortcutKeys", &(id.as_slice(), sequences(keys), flags)).await?))
    }
    /// Muda as teclas de outro programa e o avisa, como as telas do KDE fazem.
    async fn set_foreign(&self, id: &[String; 4], keys: &[i32]) -> Result<()> {
        self.call("setForeignShortcutKeys", &(id.as_slice(), sequences(keys))).await
    }

    /// Ação que usa a tecla, exceto a ação `mine` do RustClipper.
    async fn owner(&self, key: i32, mine: &str) -> Result<Option<Owner>> {
        let list: Vec<Info> =
            self.call("globalShortcutsByKey", &(sequences(&[key]).remove(0), (0i32,))).await?;
        let owners = list.into_iter().map(|i| Owner {
            action: i.0,
            name: i.1,
            component: i.2,
            app: i.3,
            context: i.4,
        });
        Ok(owners.into_iter().find(|o| !(o.component == APP_ID && o.action == mine)))
    }
}

fn owner_id(o: &Owner) -> [String; 4] {
    let component = match o.context.as_str() {
        "" | "default" => o.component.clone(),
        c => format!("{}|{c}", o.component),
    };
    [component, o.action.clone(), o.app.clone(), o.name.clone()]
}

/// Pede ao KDE para executar uma ação de outro programa.
pub(super) async fn invoke(o: &Owner) -> Result<()> {
    let bus = Connection::session().await?;
    let path: ashpd::zbus::wire::OwnedObjectPath = Accel { bus: bus.clone() }
        .call("getComponent", &(o.component.as_str(),))
        .await
        .with_context(|| o.app.clone())?;
    let context = if o.context.is_empty() { "default" } else { &o.context };
    bus.call_method(Some(SERVICE), path, Some(COMPONENT), "invokeShortcut", &(o.action.as_str(), context))
        .await?;
    Ok(())
}

struct Kde<'a> {
    cx: &'a mut Cx,
    accel: Accel,
    memory: Memory,
}

pub(super) async fn run(cx: &mut Cx) -> Exit {
    match serve(cx).await {
        Ok(e) => e,
        Err(e) => Exit::Lost(format!("{e:#}")),
    }
}

async fn serve(cx: &mut Cx) -> Result<Exit> {
    let bus = Connection::session().await.context("D-Bus")?;
    // A inscrição vem antes da consulta, para uma volta do serviço não se perder.
    let mut names = owner_changes(&bus).await?;
    let mut events = signals(&bus, COMPONENT, None).await?;
    let mut changes = signals(&bus, MAIN, Some("yourShortcutsChanged")).await?;
    let mut pauses = interruptions(&bus).await;

    let mut service = owner_of(&bus, SERVICE).await?;
    if service.is_none() {
        let slot = if cx.fallen { Slot::Reconnecting } else { Slot::Waiting };
        cx.board.begin(&cx.config, slot);
        cx.board.service(if cx.fallen { Service::Reconnecting } else { Service::WaitingForSession });
    }
    while service.is_none() {
        tokio::select! {
            m = names.next() => match m {
                Some(Ok(m)) => {
                    if let Some((name, _, new)) = owner_change(&m) && name == SERVICE && !new.is_empty() {
                        service = Some(new);
                    }
                }
                Some(Err(e)) => return Err(e.into()),
                None => bail!("D-Bus"),
            },
            c = cx.rx.recv() => {
                let Some(c) = c else { return Ok(Exit::Stop) };
                if let Some(e) = cx.common(c) {
                    return Ok(e);
                }
            }
        }
    }
    let service = service.unwrap_or_default();

    let memory = Memory::load(&cx.state);
    let mut k = Kde { cx, accel: Accel { bus }, memory };
    k.register_all().await?;
    let mut resume: Option<Instant> = None;
    loop {
        tokio::select! {
            m = events.next() => match m {
                Some(Ok(m)) => k.event(&m, &service),
                Some(Err(e)) => return Err(e.into()),
                None => bail!("D-Bus"),
            },
            m = names.next() => match m {
                Some(Ok(m)) => {
                    if owner_change(&m).is_some_and(|(name, ..)| name == SERVICE) {
                        // O KWin reiniciou: tudo precisa ser registrado de novo.
                        k.cx.fallen = true;
                        k.cx.board.lost(tr("hotkey.kwin_restarted"));
                        k.cx.board.service(Service::Reconnecting);
                        return Ok(Exit::Again);
                    }
                }
                Some(Err(e)) => return Err(e.into()),
                None => bail!("D-Bus"),
            },
            Some(Ok(m)) = changes.next() => {
                if m.header().sender().is_some_and(|s| s.as_str() == service) && resume.is_none() {
                    k.changed(&m).await?;
                }
            }
            Some(Ok(m)) = pauses.next() => {
                if m.body().deserialize::<bool>().unwrap_or(true) {
                    k.cx.board.release_all();
                }
            }
            _ = tokio::time::sleep_until(resume.unwrap_or_else(Instant::now).into()), if resume.is_some() => {
                resume = None;
                k.register_all().await?;
            }
            c = k.cx.rx.recv() => {
                let Some(c) = c else {
                    k.release().await;
                    return Ok(Exit::Stop);
                };
                match c {
                    Control::Suspend(until) => {
                        let now = Instant::now();
                        if resume.is_none() && until > now {
                            k.release().await;
                        }
                        if resume.is_some() || until > now {
                            resume = Some(until);
                        }
                    }
                    Control::Config(c) if !c.off() && c.options.backend == k.cx.config.options.backend => {
                        k.cx.config = c;
                        resume = None;
                        k.cx.board.release_all();
                        k.register_all().await?;
                    }
                    Control::Apply(a) => {
                        k.memory.asked.remove(&a);
                        k.register(&a, true).await?;
                        k.finish();
                    }
                    Control::Redirect(a, tx) => {
                        let r = k.redirect(&a).await;
                        k.register(&a, false).await?;
                        k.finish();
                        let _ = tx.send(r.map_err(|e| format!("{e:#}")));
                    }
                    Control::Restore(a, tx) => {
                        let r = k.restore(&a).await;
                        k.register(&a, true).await?;
                        k.finish();
                        let _ = tx.send(r.map_err(|e| format!("{e:#}")));
                    }
                    Control::Configure => open_settings(),
                    c => {
                        if matches!(c, Control::Stop(_) | Control::Config(_)) {
                            k.release().await;
                        }
                        if let Some(e) = k.cx.common(c) {
                            return Ok(e);
                        }
                    }
                }
            }
        }
    }
}

impl Kde<'_> {
    fn id(&self, action: &str) -> [String; 4] {
        [APP_ID.into(), action.into(), APP_NAME.into(), (self.cx.describe)(action)]
    }

    fn save(&self) {
        if let Err(e) = self.memory.save(&self.cx.state) {
            tracing::warn!("atalhos do KDE: {e:#}");
        }
    }

    fn finish(&mut self) {
        self.save();
        self.cx.ready();
    }

    async fn register_all(&mut self) -> Result<()> {
        self.cx.board.begin(&self.cx.config, Slot::Waiting);
        self.cx.board.service(Service::Registering);
        // Uma troca de teclas entre duas ações só funciona se as antigas saírem
        // antes de as novas entrarem.
        for (action, text) in self.cx.config.bindings.clone() {
            if self.memory.asked.get(&action).is_some_and(|a| a.text != text) {
                let id = self.id(&action);
                self.accel.register(&id).await?;
                self.accel.set(&id, &[], FORCE).await?;
            }
        }
        for action in self.cx.config.bindings.clone().keys() {
            self.register(action, false).await?;
        }
        self.finish();
        Ok(())
    }

    /// Registra uma ação. `force` ignora o que o sistema guardou para ela.
    async fn register(&mut self, action: &str, force: bool) -> Result<()> {
        let text = self.cx.config.bindings.get(action).cloned().unwrap_or_default();
        let combo = Combo::parse(&text).ok().filter(|_| !text.is_empty());
        let want = combo.map(|c| c.qt()).unwrap_or_default();
        let requested = combo.map(|c| c.label()).unwrap_or_default();
        let id = self.id(action);
        self.accel.register(&id).await?;

        if let Some(r) = self.memory.redirects.get(action).cloned() {
            if r.text == text && self.redirect_works(action, &r).await? {
                self.accel.set(&id, &[], FORCE).await?;
                self.cx.board.set(
                    action,
                    Shortcut {
                        slot: Slot::Redirected,
                        assigned: requested.clone(),
                        requested,
                        owner: Some(r.owner),
                        ..Default::default()
                    },
                );
                return Ok(());
            }
            // A combinação mudou, aqui ou no KDE: a tecla volta para o dono.
            if let Err(e) = self.restore(action).await {
                tracing::warn!(action, "devolvendo a tecla: {e:#}");
            }
        }

        let default = HOTKEY_ACTIONS.iter().find(|(a, _)| *a == action).map_or("", |(_, k)| *k);
        let default = Combo::parse(default).map(|c| c.qt()).unwrap_or_default();
        self.accel.set(&id, &default, DEFAULT).await?;

        let stored = self.accel.keys(&id).await?;
        // Uma escolha feita nas telas do KDE vale até o usuário mudar aqui. Sem
        // registro nosso, os dados são da versão que usava o portal: teclas
        // vazias são sobra de um diálogo fechado, e as padrão ficavam gravadas
        // mesmo depois de o usuário escolher outras no RustClipper.
        let keep = !force
            && match self.memory.asked.get(action) {
                Some(a) => a.text == text && a.granted,
                None => !text.is_empty() && stored.iter().any(|k| !default.contains(k)),
            };
        // Vale a forma principal: outro programa pode ter uma das alternativas
        // sem atrapalhar a tecla que este teclado envia.
        let owner = match want.first() {
            Some(k) => self.accel.owner(*k, action).await?,
            None => None,
        };
        let got = if keep {
            self.accel.set(&id, &want, PRESENT).await?
        } else {
            self.accel.set(&id, &want, PRESENT | FORCE).await?
        };
        let granted = text.is_empty() || !got.is_empty();
        self.memory.asked.insert(action.into(), Asked { text, granted: granted || keep });
        let slot = match got.first() {
            Some(_) if got.iter().any(|k| want.contains(k)) => {
                if owner.is_some() {
                    Slot::Conflict
                } else {
                    Slot::Active
                }
            }
            Some(_) => Slot::Changed,
            None if want.is_empty() => Slot::Off,
            None if owner.is_some() => Slot::Conflict,
            None => Slot::Unassigned,
        };
        let assigned = match slot {
            Slot::Active => requested.clone(),
            Slot::Changed => got.first().map(|k| describe_qt(*k)).unwrap_or_default(),
            _ => String::new(),
        };
        let owner = owner.filter(|_| slot == Slot::Conflict);
        self.cx.board.set(action, Shortcut { slot, requested, assigned, owner, ..Default::default() });
        Ok(())
    }

    /// As teclas deixam de chegar aqui, mas continuam guardadas no KDE.
    async fn release(&self) {
        self.cx.board.release_all();
        for action in self.cx.config.bindings.keys() {
            let id = self.id(action);
            if let Err(e) = self.accel.call::<_, ()>("setInactive", &(id.as_slice(),)).await {
                return tracing::warn!("liberando atalhos: {e:#}");
            }
        }
    }

    fn event(&self, m: &Message, service: &str) {
        let h = m.header();
        // Só o próprio serviço pode dizer que uma tecla foi usada.
        if h.sender().is_none_or(|s| s.as_str() != service) {
            return;
        }
        let down = match h.member().map(|m| m.as_str()) {
            Some("globalShortcutPressed") => true,
            Some("globalShortcutReleased") => false,
            // `globalShortcutRepeated`: a tecla continua pressionada.
            _ => return,
        };
        if let Ok((component, action, _)) = m.body().deserialize::<(String, String, i64)>()
            && component == APP_ID
        {
            self.cx.board.event(&action, down);
        }
    }

    /// Alguém mudou um atalho nas telas do KDE.
    async fn changed(&mut self, m: &Message) -> Result<()> {
        let Ok((id, _)) = m.body().deserialize::<(Vec<String>, Vec<Sequence>)>() else { return Ok(()) };
        let actions: Vec<String> = match id.as_slice() {
            [c, a, ..] if c == APP_ID => vec![a.clone()],
            // Uma tecla de outro programa mudou: um conflito pode ter acabado.
            _ => {
                let r = self.cx.board.report();
                let stuck = |s: Slot| matches!(s, Slot::Conflict | Slot::Redirected);
                r.shortcuts.into_iter().filter(|(_, s)| stuck(s.slot)).map(|(a, _)| a).collect()
            }
        };
        for a in actions {
            if self.cx.config.bindings.contains_key(&a) {
                self.register(&a, false).await?;
            }
        }
        self.finish();
        Ok(())
    }

    // ---- redirecionamento ------------------------------------------------

    fn redirect_id(&self, action: &str) -> [String; 4] {
        let name = format!("{APP_NAME}: {}", (self.cx.describe)(action));
        [redirect::component(action), "_launch".into(), name.clone(), name]
    }

    /// O KDE ainda abre o despachante com esta tecla.
    async fn redirect_works(&self, action: &str, r: &Redirect) -> Result<bool> {
        if let Err(e) = redirect::write_entry(action, &(self.cx.describe)(action)) {
            tracing::warn!("despachante: {e:#}");
        }
        let now = self.accel.keys(&self.redirect_id(action)).await?;
        Ok(now.iter().any(|k| r.taken.contains(k)))
    }

    /// Entrega a tecla ao despachante, depois da autorização do usuário.
    async fn redirect(&mut self, action: &str) -> Result<()> {
        if self.memory.redirects.contains_key(action) {
            return Ok(());
        }
        if action == "push_to_talk" {
            // O despachante só sabe quando a tecla desce.
            bail!(tr("hotkey.no_redirect_hold"));
        }
        let text = self.cx.config.bindings.get(action).cloned().unwrap_or_default();
        let want = Combo::parse(&text).map(|c| c.qt()).unwrap_or_default();
        let mut found: Option<Owner> = None;
        let mut taken = vec![];
        for k in want {
            let Some(o) = self.accel.owner(k, action).await? else { continue };
            // Uma segunda forma da tecla com outro dono fica como está.
            if found.as_ref().is_none_or(|f| *f == o) {
                taken.push(k);
                found = Some(o);
            }
        }
        let Some(owner) = found else { bail!(tr("hotkey.no_conflict")) };
        if protected(&owner) || redirect::is_ours(&owner.component) {
            bail!(tr_with("hotkey.protected", &[("app", &owner.app), ("name", &owner.name)]));
        }
        redirect::write_entry(action, &(self.cx.describe)(action))?;
        let before = self.accel.keys(&owner_id(&owner)).await?;
        // Gravado antes de mexer: uma queda no meio ainda pode ser desfeita.
        let r = Redirect { text, owner: owner.clone(), taken: taken.clone() };
        self.memory.redirects.insert(action.into(), r);
        self.memory.save(&self.cx.state)?;
        let rest: Vec<i32> = before.iter().copied().filter(|k| !taken.contains(k)).collect();
        let done = async {
            self.accel.set_foreign(&owner_id(&owner), &rest).await?;
            let id = self.redirect_id(action);
            self.accel.register(&id).await?;
            if self.accel.set(&id, &taken, PRESENT | FORCE).await?.is_empty() {
                bail!(tr("hotkey.refused"));
            }
            Ok(())
        };
        let done: Result<()> = done.await;
        if done.is_err() {
            self.restore(action).await?;
        }
        done
    }

    /// Devolve a tecla ao dono e apaga o despachante.
    async fn restore(&mut self, action: &str) -> Result<()> {
        let Some(r) = self.memory.redirects.get(action).cloned() else { return Ok(()) };
        let id = self.redirect_id(action);
        let had = self.accel.keys(&id).await?;
        self.accel.set(&id, &[], FORCE).await?;
        let _: bool = self.accel.call("unregister", &(id[0].as_str(), id[1].as_str())).await?;
        // Se a tecla já saiu do despachante, o usuário a deu a outra ação.
        let owner = owner_id(&r.owner);
        let mut keys = self.accel.keys(&owner).await?;
        let mut missing = vec![];
        for k in &r.taken {
            if !keys.contains(k) && (had.contains(k) || self.accel.owner(*k, action).await?.is_none()) {
                missing.push(*k);
            }
        }
        if !missing.is_empty() {
            keys.splice(0..0, missing);
            self.accel.set_foreign(&owner, &keys).await?;
        }
        redirect::remove_entry(action);
        self.memory.redirects.remove(action);
        self.memory.asked.remove(action);
        self.save();
        Ok(())
    }
}
