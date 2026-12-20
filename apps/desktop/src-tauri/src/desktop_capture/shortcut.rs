//! Platform-neutral desktop shortcut representation. Renderers live next to the
//! backend that registers the shortcut.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub key: Key,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Function(u8),
}

impl Shortcut {
    pub fn parse(value: &str) -> Result<Self, String> {
        let invalid = || "Invalid desktop shortcut".to_string();
        let parts: Vec<_> = value.split('+').map(str::trim).collect();
        let (key, modifiers) = parts.split_last().ok_or_else(invalid)?;
        let (mut ctrl, mut alt, mut shift, mut meta) = (false, false, false, false);
        for modifier in modifiers {
            let slot = match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => &mut ctrl,
                "alt" => &mut alt,
                "shift" => &mut shift,
                "cmd" | "command" | "meta" => &mut meta,
                _ => return Err(invalid()),
            };
            if *slot {
                return Err(invalid());
            }
            *slot = true;
        }
        if !(ctrl || alt || shift || meta) {
            return Err(invalid());
        }
        let key = key.to_ascii_uppercase();
        let key = if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() {
            Key::Char(key.as_bytes()[0] as char)
        } else if let Some(number) = key
            .strip_prefix('F')
            .and_then(|value| value.parse::<u8>().ok())
        {
            if !(1..=11).contains(&number) {
                return Err(invalid());
            }
            Key::Function(number)
        } else {
            return Err(invalid());
        };
        Ok(Self {
            ctrl,
            alt,
            shift,
            meta,
            key,
        })
    }

    /// `RegisterHotKey` modifiers and virtual-key code.
    #[cfg(any(windows, test))]
    pub fn windows_registration(self) -> (u32, u32) {
        let modifiers =
            u32::from(self.alt) | (u32::from(self.ctrl) << 1) | (u32::from(self.shift) << 2);
        let key = match self.key {
            Key::Char(key) => u32::from(key),
            Key::Function(number) => 111 + u32::from(number),
        };
        (modifiers, key)
    }

    /// XDG GlobalShortcuts preferred trigger.
    #[cfg(any(target_os = "linux", test))]
    pub fn portal_trigger(self) -> Option<String> {
        if self.meta {
            return None;
        }
        let mut trigger = String::new();
        for (pressed, name) in [
            (self.ctrl, "CTRL"),
            (self.alt, "ALT"),
            (self.shift, "SHIFT"),
        ] {
            if pressed {
                trigger.push_str(name);
                trigger.push('+');
            }
        }
        match self.key {
            Key::Char(key) => trigger.push(key.to_ascii_lowercase()),
            Key::Function(number) => trigger.push_str(&format!("F{number}")),
        }
        Some(trigger)
    }

    /// X11 modifier mask (Shift=1, Control=4, Mod1=8) and X11 KeySym.
    #[cfg(any(target_os = "linux", test))]
    pub fn x11_binding(self) -> Option<(u16, u32)> {
        if self.meta {
            return None;
        }
        let modifiers =
            u16::from(self.shift) | (u16::from(self.ctrl) << 2) | (u16::from(self.alt) << 3);
        let keysym = match self.key {
            Key::Char(key) => u32::from(key.to_ascii_lowercase()),
            Key::Function(number) => 0xffbe + u32::from(number - 1),
        };
        Some((modifiers, keysym))
    }

    /// Carbon `RegisterEventHotKey` modifier flags and virtual keycode (HIToolbox/Events.h).
    #[cfg(any(target_os = "macos", test))]
    pub fn macos_carbon_binding(self) -> Option<(u32, u32)> {
        let modifiers = (u32::from(self.meta) << 8)
            | (u32::from(self.shift) << 9)
            | (u32::from(self.alt) << 11)
            | (u32::from(self.ctrl) << 12);
        let keycode = match self.key {
            Key::Char(key) => match key {
                'A' => 0x00,
                'S' => 0x01,
                'D' => 0x02,
                'F' => 0x03,
                'H' => 0x04,
                'G' => 0x05,
                'Z' => 0x06,
                'X' => 0x07,
                'C' => 0x08,
                'V' => 0x09,
                'B' => 0x0B,
                'Q' => 0x0C,
                'W' => 0x0D,
                'E' => 0x0E,
                'R' => 0x0F,
                'Y' => 0x10,
                'T' => 0x11,
                '1' => 0x12,
                '2' => 0x13,
                '3' => 0x14,
                '4' => 0x15,
                '6' => 0x16,
                '5' => 0x17,
                '9' => 0x19,
                '7' => 0x1A,
                '8' => 0x1C,
                '0' => 0x1D,
                'O' => 0x1F,
                'U' => 0x20,
                'I' => 0x22,
                'P' => 0x23,
                'L' => 0x25,
                'J' => 0x26,
                'K' => 0x28,
                'N' => 0x2D,
                'M' => 0x2E,
                _ => return None,
            },
            Key::Function(number) => match number {
                1 => 0x7A,
                2 => 0x78,
                3 => 0x63,
                4 => 0x76,
                5 => 0x60,
                6 => 0x61,
                7 => 0x62,
                8 => 0x64,
                9 => 0x65,
                10 => 0x6D,
                11 => 0x67,
                _ => return None,
            },
        };
        Some((modifiers, keycode))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifiers_letters_numbers_and_function_keys() {
        let shortcut = Shortcut::parse("Ctrl+Alt+O").unwrap();
        assert_eq!(shortcut.key, Key::Char('O'));
        assert_eq!(shortcut.windows_registration(), (3, 79));
        assert_eq!(shortcut.portal_trigger(), Some("CTRL+ALT+o".into()));
        assert_eq!(shortcut.x11_binding(), Some((0x0c, b'o' as u32)));
        assert_eq!(
            Shortcut::parse(" shift + ctrl + f8 ")
                .unwrap()
                .windows_registration(),
            (6, 119)
        );
        assert_eq!(
            Shortcut::parse("Alt+5").unwrap().windows_registration(),
            (1, 53)
        );
        assert_eq!(
            Shortcut::parse("Shift+F11").unwrap().portal_trigger(),
            Some("SHIFT+F11".into())
        );
        assert_eq!(
            Shortcut::parse("Shift+F11").unwrap().x11_binding(),
            Some((0x01, 0xffc8))
        );
    }

    #[test]
    fn parses_macos_cmd_command_meta_and_maps_carbon_bindings() {
        let cmd = Shortcut::parse("Cmd+Shift+V").unwrap();
        assert!(cmd.meta && cmd.shift && !cmd.ctrl && !cmd.alt);
        assert_eq!(cmd, Shortcut::parse("Command+Shift+V").unwrap());
        assert_eq!(cmd, Shortcut::parse("Meta+Shift+V").unwrap());
        assert_eq!(
            cmd.macos_carbon_binding(),
            Some(((1 << 8) | (1 << 9), 0x09))
        );
        assert!(cmd.portal_trigger().is_none());
        assert!(cmd.x11_binding().is_none());
        assert_eq!(
            Shortcut::parse("Ctrl+Alt+O")
                .unwrap()
                .macos_carbon_binding(),
            Some(((1 << 12) | (1 << 11), 0x1F))
        );
        assert_eq!(
            Shortcut::parse("Alt+5").unwrap().macos_carbon_binding(),
            Some((1 << 11, 0x17))
        );
        assert_eq!(
            Shortcut::parse("Shift+F11").unwrap().macos_carbon_binding(),
            Some((1 << 9, 0x67))
        );
        let cmd_f1 = Shortcut::parse("Cmd+F1").unwrap();
        assert_eq!(cmd_f1.macos_carbon_binding(), Some((1 << 8, 0x7A)));
        assert!(cmd_f1.portal_trigger().is_none());
        assert!(cmd_f1.x11_binding().is_none());
        assert_eq!(
            Shortcut::parse("Ctrl+Alt+L")
                .unwrap()
                .macos_carbon_binding(),
            Some(((1 << 12) | (1 << 11), 0x25))
        );
    }

    #[test]
    fn rejects_incomplete_reserved_or_ambiguous_shortcuts() {
        for value in [
            "",
            "O",
            "Ctrl",
            "Ctrl+Alt",
            "Ctrl+O+P",
            "Ctrl+Ctrl+O",
            "Cmd+Meta+O",
            "Ctrl+F12",
            "Win+O",
            "Ctrl+Space",
        ] {
            assert!(Shortcut::parse(value).is_err(), "{value}");
        }
    }
}
