//! Combinações de teclas e a escrita de cada ambiente: nome salvo, texto da
//! interface, keysym do XKB (portal) e código do Qt (KDE Plasma).

/// Bits de modificadores do Qt.
const SHIFT: i32 = 0x0200_0000;
const CTRL: i32 = 0x0400_0000;
const ALT: i32 = 0x0800_0000;
const META: i32 = 0x1000_0000;
const KEYPAD: i32 = 0x2000_0000;

#[derive(Debug, PartialEq, Eq)]
pub struct KeyInfo {
    /// Nome salvo nas configurações, o mesmo do registro do Windows e do X11.
    pub code: &'static str,
    pub label: &'static str,
    /// Nome em `xkbcommon-keysyms.h`, usado pelo portal.
    keysym: &'static str,
    /// Código principal do Qt.
    qt: i32,
    /// Outros códigos que a mesma tecla produz: sem NumLock, em ABNT2 ou com
    /// outra tabela de teclado.
    also: &'static [i32],
    /// Símbolos com Shift. O KWin compara o símbolo, sem contar o Shift.
    shifted: &'static [i32],
}

const fn key(code: &'static str, label: &'static str, keysym: &'static str, qt: i32) -> KeyInfo {
    KeyInfo { code, label, keysym, qt, also: &[], shifted: &[] }
}
const fn symbol(
    code: &'static str,
    label: &'static str,
    keysym: &'static str,
    qt: i32,
    also: &'static [i32],
    shifted: &'static [i32],
) -> KeyInfo {
    KeyInfo { code, label, keysym, qt, also, shifted }
}
const fn pad(
    code: &'static str,
    label: &'static str,
    keysym: &'static str,
    qt: i32,
    also: &'static [i32],
) -> KeyInfo {
    KeyInfo { code, label, keysym, qt: qt | KEYPAD, also, shifted: &[] }
}

/// Teclas aceitas. As letras seguem o layout, não a posição física.
pub static KEYS: &[KeyInfo] = &[
    key("KeyA", "A", "a", 0x41),
    key("KeyB", "B", "b", 0x42),
    key("KeyC", "C", "c", 0x43),
    key("KeyD", "D", "d", 0x44),
    key("KeyE", "E", "e", 0x45),
    key("KeyF", "F", "f", 0x46),
    key("KeyG", "G", "g", 0x47),
    key("KeyH", "H", "h", 0x48),
    key("KeyI", "I", "i", 0x49),
    key("KeyJ", "J", "j", 0x4a),
    key("KeyK", "K", "k", 0x4b),
    key("KeyL", "L", "l", 0x4c),
    key("KeyM", "M", "m", 0x4d),
    key("KeyN", "N", "n", 0x4e),
    key("KeyO", "O", "o", 0x4f),
    key("KeyP", "P", "p", 0x50),
    key("KeyQ", "Q", "q", 0x51),
    key("KeyR", "R", "r", 0x52),
    key("KeyS", "S", "s", 0x53),
    key("KeyT", "T", "t", 0x54),
    key("KeyU", "U", "u", 0x55),
    key("KeyV", "V", "v", 0x56),
    key("KeyW", "W", "w", 0x57),
    key("KeyX", "X", "x", 0x58),
    key("KeyY", "Y", "y", 0x59),
    key("KeyZ", "Z", "z", 0x5a),
    symbol("Digit0", "0", "0", 0x30, &[], &[0x29]),
    symbol("Digit1", "1", "1", 0x31, &[], &[0x21]),
    symbol("Digit2", "2", "2", 0x32, &[], &[0x40]),
    symbol("Digit3", "3", "3", 0x33, &[], &[0x23]),
    symbol("Digit4", "4", "4", 0x34, &[], &[0x24]),
    symbol("Digit5", "5", "5", 0x35, &[], &[0x25]),
    // `^` no teclado americano, `¨` no ABNT2.
    symbol("Digit6", "6", "6", 0x36, &[], &[0x5e, 0x0100_1257]),
    symbol("Digit7", "7", "7", 0x37, &[], &[0x26]),
    symbol("Digit8", "8", "8", 0x38, &[], &[0x2a]),
    symbol("Digit9", "9", "9", 0x39, &[], &[0x28]),
    key("F1", "F1", "F1", 0x0100_0030),
    key("F2", "F2", "F2", 0x0100_0031),
    key("F3", "F3", "F3", 0x0100_0032),
    key("F4", "F4", "F4", 0x0100_0033),
    key("F5", "F5", "F5", 0x0100_0034),
    key("F6", "F6", "F6", 0x0100_0035),
    key("F7", "F7", "F7", 0x0100_0036),
    key("F8", "F8", "F8", 0x0100_0037),
    key("F9", "F9", "F9", 0x0100_0038),
    key("F10", "F10", "F10", 0x0100_0039),
    key("F11", "F11", "F11", 0x0100_003a),
    key("F12", "F12", "F12", 0x0100_003b),
    // O Linux entrega F13 a F18 com nomes de teclas multimídia.
    symbol("F13", "F13", "F13", 0x0100_00f1, &[0x0100_003c], &[]),
    symbol("F14", "F14", "F14", 0x0100_00a7, &[0x0100_003d], &[]),
    symbol("F15", "F15", "F15", 0x0100_00a8, &[0x0100_003e], &[]),
    symbol("F16", "F16", "F16", 0x0100_00a9, &[0x0100_003f], &[]),
    symbol("F17", "F17", "F17", 0x0100_00aa, &[0x0100_0040], &[]),
    symbol("F18", "F18", "F18", 0x0100_00ab, &[0x0100_0041], &[]),
    key("F19", "F19", "F19", 0x0100_0042),
    key("F20", "F20", "F20", 0x0100_0043),
    key("F21", "F21", "F21", 0x0100_0044),
    key("F22", "F22", "F22", 0x0100_0045),
    key("F23", "F23", "F23", 0x0100_0046),
    key("F24", "F24", "F24", 0x0100_0047),
    key("PrintScreen", "Print Screen", "Print", 0x0100_0009),
    key("Pause", "Pause", "Pause", 0x0100_0008),
    key("ScrollLock", "Scroll Lock", "Scroll_Lock", 0x0100_0026),
    key("Insert", "Insert", "Insert", 0x0100_0006),
    key("Delete", "Delete", "Delete", 0x0100_0007),
    key("Home", "Home", "Home", 0x0100_0010),
    key("End", "End", "End", 0x0100_0011),
    key("PageUp", "Page Up", "Page_Up", 0x0100_0016),
    key("PageDown", "Page Down", "Page_Down", 0x0100_0017),
    key("ArrowUp", "↑", "Up", 0x0100_0013),
    key("ArrowDown", "↓", "Down", 0x0100_0015),
    key("ArrowLeft", "←", "Left", 0x0100_0012),
    key("ArrowRight", "→", "Right", 0x0100_0014),
    key("Space", "Space", "space", 0x20),
    key("Enter", "Enter", "Return", 0x0100_0004),
    // Com Shift, o Qt chama a tecla de Backtab.
    symbol("Tab", "Tab", "Tab", 0x0100_0001, &[], &[0x0100_0002]),
    symbol("Minus", "-", "minus", 0x2d, &[], &[0x5f]),
    symbol("Equal", "=", "equal", 0x3d, &[], &[0x2b]),
    symbol("Comma", ",", "comma", 0x2c, &[], &[0x3c]),
    symbol("Period", ".", "period", 0x2e, &[], &[0x3e]),
    // Na posição desta tecla, o ABNT2 tem o `ç`.
    symbol("Semicolon", ";", "semicolon", 0x3b, &[0xc7], &[0x3a]),
    symbol("Slash", "/", "slash", 0x2f, &[], &[0x3f]),
    symbol("Backslash", "\\", "backslash", 0x5c, &[], &[0x7c]),
    symbol("Quote", "'", "apostrophe", 0x27, &[], &[0x22]),
    symbol("BracketLeft", "[", "bracketleft", 0x5b, &[], &[0x7b]),
    symbol("BracketRight", "]", "bracketright", 0x5d, &[], &[0x7d]),
    symbol("Backquote", "`", "grave", 0x60, &[], &[0x7e]),
    pad("Numpad0", "Num 0", "KP_0", 0x30, &[KEYPAD | 0x0100_0006]),
    pad("Numpad1", "Num 1", "KP_1", 0x31, &[KEYPAD | 0x0100_0011]),
    pad("Numpad2", "Num 2", "KP_2", 0x32, &[KEYPAD | 0x0100_0015]),
    pad("Numpad3", "Num 3", "KP_3", 0x33, &[KEYPAD | 0x0100_0017]),
    pad("Numpad4", "Num 4", "KP_4", 0x34, &[KEYPAD | 0x0100_0012]),
    pad("Numpad5", "Num 5", "KP_5", 0x35, &[KEYPAD | 0x0100_000b]),
    pad("Numpad6", "Num 6", "KP_6", 0x36, &[KEYPAD | 0x0100_0014]),
    pad("Numpad7", "Num 7", "KP_7", 0x37, &[KEYPAD | 0x0100_0010]),
    pad("Numpad8", "Num 8", "KP_8", 0x38, &[KEYPAD | 0x0100_0013]),
    pad("Numpad9", "Num 9", "KP_9", 0x39, &[KEYPAD | 0x0100_0016]),
    pad("NumpadAdd", "Num +", "KP_Add", 0x2b, &[]),
    pad("NumpadSubtract", "Num -", "KP_Subtract", 0x2d, &[]),
    pad("NumpadMultiply", "Num *", "KP_Multiply", 0x2a, &[]),
    pad("NumpadDivide", "Num /", "KP_Divide", 0x2f, &[]),
    pad("NumpadDecimal", "Num .", "KP_Decimal", 0x2e, &[KEYPAD | 0x2c, KEYPAD | 0x0100_0007]),
    pad("NumpadEnter", "Num Enter", "KP_Enter", 0x0100_0005, &[]),
];

/// Teclas que nenhum teclado usa para escrever, aceitas sem modificador.
fn standalone(k: &KeyInfo) -> bool {
    let function = k.code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    function || matches!(k.code, "PrintScreen" | "Pause" | "ScrollLock")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub logo: bool,
    pub key: &'static KeyInfo,
}

impl Combo {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self { ctrl: false, shift: false, alt: false, logo: false, key: &KEYS[0] };
        let mut parts = text.split('+').map(str::trim);
        let last = parts.next_back().unwrap_or_default();
        for m in parts {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => out.ctrl = true,
                "shift" => out.shift = true,
                "alt" => out.alt = true,
                "super" | "meta" | "logo" | "win" => out.logo = true,
                _ => return Err(format!("\"{m}\"?")),
            }
        }
        let known = |k: &&KeyInfo| {
            k.code.eq_ignore_ascii_case(last)
                || k.label.eq_ignore_ascii_case(last)
                || k.keysym.eq_ignore_ascii_case(last)
        };
        out.key = KEYS.iter().find(known).ok_or_else(|| format!("\"{last}\"?"))?;
        Ok(out)
    }

    fn join(&self, sep: [&str; 4], key: &str) -> String {
        let mut s = String::new();
        for (on, name) in [self.ctrl, self.shift, self.alt, self.logo].into_iter().zip(sep) {
            if on {
                s += name;
                s.push('+');
            }
        }
        s + key
    }

    /// Texto salvo nas configurações: `Ctrl+Shift+KeyR`.
    pub fn text(&self) -> String {
        self.join(["Ctrl", "Shift", "Alt", "Super"], self.key.code)
    }
    /// Texto da interface: `Ctrl+Shift+R`.
    pub fn label(&self) -> String {
        self.join(["Ctrl", "Shift", "Alt", "Super"], self.key.label)
    }
    /// Formato da especificação de atalhos do XDG: `CTRL+SHIFT+r`.
    pub fn portal(&self) -> String {
        self.join(["CTRL", "SHIFT", "ALT", "LOGO"], self.key.keysym)
    }

    /// Todas as formas em que o KWin pode entregar esta combinação. A primeira
    /// é a principal.
    pub fn qt(&self) -> Vec<i32> {
        let mut mods = 0;
        for (on, bit) in [(self.ctrl, CTRL), (self.alt, ALT), (self.logo, META)] {
            if on {
                mods |= bit;
            }
        }
        if self.shift && !self.key.shifted.is_empty() {
            // Backtab mantém o Shift; os símbolos já o contêm.
            let keep = if self.key.code == "Tab" { SHIFT } else { 0 };
            return self.key.shifted.iter().map(|k| mods | keep | k).collect();
        }
        if self.shift {
            mods |= SHIFT;
        }
        std::iter::once(&self.key.qt).chain(self.key.also).map(|k| mods | k).collect()
    }

    /// Confere se a combinação pode ser um atalho global.
    pub fn check(&self) -> Result<(), String> {
        use rustclipper_core::i18n::tr;
        if !(self.ctrl || self.alt || self.logo) && !standalone(self.key) {
            return Err(tr("hotkey.invalid").into());
        }
        let bad = match self.key.code {
            // Bloqueio, terminais virtuais, encerramento e energia são do sistema.
            "KeyL" => self.logo && !self.ctrl && !self.alt && !self.shift,
            "Delete" => self.ctrl && self.alt,
            k => self.ctrl && self.alt && k.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok()),
        };
        if bad {
            return Err(tr("hotkey.reserved").into());
        }
        if self.ctrl && self.key.code == "Pause" {
            // Com Ctrl, o teclado envia Break, que não chega como Pause.
            return Err(tr("hotkey.pause").into());
        }
        Ok(())
    }
}

/// Texto de um código do Qt vindo do sistema, para mostrar ao usuário.
pub fn describe_qt(code: i32) -> String {
    let base = code & !(SHIFT | CTRL | ALT | META);
    let mut combo = Combo {
        ctrl: code & CTRL != 0,
        shift: code & SHIFT != 0,
        alt: code & ALT != 0,
        logo: code & META != 0,
        key: &KEYS[0],
    };
    if let Some(k) = KEYS.iter().find(|k| k.qt == base || k.also.contains(&base)) {
        combo.key = k;
        return combo.label();
    }
    if let Some(k) = KEYS.iter().find(|k| k.shifted.contains(&base)) {
        combo.key = k;
        combo.shift = true;
        return combo.label();
    }
    let name = u32::try_from(base & !KEYPAD)
        .ok()
        .filter(|c| *c < 0x0100_0000)
        .and_then(char::from_u32)
        .map_or_else(|| format!("0x{base:x}"), String::from);
    combo.join(["Ctrl", "Shift", "Alt", "Super"], &name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn c(t: &str) -> Combo {
        Combo::parse(t).unwrap()
    }

    #[test]
    fn every_key_is_known_by_the_native_registry() {
        for k in KEYS {
            assert!(global_hotkey::hotkey::HotKey::from_str(k.code).is_ok(), "{}", k.code);
            assert_eq!(c(&format!("Ctrl+{}", k.code)).key.code, k.code);
        }
    }

    #[test]
    fn text_survives_a_round_trip() {
        for t in ["Ctrl+Shift+KeyR", "Ctrl+Shift+F12", "PrintScreen", "Alt+F10", "Super+Numpad5"] {
            assert_eq!(c(t).text(), t);
        }
        assert_eq!(c("ctrl + shift + r").text(), "Ctrl+Shift+KeyR");
        assert_eq!(c("Shift+PrintScreen").label(), "Shift+Print Screen");
        assert!(Combo::parse("Ctrl+Banana").is_err());
        assert!(Combo::parse("Foo+KeyR").is_err());
        assert!(Combo::parse("").is_err());
    }

    #[test]
    fn portal_uses_xkb_names() {
        assert_eq!(c("Ctrl+Shift+KeyR").portal(), "CTRL+SHIFT+r");
        assert_eq!(c("Ctrl+Shift+F12").portal(), "CTRL+SHIFT+F12");
        assert_eq!(c("Super+PageUp").portal(), "LOGO+Page_Up");
        assert_eq!(c("Shift+PrintScreen").portal(), "SHIFT+Print");
        assert_eq!(c("Ctrl+ArrowUp").portal(), "CTRL+Up");
        assert_eq!(c("Ctrl+Numpad1").portal(), "CTRL+KP_1");
    }

    /// Valores observados no KWin 6.6.4 com teclas reais.
    #[test]
    fn qt_codes_match_what_kwin_delivers() {
        assert_eq!(c("Ctrl+Shift+KeyR").qt(), [0x0600_0052]);
        assert_eq!(c("Ctrl+Shift+F12").qt(), [0x0700_003b]);
        assert_eq!(c("PrintScreen").qt(), [0x0100_0009]);
        assert_eq!(c("Alt+PrintScreen").qt(), [0x0900_0009]);
        assert_eq!(c("Ctrl+Shift+Digit1").qt(), [0x0400_0021]);
        assert!(c("Ctrl+Shift+Digit6").qt().contains(&0x0500_1257), "ABNT2");
        assert!(c("Ctrl+Semicolon").qt().contains(&0x0400_00c7), "ç no ABNT2");
        assert!(c("Ctrl+Numpad1").qt().contains(&0x2500_0011), "sem NumLock");
        assert_eq!(describe_qt(0x0700_003b), "Ctrl+Shift+F12");
        assert_eq!(describe_qt(0x0400_0021), "Ctrl+Shift+1");
        assert_eq!(describe_qt(0x1100_0009), "Super+Print Screen");
    }

    #[test]
    fn system_combinations_are_refused() {
        for t in ["Super+KeyL", "Ctrl+Alt+F3", "Ctrl+Alt+Delete", "KeyR", "Shift+KeyR", "Ctrl+Pause"] {
            assert!(c(t).check().is_err(), "{t}");
        }
        for t in ["Ctrl+Alt+KeyR", "Alt+F9", "PrintScreen", "Shift+PrintScreen", "F9", "Pause", "Super+F10"] {
            assert_eq!(c(t).check(), Ok(()), "{t}");
        }
    }
}
